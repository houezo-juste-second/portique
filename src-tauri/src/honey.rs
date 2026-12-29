//! Clonage vérifié par HoneyClone : le dépôt attend dans un dossier à part, et n'arrive chez toi qu'après la réponse.
//! Rien de ce dépôt n'est exécuté sur cette machine.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::Url;

use crate::docker::find_exe;
use crate::exec;

type Res<T> = Result<T, String>;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Verdict {
    /// « clean », « suspect », « caught », « unknown » si rien n'a pu être vérifié,
    /// ou « skipped » si l'utilisateur n'a pas voulu de vérification.
    pub level: &'static str,
    pub reasons: Vec<String>,
    pub note: String,
    /// Le code a tourné dans la machine isolée, au lieu d'être seulement lu.
    pub deep: bool,
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Stage {
    Working { step: String },
    /// Doute : l'utilisateur décide.
    Ask { verdict: Verdict },
    /// Dangereux : déjà effacé.
    Refused { verdict: Verdict },
    Done { project: Option<String>, dir: String, verdict: Verdict },
    Failed { message: String },
}

#[derive(Clone, Serialize)]
pub struct View {
    name: String,
    #[serde(flatten)]
    stage: Stage,
}

struct Held {
    at: PathBuf,
    dest: PathBuf,
    verdict: Verdict,
}

pub struct Cloner {
    note: PathBuf,
    view: Mutex<Option<View>>,
    held: Mutex<Option<Held>>,
    stop: AtomicBool,
    gentle: AtomicBool,
}

/// Ce qui est demandé pour ce clonage.
#[derive(Clone, Copy)]
pub struct Care {
    pub check: bool,
    /// Aussi dans la machine isolée.
    pub thorough: bool,
    /// Une seule machine à la fois.
    pub gentle: bool,
}

const PREFIX: &str = ".portique-clone-";
type Add = Arc<dyn Fn(&str, &Path) -> Option<String> + Send + Sync>;

fn wipe(d: &Path) {
    // Seuls nos propres dossiers d'attente peuvent être effacés.
    if d.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PREFIX)) {
        for _ in 0..10 {
            if fs::remove_dir_all(d).is_ok() || !d.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Lien https ordinaire, sans identifiants. Renvoie aussi le nom du dossier.
pub fn link(text: &str) -> Res<(String, String)> {
    let bad = "Colle un lien qui commence par https://, comme https://github.com/nom/projet.";
    let u = Url::parse(text.trim()).map_err(|_| bad)?;
    if u.scheme() != "https" || text.len() > 500 || !u.username().is_empty() || u.password().is_some() || u.query().is_some() {
        return Err(bad.into());
    }
    let mut parts: Vec<&str> = u.path_segments().ok_or(bad)?.filter(|p| !p.is_empty()).collect();
    // Adresse copiée depuis une page du dépôt, comme …/tree/main.
    if matches!(u.host_str(), Some("github.com")) {
        parts.truncate(2);
    } else if let Some(i) = parts.iter().position(|p| *p == "-") {
        parts.truncate(i);
    }
    let name = parts.last().map(|n| n.trim_end_matches(".git").to_string()).unwrap_or_default();
    let ok = parts.len() >= 2 && !name.is_empty() && !name.starts_with(['.', '-']) && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !ok {
        return Err(bad.into());
    }
    Ok((format!("{}/{}", u.origin().ascii_serialization(), parts.join("/")), name))
}

pub fn clone_link(url: &str, dest: &Path) -> Res<Command> {
    let mut c = Command::new(find_exe("git.exe").ok_or("Git est introuvable dans le PATH.")?);
    c.args(["clone", "--", url]).arg(dest).env("GIT_TERMINAL_PROMPT", "0").env("GIT_ALLOW_PROTOCOL", "https");
    Ok(c)
}

// ------------------------------------------------------------ HoneyClone

pub fn home() -> Option<PathBuf> {
    let d = std::env::var_os("HC_DIR").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join("honeyclone")))?;
    d.join("honeyclone.py").is_file().then_some(d)
}

