//! Docker par son client officiel, avec des arguments fixes et un délai maximal : le client peut attendre sans fin un moteur bloqué.

use serde::Serialize;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const READ: Duration = Duration::from_secs(15);
pub const ACT: Duration = Duration::from_secs(90);

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub running: bool,
    pub status: String,
    pub ports: Vec<u16>,
    /// Ports du PC qui mènent à une base ou une file : jamais interrogés en HTTP.
    #[serde(skip)]
    pub raw_ports: Vec<u16>,
    /// Dossier du projet Compose, s'il y en a un.
    pub compose_dir: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// "absent", "off", "starting" (lancé mais sans réponse) ou "on"
    pub engine: String,
    pub containers: Vec<Container>,
}

pub fn find_exe(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).filter(|p| p.is_absolute()).map(|p| p.join(name)).find(|p| p.is_file())
}

pub fn exe() -> Option<PathBuf> {
    let std = PathBuf::from(r"C:\Program Files\Docker\Docker\resources\bin\docker.exe");
    if std.is_file() { Some(std) } else { find_exe("docker.exe") }
}

pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

/// Comme `Command::output`, mais abandonne après `limit`.
pub fn output(cmd: &mut Command, limit: Duration) -> Result<Output, String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(crate::win::NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    let end = Instant::now() + limit;
    let drain = |mut r: Box<dyn Read + Send>| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = r.read_to_end(&mut b);
            let _ = tx.send(b);
        });
        rx
    };
    let (out, err) = (drain(Box::new(child.stdout.take().unwrap())), drain(Box::new(child.stderr.take().unwrap())));
    let left = || end.saturating_duration_since(Instant::now());
    let done = (|| {
        let (stdout, stderr) = (out.recv_timeout(left()).ok()?, err.recv_timeout(left()).ok()?);
        loop {
            if let Some(status) = child.try_wait().ok()? {
                return Some(Output { status, stdout, stderr });
            }
            if left().is_zero() {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    })();
    done.ok_or_else(|| {
        let _ = child.kill();
        let _ = child.wait();
        "Docker ne répond pas. Actualise dans un instant pour voir l'état réel.".into()
    })
}

fn run(args: &[&str]) -> Result<String, String> {
    run_for(args, READ)
}

fn run_for(args: &[&str], limit: Duration) -> Result<String, String> {
    let exe = exe().ok_or("Docker n'est pas installé.")?;
    let out = output(Command::new(exe).args(args), limit)?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if e.is_empty() { "Docker a refusé l'action.".into() } else { e });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn read() -> State {
    if exe().is_none() {
        return State { engine: "absent".into(), containers: vec![] };
    }
    // Évite de lancer un processus pour rien quand le moteur est éteint.
    let pipes = std::fs::read_dir(r"\\.\pipe\")
        .map(|d| d.flatten().any(|e| matches!(e.file_name().to_str(), Some("docker_engine" | "dockerDesktopLinuxEngine"))))
        .unwrap_or(true);
    let list = if pipes { run(&["ps", "-a", "--no-trunc", "--format", "{{json .}}"]).ok() } else { None };
    match list {
        Some(s) => State { engine: "on".into(), containers: parse(&s) },
        None => State { engine: if pipes { "starting" } else { "off" }.into(), containers: vec![] },
    }
}

fn parse(s: &str) -> Vec<Container> {
    let mut v: Vec<Container> = s
        .lines()
        .filter_map(|l| {
            let j: serde_json::Value = serde_json::from_str(l).ok()?;
            let g = |k: &str| j[k].as_str().unwrap_or("").to_string();
            let pairs = host_ports(&g("Ports"));
            Some(Container {
                id: g("ID"),
                name: g("Names").split(',').next()?.to_string(),
                image: g("Image"),
                running: g("State") == "running",
                status: g("Status"),
                ports: pairs.iter().map(|p| p.0).collect(),
                raw_ports: pairs.iter().filter(|p| speaks_raw(p.1)).map(|p| p.0).collect(),
                compose_dir: g("Labels")
                    .split_once("com.docker.compose.project.working_dir=")
                    .map(|(_, r)| r.split(',').next().unwrap_or("").to_string()),
            })
        })
        .collect();
    v.sort_by(|a, b| b.running.cmp(&a.running).then_with(|| a.name.cmp(&b.name)));
    v
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    pub id: String,
    pub name: String,
    pub size: String,
    pub created: String,
    pub used: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub name: String,
    pub used: bool,
}

#[derive(Debug, Serialize)]
pub struct Storage {
    images: Vec<Image>,
    volumes: Vec<Volume>,
}

/// Images et volumes, avec ce qui sert encore à un conteneur, même arrêté.
pub fn storage() -> Result<Storage, String> {
    let ps = run(&["ps", "-aq", "--no-trunc"])?;
    let ids: Vec<&str> = ps.split_whitespace().collect();
    // L'identifiant exact de l'image, et non son nom, qui a pu être réattribué.
    let used = if ids.is_empty() { String::new() } else { run(&[&["inspect", "--format", "{{.Image}}"], &ids[..]].concat())? };
    let images = run(&["images", "--no-trunc", "--format", "{{json .}}"])?;
    let all = run(&["volume", "ls", "-q"])?;
    let free = run(&["volume", "ls", "-q", "-f", "dangling=true"])?;
    let free: Vec<&str> = free.lines().collect();
    Ok(Storage {
        images: parse_images(&images, &used),
        volumes: all.lines().map(|n| Volume { name: n.into(), used: !free.contains(&n) }).collect(),
    })
}

fn parse_images(s: &str, used: &str) -> Vec<Image> {
    let used: Vec<&str> = used.split_whitespace().collect();
    s.lines()
        .filter_map(|l| {
            let j: serde_json::Value = serde_json::from_str(l).ok()?;
            let g = |k: &str| j[k].as_str().unwrap_or("").to_string();
            let (repo, tag, id) = (g("Repository"), g("Tag"), g("ID"));
            let name = if repo == "<none>" { "Sans nom".into() } else if tag == "<none>" { repo } else { format!("{repo}:{tag}") };
            Some(Image { used: used.contains(&id.as_str()), id, name, size: g("Size"), created: g("CreatedSince") })
        })
        .collect()
}

fn valid_image(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Supprime exactement ce qui est nommé. Sans « --force » : Docker refuse ce qui sert encore.
pub fn delete(kind: &str, name: &str) -> Result<(), String> {
    let (cmd, ok): (&[&str], bool) = match kind {
        "container" => (&["rm"], valid_name(name)),
        "image" => (&["rmi"], valid_image(name)),
        "volume" => (&["volume", "rm"], valid_name(name)),
        _ => (&[], false),
    };
    if !ok {
        return Err("Élément Docker invalide.".into());
    }
    run_for(&[cmd, &[name]].concat(), ACT).map(drop)
}

/// Ports standards de protocoles qui ne sont pas du HTTP. Redis y verrait une attaque.
pub fn speaks_raw(port: u16) -> bool {
    matches!(port, 1433 | 1521 | 3306 | 5432 | 5672 | 6379 | 9042 | 9092 | 11211 | 27017..=27019)
}

/// Port du PC et port du conteneur correspondant.
fn host_ports(s: &str) -> Vec<(u16, u16)> {
    let mut v = Vec::new();
    for part in s.split(", ") {
        let Some((host, target)) = part.split_once("->") else { continue };
        let range = host.rsplit(':').next().unwrap_or("");
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        if let (Ok(a), Ok(b)) = (a.parse::<u16>(), b.parse::<u16>()) {
            let first = target.split(['-', '/']).next().and_then(|t| t.parse::<u16>().ok()).unwrap_or(0);
            v.extend((a..=b).map(|p| (p, first.saturating_add(p - a))));
        }
    }
    v.sort();
    v.dedup();
    v
}

pub fn set(name: &str, start: bool) -> Result<(), String> {
    if !valid_name(name) {
        return Err("Nom de conteneur invalide.".into());
    }
    run_for(&[if start { "start" } else { "stop" }, name], ACT).map(drop)
}

pub fn logs(name: &str) -> Result<Vec<String>, String> {
    if !valid_name(name) {
        return Err("Nom de conteneur invalide.".into());
    }
    let exe = exe().ok_or("Docker n'est pas installé.")?;
    let o = output(Command::new(exe).args(["logs", "--tail", "400", name]), READ)?;
    let text = [o.stdout, o.stderr].concat();
    Ok(String::from_utf8_lossy(&text).lines().map(str::to_string).collect())
}

pub fn compose(dir: &Path, file: &str) -> Option<Command> {
    let mut c = Command::new(exe()?);
    c.current_dir(dir).args(["compose", "-f", file]);
    Some(c)
}

/// Ouvre Docker Desktop, à son emplacement d'installation standard.
pub fn open_desktop() -> Result<(), String> {
    let p = Path::new(r"C:\Program Files\Docker\Docker\Docker Desktop.exe");
    if !p.is_file() {
        return Err("Docker Desktop est introuvable à son emplacement habituel.".into());
    }
    Command::new(p).spawn().map(drop).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_les_ports_publies() {
        assert_eq!(host_ports("0.0.0.0:5432->5432/tcp, [::]:5432->5432/tcp, 6379/tcp"), vec![(5432, 5432)]);
        assert_eq!(host_ports("127.0.0.1:47391->6379/tcp"), vec![(47391, 6379)]);
        assert_eq!(host_ports("0.0.0.0:3000-3002->3000-3002/tcp"), vec![(3000, 3000), (3001, 3001), (3002, 3002)]);
        assert!(host_ports("").is_empty());
    }

    #[test]
    fn lit_la_sortie_de_docker_ps() {
        let l = r#"{"ID":"ab","Names":"pg","Image":"postgres:17","State":"running","Status":"Up 2 hours","Ports":"127.0.0.1:5432->5432/tcp","Labels":"a=b,com.docker.compose.project.working_dir=C:\\dev\\x,c=d"}"#;
        let c = &parse(&format!("{l}\npas du json\n"))[0];
        assert_eq!((c.name.as_str(), c.running, c.ports.clone()), ("pg", true, vec![5432]));
        assert_eq!(c.compose_dir.as_deref(), Some(r"C:\dev\x"));
    }

    #[test]
    fn refuse_les_noms_piegés() {
        for bad in ["", "-f", "--all", "a b", "a;b", "a\"b", "../x", "a&calc"] {
            assert!(!valid_name(bad), "{bad}");
            assert!(set(bad, false).is_err());
        }
        assert!(valid_name("boutique-db-1"));
        for (k, n) in [("image", "alpine"), ("image", "sha256:zz"), ("volume", "-f"), ("container", "a b"), ("system", "prune")] {
            assert!(delete(k, n).unwrap_err().contains("invalide"), "{k} {n}");
        }
    }

    #[test]
    fn repere_les_images_utilisees() {
        let v = parse_images(
            "{\"ID\":\"sha256:a\",\"Repository\":\"redis\",\"Tag\":\"7\",\"Size\":\"40MB\"}\n{\"ID\":\"sha256:b\",\"Repository\":\"<none>\",\"Tag\":\"<none>\"}",
            "sha256:a\n",
        );
        assert_eq!((v[0].name.as_str(), v[0].used), ("redis:7", true));
        assert_eq!((v[1].name.as_str(), v[1].used), ("Sans nom", false));
    }

    #[test]
    fn un_client_bloque_est_abandonne() {
        let t = Instant::now();
        assert!(output(Command::new("ping").args(["-n", "30", "127.0.0.1"]), Duration::from_millis(400)).is_err());
        assert!(t.elapsed() < Duration::from_secs(5));
        // Une sortie plus grande que le tampon du tube ne doit pas bloquer non plus.
        let o = output(Command::new("cmd").args(["/c", "for /L %i in (1,1,9000) do @echo ligne de remplissage %i"]), ACT).unwrap();
        assert!(o.status.success() && o.stdout.len() > 200_000, "{}", o.stdout.len());
    }

    /// À lancer avec Docker allumé : cargo test -- --ignored
    #[test]
    #[ignore]
    fn cycle_reel_d_un_conteneur() {
        let n = format!("portique-essai-{}", std::process::id());
        run_for(&["pull", "-q", "alpine:3"], ACT).unwrap();
        run(&["create", "--name", &n, "-v", &format!("{n}:/d"), "-p", "127.0.0.1::80", "alpine:3", "sh", "-c", "echo pret; sleep 60"]).unwrap();
        set(&n, true).unwrap();
        let s = read();
        let c = s.containers.iter().find(|c| c.name == n).unwrap();
        assert!(c.running && c.ports.len() == 1, "{c:?}");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(logs(&n).unwrap(), vec!["pret"]);
        let st = storage().unwrap();
        assert!(st.volumes.iter().any(|v| v.name == n && v.used));
        assert!(st.images.iter().any(|i| i.name == "alpine:3" && i.used), "{:?}", st.images);
        assert!(delete("container", &n).is_err(), "un conteneur en marche ne part pas");
        assert!(delete("volume", &n).is_err(), "un volume utilisé ne part pas");
        run(&["stop", "-t", "0", &n]).unwrap();
        delete("container", &n).unwrap();
        assert!(storage().unwrap().volumes.iter().any(|v| v.name == n && !v.used));
        delete("volume", &n).unwrap();
        assert!(!read().containers.iter().any(|c| c.name == n));
    }
}
