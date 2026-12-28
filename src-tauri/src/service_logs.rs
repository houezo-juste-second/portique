//! Journal récent d'un service, retrouvé à partir de sa propre configuration.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::win;

pub fn read(name: &str) -> Result<Vec<String>, String> {
    if !win::is_dev_service(name) {
        return Err("Ce service n'est pas dans la liste autorisée.".into());
    }
    let cmd = win::service_command(name).ok_or("La configuration de ce service est illisible.")?;
    let file = if is_redis(&cmd) { redis_log(&cmd)? } else { locate(&cmd).ok_or("Portique ne sait pas où ce service écrit son journal.")? };
    let lines = tail(&file).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("Windows réserve ce journal aux administrateurs : {}", file.display()),
        _ => format!("Journal illisible : {}", file.display()),
    })?;
    Ok(lines.iter().map(|l| pretty(l)).collect())
}

/// Valeur d'une option, avec ou sans guillemets.
fn option(cmd: &str, names: &[&str]) -> Option<String> {
    for n in names {
        let Some((_, r)) = cmd.split_once(&format!(" {n}")) else { continue };
        let r = r.trim_start_matches(['=', ' ']);
        return Some(match r.strip_prefix('"') {
            Some(q) => q.split('"').next()?.to_string(),
            None => r.split(' ').next()?.to_string(),
        });
    }
    None
}

fn locate(cmd: &str) -> Option<PathBuf> {
    if cmd.contains("mongod") {
        if let Some(p) = option(cmd, &["--logpath"]) {
            return Some(p.into());
        }
        let conf = fs::read_to_string(option(cmd, &["--config", "-f"])?).ok()?;
        return mongo_path(&conf);
    }
    if cmd.contains("pg_ctl") || cmd.contains("postgres") {
        let data = PathBuf::from(option(cmd, &["-D"])?);
        return newest(&data.join("log")).or_else(|| Some(data.join("log")));
    }
    None
}

/// Redis, ou ses équivalents Memurai et Valkey, d'après le nom du programme.
fn is_redis(cmd: &str) -> bool {
    let exe = args(cmd).into_iter().next().unwrap_or_default().to_ascii_lowercase();
    let name = exe.rsplit(['\\', '/']).next().unwrap_or("");
    ["redis", "memurai", "valkey"].iter().any(|n| name.starts_with(n))
}

/// Découpe une ligne de commande, guillemets compris.
fn args(cmd: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    for c in cmd.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Le journal vient de `logfile`, sur la ligne de commande ou dans le fichier .conf.
fn redis_log(cmd: &str) -> Result<PathBuf, String> {
    let args = args(cmd);
    let home = args.first().and_then(|e| Path::new(e).parent()).unwrap_or(Path::new("")).to_path_buf();
    let conf = args.iter().skip(1).find(|a| a.to_ascii_lowercase().ends_with(".conf")).map(|c| home.join(c));
    let text = match &conf {
        Some(c) => fs::read(c).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => format!("Windows réserve cette configuration aux administrateurs : {}", c.display()),
            _ => format!("Configuration illisible : {}", c.display()),
        })?,
        None => String::new(),
    };
    let get = |key: &str| {
        let flag = format!("--{key}");
        args.iter().position(|a| *a == flag).and_then(|i| args.get(i + 1).cloned()).or_else(|| redis_value(&text, key))
    };
    let Some(log) = get("logfile").filter(|l| !l.is_empty()) else {
        let place = conf.map(|c| c.display().to_string()).unwrap_or("sa configuration".into());
        return Err(format!("Ce service n'écrit pas de fichier journal. Ajoute une ligne « logfile redis.log » dans {place}, puis redémarre-le."));
    };
    // Un chemin relatif part de `dir`, ou du dossier du programme selon la version.
    let base = home.join(get("dir").unwrap_or_default());
    let near = conf.as_deref().and_then(Path::parent).unwrap_or(&home).to_path_buf();
    let places = [base.join(&log), home.join(&log), near.join(&log)];
    Ok(places.iter().find(|p| p.is_file()).unwrap_or(&places[0]).clone())
}

/// Dernière valeur d'une directive : c'est celle que Redis retient.
fn redis_value(conf: &str, key: &str) -> Option<String> {
    conf.lines().rev().find_map(|l| {
        let (k, v) = l.trim().split_once([' ', '\t'])?;
        if !k.eq_ignore_ascii_case(key) {
            return None;
        }
        let v = v.trim();
        Some(match v.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            // Entre guillemets, Redis double les barres obliques inverses.
            Some(q) => q.replace("\\\\", "\\"),
            None => v.trim_matches('\'').to_string(),
        })
    })
}

fn mongo_path(conf: &str) -> Option<PathBuf> {
    let mut inside = false;
    for l in conf.lines().filter(|l| !l.trim_start().starts_with('#')) {
        if !l.starts_with([' ', '\t']) && !l.trim().is_empty() {
            inside = l.starts_with("systemLog:");
        } else if let (true, Some(v)) = (inside, l.trim().strip_prefix("path:")) {
            return Some(v.trim().trim_matches(['"', '\'']).into());
        }
    }
    None
}

fn newest(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_file()).max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok()).map(|e| e.path())
}