/// `args` commence par un fichier de HoneyClone, ou par `-c` et un court programme.
fn python(args: &[&str], limit: u64, stop: Option<&AtomicBool>) -> Res<std::process::Output> {
    let dir = home().ok_or("HoneyClone est introuvable sur cette machine.")?;
    let exe = find_exe("python.exe").ok_or("Python est introuvable : HoneyClone en a besoin.")?;
    let mut c = Command::new(exe);
    c.args(args).current_dir(&dir).env("PYTHONUTF8", "1").env("PYTHONDONTWRITEBYTECODE", "1").env("NO_COLOR", "1");
    exec::run(&mut c, None, Duration::from_secs(limit), stop)
}

fn unknown(note: String) -> Verdict {
    Verdict { level: "unknown", reasons: vec![], note, deep: false }
}

/// Réponse de HoneyClone : une ligne JSON.
fn parse(out: &[u8], deep: bool) -> Option<Verdict> {
    let t = String::from_utf8_lossy(out);
    let j: serde_json::Value = t.lines().rev().find_map(|l| serde_json::from_str(l).ok())?;
    let list = |k: &str| j[k].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(french).collect::<Vec<_>>();
    let level = match j["verdict"].as_str()? {
        "CAUGHT" => "caught",
        "SUSPECT" => "suspect",
        "NOTHING FOUND" | "NOTHING SEEN" => "clean",
        _ => "unknown",
    };
    let note = if level == "unknown" { format!("Ce projet n'a pas pu être testé. {}", j["why"].as_str().unwrap_or("")).trim().to_string() } else { String::new() };
    Some(Verdict { level, reasons: [list("facts"), list("signs")].concat(), note, deep })
}

fn quick(dir: &Path, stop: &AtomicBool) -> Verdict {
    match python(&["honeyclone.py", "light-check", &dir.display().to_string()], 180, Some(stop)) {
        Ok(o) => parse(&o.stdout, false).unwrap_or_else(|| unknown("HoneyClone n'a pas pu lire ce projet. Vérifie ta connexion Internet.".into())),
        Err(e) => unknown(e),
    }
}

/// `C:\a b` devient `/mnt/c/a b`.
fn inside(p: &Path) -> Option<String> {
    let s = p.display().to_string();
    let (d, rest) = s.split_once(":\\")?;
    (d.len() == 1).then(|| format!("/mnt/{}/{}", d.to_ascii_lowercase(), rest.replace('\\', "/")))
}

fn wsl() -> Res<Command> {
    let mut c = Command::new(find_exe("wsl.exe").ok_or("La machine isolée a besoin de WSL.")?);
    c.args(["-d", &std::env::var("HONEYCLONE_DISTRO").unwrap_or("Ubuntu".into()), "--exec"]);
    Ok(c)
}

/// Le code tourne dans la machine isolée de HoneyClone, sans réseau et avec de faux secrets.
fn deep(dir: &Path, stop: &AtomicBool, gentle: bool) -> Verdict {
    let go = || -> Res<Verdict> {
        let hc = home().and_then(|h| inside(&h.join("honeyclone.py"))).ok_or("HoneyClone est introuvable sur cette machine.")?;
        let at = inside(dir).ok_or("Ce dossier n'est pas accessible depuis WSL.")?;
        let r = exec::run(wsl()?.args(["env", if gentle { "BR_MACHINES=1" } else { "HC=1" }, "timeout", "2400", "python3", &hc, "check", &at]), None, Duration::from_secs(2460), Some(stop));
        if r.is_err() {
            // Arrêter wsl.exe ne suffit pas : `timeout` transmet l'arrêt aux machines qu'il a lancées.
            let mark = dir.file_name().unwrap_or_default().to_string_lossy().trim_start_matches('.').to_string();
            let _ = exec::run(wsl()?.args(["pkill", "-TERM", "-f", &format!("^timeout.*{mark}")]), None, Duration::from_secs(20), None);
        }
        parse(&r?.stdout, true).ok_or("La machine isolée n'a pas donné de réponse.".into())
    };
    go().unwrap_or_else(|e| Verdict { deep: true, ..unknown(e) })
}

