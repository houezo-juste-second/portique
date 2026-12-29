//! Sessions Claude Code : liste, reprise et terminaux. Portique lance le programme officiel et ne lit jamais ses jetons.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::{docker, pty::Pty, store, win};

type Res<T> = Result<T, String>;

/// Variables posées par Claude Code pour ses propres enfants : une session lancée d'ici est indépendante.
const NESTED: &[&str] = &["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SSE_PORT"];
const PART: u64 = 256 * 1024;
/// Sortie gardée par terminal, pour le réafficher.
const KEEP: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub title: String,
    pub dir: String,
    pub exists: bool,
    /// Millisecondes depuis 1970.
    pub updated: u64,
    /// Processus qui la tient ouverte, s'il y en a un.
    pub pid: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Terminal {
    pub id: u32,
    pub session: Option<String>,
    pub dir: String,
    pub over: bool,
    /// Part du contexte utilisée, en pourcentage, dès que Claude l'a annoncée.
    pub context: Option<f64>,
    pub news: Option<News>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Window {
    pub used: f64,
    /// Secondes depuis 1970.
    pub resets: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub at: u64,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub installed: bool,
    pub logged_in: bool,
    pub email: String,
    pub plan: String,
}

struct Screen {
    kept: Vec<u8>,
    sink: Option<Channel<InvokeResponseBody>>,
}

struct Term {
    id: u32,
    session: Option<String>,
    dir: PathBuf,
    pty: Pty,
    screen: Mutex<Screen>,
    over: AtomicBool,
    /// Partie d'elle-même, par exemple avec /exit : inutile de proposer de la rouvrir.
    left: AtomicBool,
    news: Mutex<Option<News>>,
}

/// Ce que Claude vient de signaler.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum News {
    Done,
    Ask,
}

type Seen = HashMap<PathBuf, (u64, u64, Option<Session>)>;

pub struct Claude {
    data: PathBuf,
    next: AtomicU32,
    terms: Mutex<Vec<Arc<Term>>>,
    seen: Mutex<Seen>,
    account: Mutex<Option<(Instant, Account)>>,
    /// Sessions ouvertes quand Portique s'est arrêté la dernière fois.
    lost: Mutex<Vec<String>>,
    /// Dernière liste écrite. `None` une fois la fermeture commencée : la liste reste alors telle quelle.
    kept: Mutex<Option<Vec<String>>>,
    /// Terminal demandé en cliquant sur une notification.
    wanted: Mutex<Option<u32>>,
}

fn exe() -> Res<PathBuf> {
    let own = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(r".local\bin\claude.exe"));
    own.filter(|p| p.is_file())
        .or_else(|| docker::find_exe("claude.exe"))
        .ok_or("Claude Code est introuvable. Installe sa version Windows, puis relance Portique.".into())
}

fn home() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude")))
}

pub fn valid_id(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })
}

/// Nom de dossier que Claude donne à un chemin.
fn slug(dir: &str) -> String {
    dir.encode_utf16().map(|c| char::from_u32(c.into()).filter(char::is_ascii_alphanumeric).unwrap_or('-')).collect()
}

