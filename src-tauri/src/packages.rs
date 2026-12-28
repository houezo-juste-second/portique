//! Paquets npm d'un projet : versions, failles connues, recherche, ajout, mise à jour, retrait.
//! Les scripts d'installation des paquets ne sont jamais exécutés d'ici.

use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;

use crate::project::{pm_command, Detected};
use crate::win;

type Res<T> = Result<T, String>;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub name: String,
    pub range: String,
    pub dev: bool,
    pub current: Option<String>,
    pub latest: Option<String>,
    /// Gravité npm : low, moderate, high ou critical.
    pub risk: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub name: String,
    pub version: String,
    pub description: String,
    pub publisher: String,
    pub date: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub name: String,
    pub version: String,
    pub description: String,
    pub publisher: String,
    pub license: String,
    pub homepage: String,
    pub size: u64,
    pub install_script: bool,
    pub deprecated: Option<String>,
}

pub fn valid_name(s: &str) -> bool {
    let part = |p: &str| {
        p.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
    };
    s.len() <= 214
        && match s.strip_prefix('@') {
            Some(r) => r.split_once('/').is_some_and(|(a, b)| part(a) && part(b)),
            None => part(s),
        }
}

pub fn valid_version(s: &str) -> bool {
    s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_digit())
        && s.contains('.')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c))
}

/// Sortie JSON d'une commande. npm renvoie un code d'erreur dès qu'il trouve quelque chose à signaler.
fn json(pm: &str, dir: &Path, args: &[&str]) -> Res<Value> {
    let o = output(pm, dir, args)?;
    let s = String::from_utf8_lossy(&o.stdout);
    if s.trim().is_empty() {
        return if o.status.success() { Ok(Value::Null) } else { Err(reason(&o.stderr)) };
    }
    let v: Value = serde_json::from_str(s.trim()).map_err(|_| "Réponse illisible du gestionnaire de paquets.".to_string())?;
    match v["error"].as_object() {
        Some(e) => Err(e.get("summary").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("npm a refusé la demande.").to_string()),
        None => Ok(v),
    }
}

fn output(pm: &str, dir: &Path, args: &[&str]) -> Res<std::process::Output> {
    use std::os::windows::process::CommandExt;
    pm_command(pm, dir, args)?.stdin(Stdio::null()).creation_flags(win::NO_WINDOW).output().map_err(|e| e.to_string())
}

fn reason(err: &[u8]) -> String {
    let s = String::from_utf8_lossy(err);
    let skip = ["npm error code", "npm error A complete log", "npm error errno"];
    let l: Vec<&str> = s
        .lines()
        .filter(|l| l.contains("rror") && !skip.iter().any(|k| l.starts_with(k)))
        .map(|l| l.trim_start_matches("npm error").trim())
        .filter(|l| !l.is_empty())
        .take(3)
        .collect();
    if l.is_empty() { "Le gestionnaire de paquets a échoué.".into() } else { l.join(" ") }
}

fn supported(d: &Detected) -> Res<()> {
    match d.pm.as_str() {
        "npm" | "pnpm" => Ok(()),
        p => Err(format!("Ce projet utilise {p}. Portique gère les paquets de npm et pnpm.")),
    }
}

/// Dépendances directes, sans réseau.
pub fn list(dir: &Path) -> Vec<Package> {
    let read = |p: &Path| -> Option<Value> { serde_json::from_slice(&std::fs::read(p).ok()?).ok() };
    let Some(j) = read(&dir.join("package.json")) else { return vec![] };
    let mut out = Vec::new();
    for (key, dev) in [("dependencies", false), ("devDependencies", true)] {
        for (name, range) in j[key].as_object().into_iter().flatten().filter(|(n, _)| valid_name(n)) {
            let file = dir.ancestors().take(4).map(|p| p.join("node_modules").join(name).join("package.json")).find(|p| p.is_file());
            out.push(Package {
                name: name.clone(),
                range: range.as_str().unwrap_or("").into(),
                dev,
                current: file.and_then(|f| read(&f)?["version"].as_str().map(str::to_string)),
                latest: None,
                risk: None,
            });
        }
    }
    out
}

/// Complète la liste avec les dernières versions et, pour npm, les failles connues.
pub fn check(dir: &Path, d: &Detected) -> Res<Vec<Package>> {
    supported(d)?;
    let (outdated, audit) = std::thread::scope(|s| {
        let a = s.spawn(|| json(&d.pm, dir, if d.pm == "npm" { &["outdated", "--json"] } else { &["outdated", "--format", "json"] }));
        let b = s.spawn(|| if d.pm == "npm" { json("npm", dir, &["audit", "--json"]) } else { Ok(Value::Null) });
        (a.join().unwrap(), b.join().unwrap())
    });
    let mut v = list(dir);
    merge(&mut v, &outdated?, &audit.unwrap_or(Value::Null));
    Ok(v)
}

fn merge(v: &mut [Package], outdated: &Value, audit: &Value) {
    for p in v.iter_mut() {
        // Dans un monorepo, npm renvoie une liste par paquet.
        let o = &outdated[&p.name];
        let o = if o.is_array() { &o[0] } else { o };
        p.latest = o["latest"].as_str().filter(|l| Some(*l) != p.current.as_deref()).map(str::to_string);
        p.risk = audit["vulnerabilities"][&p.name]["severity"].as_str().map(str::to_string);
    }
}