/// Avant d'installer un paquet : malware déjà connu ? Sans HoneyClone ni réseau, on n'empêche rien.
pub fn known_malware(package: &str, version: &str) -> bool {
    // Nom et version séparés : « light npm:nom@version » prend la version pour une partie du nom.
    const ASK: &str = "import sys, lookout; print('DANGER' if lookout.osv([('npm', sys.argv[1], sys.argv[2])]) else 'RIEN')";
    python(&["-c", ASK, package, version], 40, None).is_ok_and(|o| o.stdout.starts_with(b"DANGER"))
}

/// Phrases de HoneyClone, en français. Une phrase inconnue reste telle quelle.
fn french(s: &str) -> String {
    const T: &[(&str, &str)] = &[
        ("its install hook ({}) downloads or runs code from the internet", "son installation ({}) télécharge ou exécute du code venu d'Internet"),
        ("starts {} as soon as the folder is opened in VS Code", "lance {} dès l'ouverture du dossier dans VS Code"),
        ("downloads a script and runs it ({})", "télécharge un script et l'exécute ({})"),
        ("runs code it decodes first ({})", "décode du code caché, puis l'exécute ({})"),
        ("is scrambled to be unreadable ({})", "contient du code rendu illisible exprès ({})"),
        ("hides a large encoded block next to code that runs things ({})", "cache un gros bloc encodé à côté de code qui lance des programmes ({})"),
        ("names places where browsers and wallets keep secrets ({})", "nomme des endroits où navigateurs et portefeuilles gardent leurs secrets ({})"),
        ("sets something to start with the computer ({})", "installe quelque chose au démarrage de l'ordinateur ({})"),
        ("holds a {} bot address, often used to receive stolen data", "contient une adresse de robot {}, souvent utilisée pour recevoir des données volées"),
        ("contacts {}, a throwaway host, tunnel or paste site", "contacte {}, un hébergement jetable ou un tunnel"),
        ("asks {} where the computer is, as stealers do first", "demande à {} où se trouve l'ordinateur, comme le font les voleurs de données"),
        ("calls an address written in the code: {}", "appelle une adresse écrite dans le code : {}"),
        ("names a Windows program to download ({})", "nomme un programme Windows à télécharger ({})"),
        ("downloaded a program from {}", "a téléchargé un programme depuis {}"),
        ("sends usage statistics to {} while installing or loading", "envoie des statistiques à {} pendant l'installation"),
        ("opened {}, a fake secret", "a ouvert {}, un faux secret"),
        ("changed {}, so it comes back later", "a modifié {} pour revenir plus tard"),
        ("sent the computer's name to {}", "a envoyé le nom de l'ordinateur à {}"),
        ("called {}, a service made to collect what scripts send", "a appelé {}, un service qui collecte ce que les scripts envoient"),
        ("sent data to {} while installing or loading", "a envoyé des données à {} pendant l'installation"),
        ("downloaded code from {} and ran it while installing or loading", "a téléchargé du code depuis {} et l'a exécuté pendant l'installation"),
        ("sent a fake secret out", "a envoyé un faux secret à l'extérieur"),
    ];
    for (en, fr) in T {
        let (a, b) = en.split_once("{}").unwrap_or((en, ""));
        if let Some(x) = s.strip_prefix(a).and_then(|r| r.strip_suffix(b)).filter(|x| en.contains("{}") || x.is_empty()) {
            return fr.replace("{}", x);
        }
    }
    if let Some((p, id)) = s.strip_prefix("depends on ").and_then(|r| r.split_once(", known malware (")) {
        return format!("dépend de {p}, un malware connu ({}", id.replace(" on ", " sur "));
    }
    s.into()
}

