//! Docker par son client officiel, avec des arguments fixes. Lecture, démarrage, arrêt, journaux : rien d'autre en V1.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub running: bool,
    pub status: String,
    pub ports: Vec<u16>,
    /// Dossier du projet Compose, s'il y en a un.
    pub compose_dir: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// "absent", "off" ou "on"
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

fn run(args: &[&str]) -> Result<String, String> {
    let exe = exe().ok_or("Docker n'est pas installé.")?;
    let out = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(crate::win::NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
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
        None => State { engine: "off".into(), containers: vec![] },
    }
}

fn parse(s: &str) -> Vec<Container> {
    let mut v: Vec<Container> = s
        .lines()
        .filter_map(|l| {
            let j: serde_json::Value = serde_json::from_str(l).ok()?;
            let g = |k: &str| j[k].as_str().unwrap_or("").to_string();
            Some(Container {
                id: g("ID"),
                name: g("Names").split(',').next()?.to_string(),
                image: g("Image"),
                running: g("State") == "running",
                status: g("Status"),
                ports: host_ports(&g("Ports")),
                compose_dir: g("Labels")
                    .split_once("com.docker.compose.project.working_dir=")
                    .map(|(_, r)| r.split(',').next().unwrap_or("").to_string()),
            })
        })
        .collect();
    v.sort_by(|a, b| b.running.cmp(&a.running).then_with(|| a.name.cmp(&b.name)));
    v
}

fn host_ports(s: &str) -> Vec<u16> {
    let mut v = Vec::new();
    for part in s.split(", ") {
        let Some((host, _)) = part.split_once("->") else { continue };
        let range = host.rsplit(':').next().unwrap_or("");
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        if let (Ok(a), Ok(b)) = (a.parse::<u16>(), b.parse::<u16>()) {
            v.extend(a..=b);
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
    run(&[if start { "start" } else { "stop" }, name]).map(drop)
}

pub fn logs(name: &str) -> Result<Vec<String>, String> {
    if !valid_name(name) {
        return Err("Nom de conteneur invalide.".into());
    }
    let exe = exe().ok_or("Docker n'est pas installé.")?;
    let o = Command::new(exe)
        .args(["logs", "--tail", "400", name])
        .stdin(Stdio::null())
        .creation_flags(crate::win::NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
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
        assert_eq!(host_ports("0.0.0.0:5432->5432/tcp, [::]:5432->5432/tcp, 6379/tcp"), vec![5432]);
        assert_eq!(host_ports("0.0.0.0:3000-3002->3000-3002/tcp"), vec![3000, 3001, 3002]);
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
    }
}