pub fn search(dir: &Path, q: &str) -> Res<Vec<Found>> {
    let q = q.trim();
    if q.is_empty() || q.len() > 100 || q.starts_with('-') {
        return Err("Écris le nom d'un paquet.".into());
    }
    let j = json("npm", dir, &["search", "--json", "--searchlimit=12", "--", q])?;
    let t = |v: &Value| v.as_str().unwrap_or("").to_string();
    Ok(j.as_array()
        .into_iter()
        .flatten()
        .map(|r| Found {
            name: t(&r["name"]),
            version: t(&r["version"]),
            description: t(&r["description"]),
            publisher: t(&r["publisher"]["username"]),
            date: t(&r["date"]),
        })
        .filter(|f| valid_name(&f.name) && valid_version(&f.version))
        .collect())
}

pub fn info(dir: &Path, name: &str, version: &str) -> Res<Info> {
    if !valid_name(name) || !valid_version(version) {
        return Err("Nom ou version de paquet invalide.".into());
    }
    let j = json("npm", dir, &["view", &format!("{name}@{version}"), "--json"])?;
    let j = if j.is_array() { j[0].clone() } else { j };
    let t = |v: &Value| v.as_str().unwrap_or("").to_string();
    let publisher = j["_npmUser"].as_str().map(str::to_string).unwrap_or_else(|| t(&j["_npmUser"]["name"]));
    Ok(Info {
        name: name.into(),
        version: version.into(),
        description: t(&j["description"]),
        publisher: publisher.split(" <").next().unwrap_or("").into(),
        license: t(&j["license"]),
        homepage: t(&j["homepage"]),
        size: j["dist"]["unpackedSize"].as_u64().unwrap_or(0),
        install_script: ["preinstall", "install", "postinstall"].iter().any(|s| j["scripts"][s].is_string()),
        deprecated: j["deprecated"].as_str().map(str::to_string),
    })
}

fn install_args(pm: &str, spec: &str, dev: bool) -> Vec<String> {
    let mut a: Vec<&str> = match pm {
        "pnpm" => vec!["add", spec, "--ignore-scripts", "--ignore-pnpmfile"],
        _ => vec!["install", spec, "--ignore-scripts", "--no-fund", "--no-audit"],
    };
    a.push(if dev { "--save-dev" } else { "--save-prod" });
    a.into_iter().map(str::to_string).collect()
}

pub fn install(dir: &Path, d: &Detected, name: &str, version: &str, dev: bool) -> Res<()> {
    supported(d)?;
    if !valid_name(name) || !valid_version(version) {
        return Err("Nom ou version de paquet invalide.".into());
    }
    let args = install_args(&d.pm, &format!("{name}@{version}"), dev);
    done(output(&d.pm, dir, &args.iter().map(String::as_str).collect::<Vec<_>>())?)
}

pub fn remove(dir: &Path, d: &Detected, name: &str) -> Res<()> {
    supported(d)?;
    if !valid_name(name) {
        return Err("Nom de paquet invalide.".into());
    }
    let args: &[&str] = if d.pm == "pnpm" { &["remove", name, "--ignore-pnpmfile"] } else { &["uninstall", name, "--ignore-scripts", "--no-fund", "--no-audit"] };
    done(output(&d.pm, dir, args)?)
}

fn done(o: std::process::Output) -> Res<()> {
    if o.status.success() {
        return Ok(());
    }
    // pnpm écrit ses erreurs sur la sortie standard.
    Err(reason(&[o.stderr, o.stdout].concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_et_versions() {
        for ok in ["react", "@types/node", "lodash.merge", "a-b_c"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "-g", "--prefix", "a b", "a&calc", "../x", "@a", "@a/b/c", "http://x", "a@1", "%PATH%"] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(valid_version("1.2.3-beta.1+x"));
        for bad in ["latest", "1", "1.0 & x", "file:x", "^1.0"] {
            assert!(!valid_version(bad), "{bad}");
        }
        assert!(install_args("pnpm", "a@1.0.0", true).contains(&"--ignore-scripts".to_string()));
    }

    #[test]
    fn fusionne_versions_et_failles() {
        let p = |n: &str| Package { name: n.into(), range: "".into(), dev: false, current: Some("1.0.0".into()), latest: None, risk: None };
        let mut v = vec![p("a"), p("b"), p("c")];
        merge(
            &mut v,
            &serde_json::json!({"a":{"current":"1.0.0","latest":"2.0.0"},"b":[{"latest":"1.1.0"}]}),
            &serde_json::json!({"vulnerabilities":{"c":{"severity":"high"}}}),
        );
        assert_eq!(v[0].latest.as_deref(), Some("2.0.0"));
        assert_eq!(v[1].latest.as_deref(), Some("1.1.0"));
        assert_eq!((v[2].latest.clone(), v[2].risk.as_deref()), (None, Some("high")));
    }

    /// Utilise le vrai registre npm.
    #[test]
    fn ajoute_verifie_et_retire_un_vrai_paquet() {
        let d = std::env::temp_dir().join(format!("portique-npm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("package.json"), r#"{"name":"x","version":"1.0.0"}"#).unwrap();
        std::fs::write(d.join("package-lock.json"), r#"{"name":"x","version":"1.0.0","lockfileVersion":3,"packages":{}}"#).unwrap();
        let det = crate::project::detect(&d);
        install(&d, &det, "minimist", "1.2.0", true).unwrap();
        let v = check(&d, &det).unwrap();
        assert_eq!((v[0].name.as_str(), v[0].dev, v[0].current.as_deref()), ("minimist", true, Some("1.2.0")));
        assert!(v[0].latest.is_some() && v[0].risk.is_some(), "{v:?}");
        let i = info(&d, "minimist", v[0].latest.as_ref().unwrap()).unwrap();
        assert!(!i.publisher.is_empty() && !i.install_script);
        remove(&d, &det, "minimist").unwrap();
        assert!(list(&d).is_empty());
        assert!(install(&d, &det, "minimist", "999.0.0", false).is_err());
        assert!(search(&d, "--help").is_err());
        assert!(search(&d, "minimist").unwrap().iter().any(|f| f.name == "minimist"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