// ------------------------------------------------------------ étapes

impl Cloner {
    pub fn new(data: &Path) -> Arc<Cloner> {
        let note = data.join("clone-en-cours");
        // Reste d'un clonage interrompu par un arrêt brutal.
        if let Ok(p) = fs::read_to_string(&note) {
            std::thread::spawn(move || wipe(Path::new(&p)));
            let _ = fs::remove_file(&note);
        }
        Arc::new(Cloner { note, view: Mutex::new(None), held: Mutex::new(None), stop: AtomicBool::new(false), gentle: AtomicBool::new(false) })
    }

    pub fn view(&self) -> Option<View> {
        self.view.lock().unwrap().clone()
    }

    fn set(&self, stage: Stage) {
        if let Some(v) = &mut *self.view.lock().unwrap() {
            v.stage = stage;
        }
    }

    pub fn start(self: &Arc<Self>, name: &str, parent: &Path, care: Care, make: impl FnOnce(&Path) -> Res<Command> + Send + 'static, add: Add) -> Res<()> {
        let dest = parent.join(name);
        if dest.exists() {
            return Err(format!("{} existe déjà.", dest.display()));
        }
        {
            let mut v = self.view.lock().unwrap();
            if v.as_ref().is_some_and(|v| matches!(v.stage, Stage::Working { .. } | Stage::Ask { .. })) {
                return Err("Un clonage est déjà en cours.".into());
            }
            *v = Some(View { name: name.into(), stage: Stage::Working { step: "Téléchargement".into() } });
        }
        self.stop.store(false, Ordering::SeqCst);
        self.gentle.store(care.gentle, Ordering::SeqCst);
        let at = parent.join(format!("{PREFIX}{:x}", crate::store::now()));
        let _ = fs::write(&self.note, at.display().to_string());
        let me = self.clone();
        std::thread::spawn(move || {
            let r = make(&at).and_then(|mut c| exec::run(&mut c, None, Duration::from_secs(1800), Some(&me.stop))).and_then(|o| {
                if o.status.success() {
                    return Ok(());
                }
                let e = String::from_utf8_lossy(&o.stderr).into_owned();
                Err(e.lines().rev().find(|l| l.starts_with("fatal") || l.starts_with("error")).unwrap_or("Git a échoué.").to_string())
            });
            if let Err(message) = r {
                wipe(&at);
                return me.set(Stage::Failed { message });
            }
            if !care.check {
                return me.settle(Held { at, dest, verdict: Verdict { level: "skipped", reasons: vec![], note: String::new(), deep: false } }, add);
            }
            me.set(Stage::Working { step: "Lecture du code par HoneyClone".into() });
            let mut v = quick(&at, &me.stop);
            if care.thorough && v.level != "caught" {
                me.set(Stage::Working { step: "Test dans la machine isolée".into() });
                v = worst(v, deep(&at, &me.stop, care.gentle));
            }
            me.settle(Held { at, dest, verdict: v }, add);
        });
        Ok(())
    }

    /// Décide de la suite d'après le verdict.
    fn settle(&self, h: Held, add: Add) {
        if self.stop.load(Ordering::SeqCst) {
            wipe(&h.at);
            return self.set(Stage::Failed { message: "Annulé. Rien n'a été gardé.".into() });
        }
        match h.verdict.level {
            "clean" | "skipped" => self.keep(h, add),
            "caught" => {
                wipe(&h.at);
                self.set(Stage::Refused { verdict: h.verdict });
            }
            _ => {
                let verdict = h.verdict.clone();
                *self.held.lock().unwrap() = Some(h);
                self.set(Stage::Ask { verdict });
            }
        }
    }