/// Début et fin du fichier : une conversation peut dépasser 100 Mo.
fn ends(p: &Path) -> std::io::Result<String> {
    let mut f = File::open(p)?;
    let len = f.metadata()?.len();
    let mut b = Vec::new();
    (&mut f).take(PART).read_to_end(&mut b)?;
    if len > PART {
        b.push(b'\n');
        f.seek(SeekFrom::Start(len.saturating_sub(PART).max(PART)))?;
        f.take(PART).read_to_end(&mut b)?;
    }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

fn short(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 90 { s.chars().take(89).collect::<String>() + "…" } else { s }
}

/// Le format appartient à Claude et peut changer : tout champ absent a un repli, et la session reste ouvrable.
fn parse(id: &str, folder: &str, text: &str, updated: u64) -> Option<Session> {
    let (mut title, mut named, mut first, mut dir, mut last_dir, mut talk) = (None, None, None, None, None, false);
    for j in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        if let Some(c) = j["cwd"].as_str() {
            if dir.is_none() && slug(c).eq_ignore_ascii_case(folder) {
                dir = Some(c.to_string());
            }
            last_dir = Some(c.to_string());
        }
        // Sessions d'un programme, et non d'une personne.
        if j["entrypoint"].as_str().is_some_and(|e| e.starts_with("sdk")) {
            return None;
        }
        match j["type"].as_str() {
            Some("custom-title") => named = j["customTitle"].as_str().map(short).or(named),
            Some("ai-title") => title = j["aiTitle"].as_str().map(short).or(title),
            Some("user") if j["isMeta"] != true => {
                talk = true;
                let c = &j["message"]["content"];
                let t = c.as_str().or_else(|| c.as_array()?.iter().find_map(|x| x["text"].as_str()));
                if first.is_none() {
                    first = t.map(str::trim).filter(|t| !t.is_empty() && !t.starts_with('<')).map(short);
                }
            }
            Some("assistant") => talk = true,
            _ => {}
        }
    }
    let dir = dir.or(last_dir)?;
    talk.then(|| Session {
        id: id.into(),
        title: named.or(title).or(first).unwrap_or("Session sans titre".into()),
        exists: Path::new(&dir).is_dir(),
        dir,
        updated,
        pid: None,
    })
}

