//! Détection d'un projet, commandes permises et empreinte d'approbation.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::docker::find_exe;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub name: String,
    pub script: Option<String>,
    pub port: Option<u16>,
    pub services: Vec<String>,
    pub containers: Vec<String>,
    pub compose: bool,
    pub open_browser: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            name: String::new(),
            script: None,
            port: None,
            services: vec![],
            containers: vec![],
            compose: false,
            open_browser: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub dir: String,
    #[serde(flatten)]
    pub settings: Settings,
    /// Empreinte des commandes que l'utilisateur a acceptées.
    #[serde(default)]
    pub approved: Option<String>,
    /// Où ouvrir son site au lancement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opens: Option<crate::links::Target>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub exists: bool,
    pub pm: String,
    pub scripts: BTreeMap<String, String>,
    pub framework: Option<String>,
    pub compose_file: Option<String>,
    pub needs_install: bool,
    #[serde(skip)]
    pub deps: Vec<String>,
    #[serde(skip)]
    compose_text: String,
}

const COMPOSE: &[&str] = &["compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"];

/// Dépendance, nom affiché, port habituel. L'ordre compte : le plus spécifique d'abord.
const FRAMEWORKS: &[(&str, &str, u16)] = &[
    ("next", "Next.js", 3000),
    ("nuxt", "Nuxt", 3000),
    ("astro", "Astro", 4321),
    ("@angular/core", "Angular", 4200),
    ("@nestjs/core", "NestJS", 3000),
    ("expo", "Expo", 8081),
    ("react-scripts", "Create React App", 3000),
    ("@sveltejs/kit", "SvelteKit", 5173),
    ("vite", "Vite", 5173),
    ("fastify", "Fastify", 3000),
    ("express", "Express", 3000),
];

pub fn detect(dir: &Path) -> Detected {
    let mut d = Detected { exists: dir.is_dir(), pm: "npm".into(), ..Default::default() };
    if !d.exists {
        return d;
    }
    for f in COMPOSE {
        if let Ok(t) = std::fs::read_to_string(dir.join(f)) {
            d.compose_file = Some(f.to_string());
            d.compose_text = t;
            break;
        }
    }
    let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else { return d };
    let Ok(j) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) else { return d };
    if let Some(s) = j["scripts"].as_object() {
        d.scripts = s
            .iter()
            .filter(|(k, _)| valid_script(k))
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect();
    }
    for k in ["dependencies", "devDependencies"] {
        if let Some(o) = j[k].as_object() {
            d.deps.extend(o.keys().cloned());
        }
    }
    d.framework = FRAMEWORKS.iter().find(|f| d.deps.iter().any(|x| x == f.0)).map(|f| f.1.to_string());
    // Le fichier de verrouillage peut se trouver à la racine d'un monorepo.
    d.pm = dir
        .ancestors()
        .take(4)
        .find_map(|p| {
            [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("package-lock.json", "npm")]
                .iter()
                .find(|(f, _)| p.join(f).is_file())
                .map(|(_, pm)| pm.to_string())
        })
        .unwrap_or_else(|| "npm".into());
    d.needs_install =
        !d.deps.is_empty() && !dir.ancestors().take(4).any(|p| p.join("node_modules").is_dir() || p.join(".pnp.cjs").is_file());
    d
}

/// Noms de scripts acceptés : aucun caractère interprété par un shell.
pub fn valid_script(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || ":_.-".contains(c))
}

impl Detected {
    /// Ce qu'exécute un script, avec ceux que npm lance avant et après.
    pub fn body(&self, name: &str) -> Option<String> {
        self.scripts.get(name)?;
        let all = [format!("pre{name}"), name.into(), format!("post{name}")];
        Some(all.iter().filter_map(|n| self.scripts.get(n)).cloned().collect::<Vec<_>>().join("\n"))
    }

    /// Port attendu : celui écrit dans le script, sinon celui du framework.
    pub fn guess_port(&self, script: Option<&str>) -> Option<u16> {
        let body = self.scripts.get(script?)?;
        port_in(body).or_else(|| FRAMEWORKS.iter().find(|f| Some(f.1) == self.framework.as_deref()).map(|f| f.2))
    }

    pub fn default_script(&self) -> Option<String> {
        ["dev", "start:dev", "start", "serve"].iter().find(|s| self.scripts.contains_key(**s)).map(|s| s.to_string())
    }

    /// Préfixes de services que les dépendances laissent supposer.
    pub fn wanted_services(&self) -> Vec<&'static str> {
        const MAP: &[(&str, &str)] = &[
            ("mongoose", "mongodb"), ("mongodb", "mongodb"), ("pg", "postgresql"), ("postgres", "postgresql"),
            ("mysql2", "mysql"), ("mysql", "mysql"), ("ioredis", "redis"), ("redis", "redis"), ("bullmq", "redis"),
        ];
        MAP.iter().filter(|m| self.deps.iter().any(|d| d == m.0)).map(|m| m.1).collect()
    }
}

fn port_in(body: &str) -> Option<u16> {
    let words: Vec<&str> = body.split_whitespace().collect();
    for (i, w) in words.iter().enumerate() {
        for p in ["--port=", "PORT=", "-p="] {
            if let Some(v) = w.strip_prefix(p) {
                return v.parse().ok();
            }
        }
        if matches!(*w, "--port" | "-p") {
            return words.get(i + 1)?.parse().ok();
        }
    }
    None
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub title: String,
    pub body: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub fingerprint: String,
    pub steps: Vec<Step>,
}