    fn keep(&self, h: Held, add: Add) {
        // Un antivirus peut tenir un fichier un court instant.
        let mut r = Err("ce dossier existe déjà".to_string());
        for _ in 0..20 {
            if h.dest.exists() {
                break;
            }
            r = fs::rename(&h.at, &h.dest).map_err(|e| e.to_string());
            if r.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if let Err(e) = r {
            wipe(&h.at);
            return self.set(Stage::Failed { message: format!("Impossible de créer {} : {e}.", h.dest.display()) });
        }
        let _ = fs::remove_file(&self.note);
        let project = add(h.verdict.level, &h.dest);
        self.set(Stage::Done { project, dir: h.dest.display().to_string(), verdict: h.verdict });
    }

    /// Réponse de l'utilisateur : « keep », « drop » ou « deep ».
    pub fn decide(self: &Arc<Self>, what: &str, add: Add) -> Res<()> {
        let h = self.held.lock().unwrap().take().ok_or("Ce clonage n'attend plus de réponse.")?;
        match what {
            "keep" => self.keep(h, add),
            "deep" => {
                self.set(Stage::Working { step: "Test dans la machine isolée".into() });
                let me = self.clone();
                std::thread::spawn(move || {
                    let verdict = worst(h.verdict, deep(&h.at, &me.stop, me.gentle.load(Ordering::SeqCst)));
                    me.settle(Held { verdict, ..h }, add);
                });
            }
            _ => {
                wipe(&h.at);
                *self.view.lock().unwrap() = None;
            }
        }
        Ok(())
    }

    /// Arrête le travail en cours, ou oublie un résultat déjà lu.
    pub fn cancel(&self) {
        let mut v = self.view.lock().unwrap();
        match v.as_ref().map(|v| &v.stage) {
            Some(Stage::Working { .. }) => self.stop.store(true, Ordering::SeqCst),
            Some(Stage::Ask { .. }) | None => {}
            _ => *v = None,
        }
    }

    /// Avant de quitter : rien ne reste en attente.
    pub fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.held.lock().unwrap().take() {
            wipe(&h.at);
        }
    }
}