fn tail(p: &Path) -> std::io::Result<Vec<String>> {
    let mut f = fs::File::open(p)?;
    let len = f.metadata()?.len();
    let from = len.saturating_sub(256 * 1024);
    f.seek(SeekFrom::Start(from))?;
    let mut b = Vec::new();
    f.take(256 * 1024).read_to_end(&mut b)?;
    let s = String::from_utf8_lossy(&b);
    // Première ligne probablement coupée quand on ne part pas du début.
    let v: Vec<String> = s.lines().skip(usize::from(from > 0)).map(str::to_string).collect();
    Ok(v[v.len().saturating_sub(400)..].to_vec())
}

/// MongoDB écrit du JSON : on n'en garde que l'heure, la gravité et le message.
fn pretty(l: &str) -> String {
    let Ok(j) = serde_json::from_str::<serde_json::Value>(l) else { return l.into() };
    let (Some(t), Some(m)) = (j["t"]["$date"].as_str(), j["msg"].as_str()) else { return l.into() };
    let time = t.get(..19).unwrap_or(t).replace('T', " ");
    let color = match j["s"].as_str() {
        Some("E" | "F") => "\u{1b}[31m",
        Some("W") => "\u{1b}[33m",
        _ => "",
    };
    let a = &j["attr"];
    // « WiredTiger message » n'apprend rien : le vrai texte est dans les attributs.
    let detail = [&a["error"], &a["error"]["errmsg"], &a["message"], &a["message"]["msg"]];
    let extra = detail.iter().find_map(|v| v.as_str()).map(|e| format!(" : {e}")).unwrap_or_default();
    format!("\u{1b}[2m{time}\u{1b}[0m  {color}{m}{extra}\u{1b}[0m")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retrouve_les_journaux() {
        assert_eq!(option(r#""C:\m\mongod.exe" --config "C:\a b\m.cfg" --service"#, &["--config"]).unwrap(), r"C:\a b\m.cfg");
        assert_eq!(option(r#"pg_ctl.exe runservice -N "pg" -D "C:\pg\data" -w"#, &["-D"]).unwrap(), r"C:\pg\data");
        let c = "storage:\n  path: non\n# x\nsystemLog:\n  destination: file\n  path: \"C:\\log\\m.log\"\nnet:\n  port: 1\n";
        assert_eq!(mongo_path(c).unwrap(), PathBuf::from(r"C:\log\m.log"));
        assert!(pretty(r#"{"t":{"$date":"2026-01-02T03:04:05.678+01:00"},"s":"E","msg":"Boum"}"#).contains("Boum"));
        assert!(pretty(r#"{"t":{"$date":"x"},"msg":"WiredTiger message","attr":{"message":{"msg":"saving checkpoint"}}}"#).contains(": saving checkpoint"));
        assert_eq!(pretty("texte"), "texte");
        assert!(read("WinDefend").is_err());
    }

    #[test]
    fn retrouve_le_journal_de_redis() {
        let d = std::env::temp_dir().join(format!("portique redis {}", std::process::id()));
        fs::create_dir_all(d.join("Logs")).unwrap();
        let conf = d.join("redis.windows-service.conf");
        let cmd = format!(r#""{}" --service-run "{}""#, d.join("redis-server.exe").display(), conf.display());
        assert!(is_redis(&cmd) && is_redis(r"C:\Memurai\memurai.exe --service-run memurai.conf"));
        assert!(!is_redis(r#""C:\redis\mongod.exe" --config "C:\redis\m.cfg""#));

        // Journal désactivé : on dit quoi faire.
        fs::write(&conf, "# logfile non.log\nlogfile \"\"\n").unwrap();
        assert!(redis_log(&cmd).unwrap_err().contains("logfile redis.log"));

        // Relatif à `dir`, et la dernière ligne l'emporte.
        fs::write(&conf, "port 6379\nlogfile avant.log\ndir ./Logs\nLogFile \"redis_log.txt\"\n").unwrap();
        fs::write(d.join("Logs").join("redis_log.txt"), "1:M # Warning\n").unwrap();
        assert_eq!(fs::read_to_string(redis_log(&cmd).unwrap()).unwrap(), "1:M # Warning\n");

        // Chemin complet, avec barres doublées, puis option prioritaire.
        let full = d.join("a b.log");
        fs::write(&conf, format!("logfile \"{}\"\n", full.display().to_string().replace('\\', "\\\\"))).unwrap();
        assert_eq!(redis_log(&cmd).unwrap(), full);
        assert_eq!(redis_log(&format!(r#"{cmd} --logfile "C:\x\y.log""#)).unwrap(), PathBuf::from(r"C:\x\y.log"));
        fs::remove_file(&conf).unwrap();
        assert!(redis_log(&cmd).unwrap_err().starts_with("Configuration illisible"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn lit_la_fin_d_un_grand_fichier() {
        let f = std::env::temp_dir().join(format!("portique-tail-{}", std::process::id()));
        fs::write(&f, (0..60_000).map(|i| format!("ligne {i}\n")).collect::<String>()).unwrap();
        let v = tail(&f).unwrap();
        assert_eq!((v.len(), v.last().unwrap().as_str()), (400, "ligne 59999"));
        fs::remove_file(f).unwrap();
    }
}