/// Sessions ouvertes en ce moment, y compris hors de Portique : identifiant par processus.
fn open_now(home: &Path) -> HashMap<u32, String> {
    let procs = win::processes();
    let Ok(d) = fs::read_dir(home.join("sessions")) else { return HashMap::new() };
    d.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let j: Value = serde_json::from_slice(&fs::read(e.path()).ok()?).ok()?;
            let (pid, id) = (j["pid"].as_u64()? as u32, j["sessionId"].as_str()?);
            // Le numéro peut avoir été repris par un autre programme.
            let alive = procs.get(&pid).is_some_and(|p| ["claude", "node"].iter().any(|n| p.name.to_ascii_lowercase().starts_with(n)));
            (alive && valid_id(id)).then(|| (pid, id.to_string()))
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Start {
    New,
    Resume { session: String },
    /// Copie : l'originale peut rester ouverte ailleurs.
    Fork { session: String },
    Move { session: String },
}

impl Claude {
    pub fn new(data: &Path) -> Claude {
        // Restes d'une exécution précédente.
        let _ = fs::remove_dir_all(data.join(CONTEXT));
        let _ = fs::remove_dir_all(data.join(EVENTS));
        for f in fs::read_dir(data).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with(&format!("{USAGE}.")) {
                let _ = fs::remove_file(f.path());
            }
        }
        let lost: Vec<String> = fs::read(data.join(OPEN)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let lost: Vec<String> = lost.into_iter().filter(|s| valid_id(s)).take(20).collect();
        Claude { kept: Mutex::new(Some(lost.clone())), lost: Mutex::new(lost), wanted: Default::default(), data: data.into(), next: AtomicU32::new(1), terms: Default::default(), seen: Default::default(), account: Default::default() }
    }

    pub fn sessions(&self) -> Vec<Session> {
        let Some(home) = home() else { return vec![] };
        let open: HashMap<String, u32> = open_now(&home).into_iter().map(|(p, s)| (s, p)).collect();
        let mut seen = self.seen.lock().unwrap();
        let mut next = Seen::new();
        for folder in fs::read_dir(home.join("projects")).into_iter().flatten().flatten() {
            let name = folder.file_name().to_string_lossy().into_owned();
            for f in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
                let p = f.path();
                let id = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                if p.extension().is_none_or(|x| x != "jsonl") || !valid_id(&id) {
                    continue;
                }
                let Ok(m) = f.metadata() else { continue };
                let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
                let s = match seen.remove(&p) {
                    Some((len, t, s)) if (len, t) == (m.len(), at) => s,
                    _ => ends(&p).ok().and_then(|t| parse(&id, &name, &t, at)),
                };
                next.insert(p, (m.len(), at, s));
            }
        }
        *seen = next;
        let mut v: Vec<Session> = seen.values().filter_map(|x| x.2.clone()).map(|s| Session { pid: open.get(&s.id).copied(), ..s }).collect();
        v.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        v
    }

    pub fn session(&self, id: &str) -> Res<Session> {
        self.sessions().into_iter().find(|s| s.id == id).ok_or("Cette session n'existe plus.".into())
    }

    /// Une session peut changer d'identifiant en cours de route : celui du processus fait foi.
    pub fn terminals(&self) -> Vec<Terminal> {
        let terms = self.terms.lock().unwrap();
        if terms.is_empty() {
            return vec![];
        }
        let open = home().map(|h| open_now(&h)).unwrap_or_default();
        terms
            .iter()
            .map(|t| {
                let session = open.get(&t.pty.pid).cloned().or_else(|| t.session.clone());
                let context = session.as_ref().and_then(|s| fs::read_to_string(self.data.join(CONTEXT).join(s)).ok()?.parse().ok());
                Terminal { id: t.id, session, dir: t.dir.display().to_string(), over: t.over.load(Ordering::SeqCst), context, news: *t.news.lock().unwrap() }
            })
            .collect()
    }

    pub fn any_open(&self) -> bool {
        self.terms.lock().unwrap().iter().any(|t| !t.over.load(Ordering::SeqCst))
    }

    /// `dir` vient d'un projet, d'une session existante ou du sélecteur de Windows, jamais d'un texte de l'interface.
    pub fn start(self: &Arc<Self>, what: Start, dir: Option<PathBuf>, cols: u16, rows: u16) -> Res<u32> {
        let exe = exe()?;
        let (id, fork) = match &what {
            Start::New => (None, false),
            Start::Resume { session } | Start::Move { session } => (Some(session), false),
            Start::Fork { session } => (Some(session), true),
        };
        let mut args: Vec<String> = vec![];
        let mut home_dir = None;
        if let Some(id) = id {
            let s = self.session(id)?;
            if !fork && s.pid.is_some() {
                return Err("Cette session est déjà ouverte ailleurs. Ferme-la d'abord, ou continue-la dans une copie.".into());
            }
            args.extend(["--resume".into(), s.id]);
            if fork {
                args.push("--fork-session".into());
            }
            home_dir = Some(PathBuf::from(s.dir)).filter(|d| d.is_dir());
        }
        let dir = match (&what, dir) {
            (Start::Move { .. }, Some(to)) => {
                args.push(format!("/cd {}", to.display()));
                // Le dossier d'origine peut avoir disparu : c'est même une bonne raison de déplacer la session.
                home_dir.unwrap_or(to)
            }
            (_, d) => d.or(home_dir).ok_or("Le dossier de cette session n'existe plus. Transfère-la dans un autre dossier.")?,
        };
        if !dir.is_dir() {
            return Err("Ce dossier est introuvable.".into());
        }
        if let Some(s) = self.settings() {
            args.splice(0..0, ["--settings".to_string(), s]);
        }
        if let Some(id) = id {
            self.lost.lock().unwrap().retain(|s| s != id);
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (pty, mut out) = Pty::spawn(&exe, &args, &dir, NESTED, cols, rows).map_err(|e| format!("Claude Code n'a pas pu démarrer : {e}"))?;
        let t = Arc::new(Term {
            id: self.next.fetch_add(1, Ordering::SeqCst),
            // Une copie reçoit un nouvel identifiant.
            session: id.filter(|_| !fork).cloned(),
            dir,
            pty,
            screen: Mutex::new(Screen { kept: vec![], sink: None }),
            over: AtomicBool::new(false),
            left: AtomicBool::new(false),
            news: Mutex::new(None),
        });
        self.terms.lock().unwrap().push(t.clone());
        let r = t.clone();
        std::thread::spawn(move || {
            let mut b = vec![0u8; 64 * 1024];
            while let Ok(n @ 1..) = out.read(&mut b) {
                r.screen.lock().unwrap().push(&b[..n]);
            }
        });
        let w = t.clone();
        std::thread::spawn(move || {
            w.left.store(w.pty.wait() == 0, Ordering::SeqCst);
            w.pty.close();
            w.over.store(true, Ordering::SeqCst);
        });
        Ok(t.id)
    }

    fn term(&self, id: u32) -> Res<Arc<Term>> {
        self.terms.lock().unwrap().iter().find(|t| t.id == id).cloned().ok_or("Ce terminal est fermé.".into())
    }

    /// Renvoie tout ce qui a été affiché, puis la suite en direct.
    pub fn attach(&self, id: u32, sink: Channel<InvokeResponseBody>) -> Res<()> {
        let t = self.term(id)?;
        let mut s = t.screen.lock().unwrap();
        let _ = sink.send(InvokeResponseBody::Raw(s.kept.clone()));
        s.sink = Some(sink);
        Ok(())
    }

    pub fn write(&self, id: u32, data: &str) -> Res<()> {
        let t = self.term(id)?;
        // xterm signale aussi l'entrée et la sortie du curseur : ce n'est pas une réponse.
        if !matches!(data, "\u{1b}[I" | "\u{1b}[O") {
            *t.news.lock().unwrap() = None;
        }
        t.pty.write(data.as_bytes()).map_err(|_| "Cette session est terminée.".into())
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) -> Res<()> {
        self.term(id)?.pty.resize(cols, rows);
        Ok(())
    }

    pub fn close(&self, id: u32) -> Res<()> {
        let t = self.term(id)?;
        self.terms.lock().unwrap().retain(|x| x.id != id);
        t.screen.lock().unwrap().sink = None;
        t.pty.close();
        Ok(())
    }

    /// L'utilisateur a ce terminal sous les yeux.
    pub fn read(&self, id: u32) {
        if let Ok(t) = self.term(id) {
            *t.news.lock().unwrap() = None;
        }
    }

    /// Sessions à proposer après une coupure : encore là, et ouvertes nulle part.
    pub fn lost(&self) -> Vec<Session> {
        let ids = self.lost.lock().unwrap().clone();
        if ids.is_empty() {
            return vec![];
        }
        self.sessions().into_iter().filter(|s| ids.contains(&s.id) && s.exists && s.pid.is_none()).collect()
    }

    pub fn forget_lost(&self) {
        self.lost.lock().unwrap().clear();
    }

    pub fn want(&self, id: u32) {
        *self.wanted.lock().unwrap() = Some(id);
    }

    pub fn take_wanted(&self) -> Option<u32> {
        self.wanted.lock().unwrap().take()
    }

    /// Appelé chaque seconde : note les sessions ouvertes et relève ce que Claude a signalé.
    pub fn tick(&self) -> Vec<(u32, News, String)> {
        let terms = self.terminals();
        {
            let gone: Vec<u32> = self.terms.lock().unwrap().iter().filter(|t| t.left.load(Ordering::SeqCst)).map(|t| t.id).collect();
            let mut now = self.lost.lock().unwrap().clone();
            now.extend(terms.iter().filter(|t| !gone.contains(&t.id)).filter_map(|t| t.session.clone()));
            let mut kept = self.kept.lock().unwrap();
            if kept.as_ref().is_some_and(|k| *k != now) {
                let tmp = self.data.join(format!("{OPEN}.tmp"));
                if fs::write(&tmp, serde_json::to_vec(&now).unwrap_or_default()).is_ok() && fs::rename(&tmp, self.data.join(OPEN)).is_ok() {
                    *kept = Some(now);
                }
            }
        }
        let mut out = vec![];
        for f in fs::read_dir(self.data.join(EVENTS)).into_iter().flatten().flatten() {
            let id = f.file_name().to_string_lossy().into_owned();
            let news = match fs::read_to_string(f.path()).unwrap_or_default().as_str() {
                "ask" => News::Ask,
                "done" => News::Done,
                _ => continue,
            };
            let _ = fs::remove_file(f.path());
            let Some(t) = terms.iter().find(|t| t.session.as_deref() == Some(&id)) else { continue };
            if let Ok(t) = self.term(t.id) {
                *t.news.lock().unwrap() = Some(news);
            }
            let title = self.session(&id).map(|s| s.title).unwrap_or("Nouvelle session".into());
            out.push((t.id, news, title));
        }
        out
    }

    /// Avant de quitter : chaque session est prévenue et finit d'écrire sa conversation.
    pub fn close_all(&self) {
        *self.kept.lock().unwrap() = None;
        let all: Vec<_> = self.terms.lock().unwrap().drain(..).collect();
        let hs: Vec<_> = all.into_iter().map(|t| std::thread::spawn(move || t.pty.close())).collect();
        for h in hs {
            let _ = h.join();
        }
    }

    pub fn account(&self, fresh: bool) -> Account {
        if let Some((at, a)) = &*self.account.lock().unwrap() {
            if !fresh && at.elapsed() < Duration::from_secs(300) {
                return a.clone();
            }
        }
        let j: Option<Value> = exe().ok().map(|e| {
            let mut c = Command::new(e);
            c.args(["auth", "status", "--json"]);
            docker::output(&mut c, Duration::from_secs(15)).ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default()
        });
        let g = |k: &str| j.as_ref().and_then(|j| j[k].as_str()).unwrap_or("").to_string();
        let a = Account {
            installed: j.is_some(),
            logged_in: j.as_ref().is_some_and(|j| j["loggedIn"] == true),
            email: g("email"),
            plan: g("subscriptionType"),
        };
        *self.account.lock().unwrap() = Some((Instant::now(), a.clone()));
        a
    }

    /// Dernier relevé connu. Une fenêtre déjà remise à zéro n'est plus montrée.
    pub fn usage(&self) -> Option<Usage> {
        let mut u: Usage = serde_json::from_slice(&fs::read(self.data.join(USAGE)).ok()?).ok()?;
        let now = store::now() / 1000;
        u.five_hour = u.five_hour.filter(|w| w.resets > now);
        u.seven_day = u.seven_day.filter(|w| w.resets > now);
        (u.five_hour.is_some() || u.seven_day.is_some()).then_some(u)
    }

    /// Claude transmet l'utilisation à sa barre d'état : Portique se fait passer pour elle,
    /// seulement dans les sessions qu'il lance, et sauf si l'utilisateur a déjà la sienne.
    ///
    /// Même principe pour savoir quand il a fini ou attend un accord. Tes propres réglages restent actifs.
    fn settings(&self) -> Option<String> {
        let mine = fs::read(home()?.join("settings.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let has_line = mine.is_some_and(|j| !j["statusLine"].is_null());
        let exe = win::short_path(&std::env::current_exe().ok()?)?.replace('\\', "/");
        // Lu par bash ou PowerShell selon le poste : aucun caractère à protéger.
        if !exe.chars().all(|c| c.is_alphanumeric() || "/:._~-".contains(c)) {
            return None;
        }
        let hook = serde_json::json!([{ "hooks": [{ "type": "command", "command": format!("{exe} {EVENT}"), "timeout": 10 }] }]);
        let mut j = serde_json::json!({ "hooks": { "Stop": hook, "Notification": hook } });
        if !has_line {
            j["statusLine"] = serde_json::json!({ "type": "command", "command": format!("{exe} {STATUS}") });
        }
        Some(j.to_string())
    }
}

impl Screen {
    fn push(&mut self, b: &[u8]) {
        self.kept.extend_from_slice(b);
        if self.kept.len() > KEEP + KEEP / 4 {
            // Coupe à une fin de ligne, jamais au milieu d'un caractère.
            let from = self.kept.len() - KEEP;
            let at = self.kept[from..].iter().position(|c| *c == b'\n').map_or(from, |i| from + i + 1);
            self.kept.drain(..at);
        }
        if let Some(s) = &self.sink {
            if s.send(InvokeResponseBody::Raw(b.to_vec())).is_err() {
                self.sink = None;
            }
        }
    }
}

const USAGE: &str = "claude-utilisation.json";
/// Un petit fichier par session : plusieurs barres d'état peuvent écrire en même temps.
const CONTEXT: &str = "contexte";
const STATUS: &str = "--claude-status";
pub const DATA: &str = "PORTIQUE_DATA";
const EVENT: &str = "--claude-event";
/// Un petit fichier par session qui vient de finir ou d'attendre.
const EVENTS: &str = "evenements";
const OPEN: &str = "sessions-ouvertes.json";

fn read_event(j: &Value) -> Option<(&str, &'static str)> {
    let id = j["session_id"].as_str().filter(|s| valid_id(s))?;
    let what = match (j["hook_event_name"].as_str()?, j["notification_type"].as_str()) {
        ("Stop", _) => "done",
        ("Notification", Some("permission_prompt" | "elicitation_dialog")) => "ask",
        _ => return None,
    };
    Some((id, what))
}

fn window(j: &Value) -> Option<Window> {
    Some(Window { used: j["used_percentage"].as_f64()?.clamp(0.0, 100.0), resets: j["resets_at"].as_u64()? })
}

fn read_status(j: &Value, at: u64) -> (Option<Usage>, String) {
    let r = &j["rate_limits"];
    let u = Usage { at, five_hour: window(&r["five_hour"]), seven_day: window(&r["seven_day"]) };
    let mut line = j["model"]["display_name"].as_str().unwrap_or("Claude").to_string();
    if let Some(p) = j["context_window"]["used_percentage"].as_f64() {
        line += &format!(", contexte utilisé à {p:.0} %");
    }
    ((u.five_hour.is_some() || u.seven_day.is_some()).then_some(u), line)
}

fn read_context(j: &Value) -> Option<(&str, f64)> {
    let id = j["session_id"].as_str().filter(|s| valid_id(s))?;
    Some((id, j["context_window"]["used_percentage"].as_f64()?.clamp(0.0, 100.0)))
}

/// Mode barre d'état : lit ce que Claude transmet, garde l'utilisation, affiche une ligne, puis se termine.
pub fn status_main(args: &[String]) -> Option<i32> {
    if args.len() != 2 || (args[1] != STATUS && args[1] != EVENT) {
        return None;
    }
    let mut b = Vec::new();
    let _ = std::io::stdin().take(1024 * 1024).read_to_end(&mut b);
    let j: Value = serde_json::from_slice(&b).unwrap_or_default();
    // Transmis par Portique à Claude, puis à ce programme.
    let data = std::env::var_os(DATA).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("APPDATA")?).join("dev.portique.app")));
    if args[1] == EVENT {
        if let (Some(dir), Some((id, what))) = (&data, read_event(&j)) {
            let _ = fs::create_dir_all(dir.join(EVENTS)).and_then(|_| fs::write(dir.join(EVENTS).join(id), what));
        }
        return Some(0);
    }
    let (u, line) = read_status(&j, store::now());
    if let (Some(dir), Some((id, used))) = (&data, read_context(&j)) {
        let _ = fs::create_dir_all(dir.join(CONTEXT)).and_then(|_| fs::write(dir.join(CONTEXT).join(id), used.to_string()));
    }
    if let (Some(u), Some(dir)) = (u, data) {
        // Plusieurs sessions peuvent écrire en même temps : chacune son brouillon.
        let tmp = dir.join(format!("{USAGE}.{}", std::process::id()));
        if fs::write(&tmp, serde_json::to_vec(&u).unwrap_or_default()).is_ok() && fs::rename(&tmp, dir.join(USAGE)).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }
    let _ = writeln!(std::io::stdout(), "{line}");
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c45";

    #[test]
    fn identifiants_stricts() {
        assert!(valid_id(ID));
        for bad in ["", "../x", "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4", "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4 ", "--dangerously-skip-permissions-aaaaaa", "0a1b2c3dx4e5f-4a6b-8c7d-9e0f1a2b3c45"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn lit_une_session_et_resiste_a_un_format_inconnu() {
        let dir = std::env::temp_dir().display().to_string();
        let line = |v: Value| v.to_string() + "\n";
        let talk = line(serde_json::json!({"type":"user","cwd":r"C:\ailleurs","message":{"content":"<systeme>"}}))
            + "pas du json\n"
            + &line(serde_json::json!({"type":"user","cwd":dir,"message":{"content":[{"type":"text","text":"Corrige\n le panier"}]}}));
        let s = parse(ID, &slug(&dir), &talk, 7).unwrap();
        assert_eq!((s.title.as_str(), s.dir.as_str(), s.exists, s.updated), ("Corrige le panier", dir.as_str(), true, 7));
        let titled = talk.clone() + &line(serde_json::json!({"type":"ai-title","aiTitle":"Panier"}));
        assert_eq!(parse(ID, "x", &titled, 0).unwrap().title, "Panier");
        // Dossier disparu, puis session vide, puis session d'un programme.
        assert!(!parse(ID, &slug(r"C:\ailleurs"), &titled, 0).unwrap().exists);
        assert!(parse(ID, "x", &line(serde_json::json!({"type":"ai-title","aiTitle":"x"})), 0).is_none());
        assert!(parse(ID, "x", &(talk + &line(serde_json::json!({"type":"user","entrypoint":"sdk-cli"}))), 0).is_none());
        assert_eq!(slug(r"C:\Users\a b\é_1"), "C--Users-a-b---1");
    }

    #[test]
    fn ne_lit_que_les_deux_bouts() {
        let f = std::env::temp_dir().join(format!("portique-bouts-{}", std::process::id()));
        fs::write(&f, format!("debut\n{}\nfin\n", "x".repeat(3 * PART as usize))).unwrap();
        let t = ends(&f).unwrap();
        assert!(t.starts_with("debut") && t.ends_with("fin\n") && t.len() as u64 <= 2 * PART + 1);
        fs::write(&f, "court\n").unwrap();
        assert_eq!(ends(&f).unwrap(), "court\n");
        fs::remove_file(f).unwrap();
    }

    #[test]
    fn utilisation_absente_ou_partielle() {
        let j = serde_json::json!({"model":{"display_name":"Opus"},"context_window":{"used_percentage":34.4},"rate_limits":{"five_hour":{"used_percentage":12.5,"resets_at":99}}});
        let (u, l) = read_status(&j, 5);
        let u = u.unwrap();
        assert_eq!((u.at, u.five_hour.unwrap().used, u.seven_day.is_none(), l.as_str()), (5, 12.5, true, "Opus, contexte utilisé à 34 %"));
        assert!(read_status(&Value::Null, 5).0.is_none());
        let c = |id: &str| serde_json::json!({"session_id":id,"context_window":{"used_percentage":34.4}});
        assert_eq!(read_context(&c(ID)), Some((ID, 34.4)));
        assert!(read_context(&c("..\\..\\projets.json")).is_none() && read_context(&Value::Null).is_none());
        assert!(status_main(&["p".into()]).is_none());
    }
}