/// Un test propre n'efface pas les signes vus à la lecture : ils restent affichés, et l'utilisateur décide.
fn worst(read: Verdict, ran: Verdict) -> Verdict {
    let rank = |v: &Verdict| ["clean", "unknown", "suspect", "caught"].iter().position(|x| *x == v.level).unwrap_or(1);
    let level = if rank(&ran) >= rank(&read) { ran.level } else { read.level };
    let mut reasons = ran.reasons;
    reasons.extend(read.reasons.into_iter().filter(|r| !reasons.contains(r)).collect::<Vec<_>>());
    let note = if ran.level == "clean" && level != "clean" { "La machine isolée n'a rien vu de mauvais, mais la lecture a trouvé ces signes.".into() } else if ran.note.is_empty() { read.note } else { ran.note };
    Verdict { level, reasons, note, deep: ran.level != "unknown" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liens_acceptes_et_refuses() {
        let ok = |t: &str| link(t).unwrap();
        assert_eq!(ok("https://github.com/moi/app.git"), ("https://github.com/moi/app.git".into(), "app".into()));
        assert_eq!(ok(" https://github.com/moi/app/tree/main/src "), ("https://github.com/moi/app".into(), "app".into()));
        assert_eq!(ok("https://gitlab.com/g/s/app/-/tree/main").0, "https://gitlab.com/g/s/app");
        for bad in ["", "moi/app", "http://github.com/a/b", "ssh://git@github.com/a/b", "ext::sh -c calc", "--upload-pack=x", "https://u:p@github.com/a/b", "https://github.com/seul", "https://github.com/a/..", "https://github.com/a/-x", "https://github.com/a/b%20c"] {
            assert!(link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn un_paquet_ordinaire_n_est_pas_bloque() {
        assert!(!known_malware("zod", "4.3.0"));
    }

    #[test]
    fn lit_et_combine_les_verdicts() {
        let v = parse(b"bruit\n{\"verdict\":\"SUSPECT\",\"facts\":[],\"signs\":[\"calls an address written in the code: 1.2.3.4\",\"new sentence\"]}\n", false).unwrap();
        assert_eq!((v.level, v.reasons[0].as_str(), v.reasons[1].as_str()), ("suspect", "appelle une adresse écrite dans le code : 1.2.3.4", "new sentence"));
        assert!(parse(b"Traceback", false).is_none());
        let clean = Verdict { level: "clean", reasons: vec![], note: String::new(), deep: true };
        let w = worst(v.clone(), clean.clone());
        assert!(w.level == "suspect" && w.reasons.len() == 2 && w.deep);
        assert_eq!(worst(clean, Verdict { level: "caught", ..v }).level, "caught");
        assert_eq!(french("depends on x@1, known malware (MAL-1 on osv.dev)"), "dépend de x@1, un malware connu (MAL-1 sur osv.dev)");
        assert_eq!(inside(Path::new(r"C:\a b\c")).unwrap(), "/mnt/c/a b/c");
    }

    /// Vrai HoneyClone, dépôts locaux inventés : l'un propre, l'autre qui nomme un portefeuille.
    #[test]
    fn un_depot_n_arrive_qu_apres_le_verdict() {
        if home().is_none() || find_exe("python.exe").is_none() {
            return println!("HoneyClone absent : essai passé");
        }
        let root = std::env::temp_dir().join(format!("portique-honey-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data")).unwrap();
        fs::create_dir_all(root.join("chez moi")).unwrap();
        let make = |name: &str, code: &str| {
            let d = root.join(name);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("package.json"), r#"{"name":"x","scripts":{"dev":"node a.js"}}"#).unwrap();
            fs::write(d.join("a.js"), code).unwrap();
            for a in [&["init", "-q"][..], &["add", "."], &["-c", "user.name=x", "-c", "user.email=x@x", "-c", "commit.gpgsign=false", "commit", "-qm", "x"]] {
                assert!(Command::new("git").args(a).current_dir(&d).status().unwrap().success());
            }
            d
        };
        let c = Cloner::new(&root.join("data"));
        let add: Add = Arc::new(|_, d| Some(d.file_name()?.to_string_lossy().into_owned()));
        let end = |c: &Cloner| loop {
            match c.view().unwrap().stage {
                Stage::Working { .. } => std::thread::sleep(Duration::from_millis(100)),
                s => return s,
            }
        };
        let home_dir = root.join("chez moi");
        let go = |from: PathBuf, name: &str, check: bool| {
            c.start(name, &home_dir, Care { check, thorough: false, gentle: false }, move |to| {
                let mut g = Command::new("git");
                g.args(["clone", "-q", "--"]).arg(from).arg(to);
                Ok(g)
            }, add.clone()).unwrap();
            end(&c)
        };
        let s = go(make("propre", "console.log('bonjour')"), "propre", true);
        assert!(matches!(&s, Stage::Done { project: Some(p), .. } if p == "propre"), "{}", serde_json::to_string(&s).unwrap());
        assert!(home_dir.join("propre/a.js").is_file());

        let bad = make("louche", "require('https').get('http://203.0.113.9/x');const p=process.env.APPDATA+'/Exodus/exodus.wallet'; require('fs').readFileSync(p)");
        let s = go(bad.clone(), "louche", true);
        assert!(matches!(&s, Stage::Ask { verdict } if verdict.level == "suspect" && !verdict.reasons.is_empty()), "{}", serde_json::to_string(&s).unwrap());
        assert!(!home_dir.join("louche").exists(), "rien n'arrive avant la réponse");
        c.decide("drop", add.clone()).unwrap();
        assert_eq!(fs::read_dir(&home_dir).unwrap().count(), 1, "le dossier d'attente est effacé");
        assert!(c.view().is_none() && c.decide("keep", add.clone()).is_err());
        let s = go(bad, "louche", false);
        assert!(matches!(&s, Stage::Done { verdict, .. } if verdict.level == "skipped"), "désactivé : gardé sans question");
        fs::remove_dir_all(root).unwrap();
    }
}