/// Ce que « Lancer » exécutera, et son empreinte. Tout changement impose une nouvelle approbation.
pub fn review(p: &Project, d: &Detected) -> Review {
    let mut steps = Vec::new();
    let s = &p.settings;
    if let (true, Some(f)) = (s.compose, &d.compose_file) {
        steps.push(Step { title: format!("docker compose -f {f} up -d"), body: d.compose_text.clone() });
    }
    if let Some(name) = &s.script {
        steps.push(Step {
            title: format!("{} install", d.pm),
            body: "Seulement si node_modules est absent. Les paquets peuvent exécuter leurs propres scripts.".into(),
        });
        // npm, pnpm et yarn exécutent aussi pre<script> et post<script>.
        for n in [format!("pre{name}"), name.clone(), format!("post{name}")] {
            if let Some(b) = d.scripts.get(&n) {
                steps.push(Step { title: format!("{} run {n}", d.pm), body: b.clone() });
            }
        }
    }
    let mut h = Sha256::new();
    h.update(p.dir.as_bytes());
    // Tous les scripts comptent : l'un peut en appeler un autre.
    h.update(serde_json::to_vec(&d.scripts).unwrap_or_default());
    for st in &steps {
        h.update([0]);
        h.update(st.title.as_bytes());
        h.update([0]);
        h.update(st.body.as_bytes());
    }
    Review { fingerprint: format!("{:x}", h.finalize()), steps }
}

pub fn id_for(dir: &str) -> String {
    format!("{:x}", Sha256::digest(dir.to_lowercase().as_bytes()))[..12].to_string()
}

/// npm passe par Node directement. pnpm et yarn n'ont qu'un fichier .cmd :
/// leurs arguments se limitent à des mots fixes et à un nom de script validé.
pub fn pm_command(pm: &str, dir: &Path, args: &[&str]) -> Result<Command, String> {
    let mut c = match pm {
        "npm" => {
            let node = find_exe("node.exe").ok_or("Node.js est introuvable dans le PATH.")?;
            let cli: PathBuf = node.with_file_name("node_modules").join("npm").join("bin").join("npm-cli.js");
            if !cli.is_file() {
                return Err("npm est introuvable à côté de Node.js.".into());
            }
            let mut c = Command::new(node);
            c.arg(cli);
            c
        }
        "pnpm" | "yarn" => {
            let exe = find_exe(&format!("{pm}.exe")).or_else(|| find_exe(&format!("{pm}.cmd")));
            Command::new(exe.ok_or(format!("Ce projet utilise {pm}, qui n'est pas installé."))?)
        }
        _ => return Err("Gestionnaire de paquets non pris en charge.".into()),
    };
    c.args(args).current_dir(dir);
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("portique-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn project(dir: &Path, script: &str) -> Project {
        Project {
            id: "x".into(),
            dir: dir.display().to_string(),
            settings: Settings { script: Some(script.into()), ..Default::default() },
            approved: None,
            opens: None,
        }
    }

    #[test]
    fn detecte_node_et_ecarte_les_scripts_pieges() {
        let d = tmp("detect");
        std::fs::write(
            d.join("package.json"),
            r#"{"scripts":{"dev":"next dev -p 3100","a & calc":"x","-x":"y"},"dependencies":{"next":"1","pg":"8"}}"#,
        )
        .unwrap();
        std::fs::write(d.join("pnpm-lock.yaml"), "").unwrap();
        let x = detect(&d);
        assert_eq!(x.scripts.len(), 1);
        assert_eq!((x.pm.as_str(), x.framework.as_deref()), ("pnpm", Some("Next.js")));
        assert_eq!(x.guess_port(Some("dev")), Some(3100));
        assert_eq!(x.default_script().as_deref(), Some("dev"));
        assert_eq!(x.wanted_services(), vec!["postgresql"]);
        assert!(x.needs_install);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn trouve_le_port() {
        assert_eq!(port_in("vite --port 4000"), Some(4000));
        assert_eq!(port_in("cross-env PORT=8080 node ."), Some(8080));
        assert_eq!(port_in("vite --port=99999"), None);
        assert_eq!(port_in("node ."), None);
    }

    #[test]
    fn l_empreinte_suit_les_scripts_et_compose() {
        let d = tmp("print");
        let write = |s: &str| std::fs::write(d.join("package.json"), format!(r#"{{"scripts":{s}}}"#)).unwrap();
        let mut p = project(&d, "dev");
        let print = |p: &Project| review(p, &detect(&d)).fingerprint;
        write(r#"{"dev":"node a.js"}"#);
        let a = print(&p);
        assert_eq!(a, print(&p));
        write(r#"{"dev":"node a.js","autre":"x"}"#);
        let b = print(&p);
        assert_ne!(a, b);
        p.settings.compose = true;
        std::fs::write(d.join("compose.yml"), "services: {}").unwrap();
        let c = print(&p);
        assert_ne!(b, c);
        std::fs::write(d.join("compose.yml"), "services: {a: {privileged: true}}").unwrap();
        assert_ne!(c, print(&p));
        std::fs::remove_dir_all(d).unwrap();
    }
}
