//! Règles de Portique : à qui appartient un port, dans quel ordre un projet démarre, ce qui est permis.
//! L'interface demande, ce module vérifie tout à nouveau avant d'agir.

use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::project::{self, Detected, Project, Settings};
use crate::store::{now, Store};
use crate::win::{self, Job, Listener, Proc, Service};
use crate::{docker, git, links};

type Res<T> = Result<T, String>;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Phase {
    Stopped,
    Starting { step: String },
    Running,
    Stopping,
    Failed { message: String },
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Owner {
    Project { id: String, name: String },
    Container { name: String },
    Service { name: String, label: String },
    App,
    Docker,
    Wsl,
    System,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortRow {
    pub port: u16,
    pub pid: u32,
    pub process: String,
    pub path: Option<String>,
    /// Texte : un nombre JavaScript perdrait en précision.
    pub started_at: Option<String>,
    pub network: bool,
    pub http: bool,
    pub owner: Owner,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    kind: &'static str,
    name: String,
    state: String,
}

/// Une commande du projet lancée à la demande.
#[derive(Serialize)]
pub struct Task {
    script: String,
    phase: Phase,
    at: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    #[serde(flatten)]
    project: Project,
    detected: Detected,
    phase: Phase,
    trusted: bool,
    expected_port: Option<u16>,
    live_ports: Vec<u16>,
    conflict: bool,
    links: Vec<Link>,
    since: Option<u64>,
    tasks: Vec<Task>,
    git: Option<git::State>,
}

#[derive(Serialize)]
pub struct ServiceView {
    name: String,
    label: String,
    state: &'static str,
}

#[derive(Serialize)]
pub struct Snapshot {
    projects: Vec<ProjectView>,
    ports: Vec<PortRow>,
    services: Vec<ServiceView>,
    docker: docker::State,
}

#[derive(Serialize)]
pub struct LogChunk {
    run: u64,
    next: u64,
    lines: Vec<String>,
}

const LOG_CAP: usize = 3000;

struct Run {
    at: u64,
    phase: Mutex<Phase>,
    logs: Mutex<(u64, VecDeque<String>)>,
    job: Job,
    stop: AtomicBool,
}

impl Run {
    fn set(&self, p: Phase) {
        *self.phase.lock().unwrap() = p;
    }
    fn phase(&self) -> Phase {
        self.phase.lock().unwrap().clone()
    }
    fn step(&self, s: impl Into<String>) -> Res<()> {
        if self.stop.load(Ordering::SeqCst) {
            return Err("interrompu".into());
        }
        let step = s.into();
        self.line(format!("\u{1b}[2m· {step}\u{1b}[0m"));
        self.set(Phase::Starting { step });
        Ok(())
    }
    fn line(&self, s: String) {
        let mut g = self.logs.lock().unwrap();
        g.0 += 1;
        g.1.push_back(s);
        if g.1.len() > LOG_CAP {
            g.1.pop_front();
        }
    }
    fn halt(&self) {
        self.stop.store(true, Ordering::SeqCst);
        {
            let mut g = self.phase.lock().unwrap();
            if matches!(*g, Phase::Starting { .. } | Phase::Running) {
                *g = Phase::Stopping;
            }
        }
        self.job.terminate();
        let t = Instant::now();
        while self.active() && t.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(50));
        }
    }
    fn active(&self) -> bool {
        !matches!(self.phase(), Phase::Stopped | Phase::Failed { .. })
    }
}

fn pump(run: &Arc<Run>, r: impl Read + Send + 'static) -> thread::JoinHandle<()> {
    let run = run.clone();
    thread::spawn(move || {
        let mut r = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            // Une ligne sans fin ne doit pas remplir la mémoire.
            match (&mut r).take(16 * 1024).read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => run.line(String::from_utf8_lossy(&buf).trim_end().to_string()),
            }
        }
    })
}

/// Exécute une commande dans le groupe du projet, sortie captée, jusqu'à sa fin.
fn exec(run: &Arc<Run>, cmd: &mut Command) -> Res<ExitStatus> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("FORCE_COLOR", "1").env("BROWSER", "none");
    let mut child = run.job.spawn(cmd).map_err(|e| format!("Impossible de lancer la commande : {e}"))?;
    if run.stop.load(Ordering::SeqCst) {
        run.job.terminate();
    }
    let a = child.stdout.take().map(|o| pump(run, o));
    let b = child.stderr.take().map(|o| pump(run, o));
    let st = child.wait().map_err(|e| e.to_string())?;
    // Le processus principal est fini : ses enfants oubliés le sont aussi.
    run.job.terminate();
    for h in [a, b].into_iter().flatten() {
        let _ = h.join();
    }
    Ok(st)
}

struct Scan {
    listeners: Vec<Listener>,
    procs: HashMap<u32, Proc>,
    services: Vec<Service>,
    docker: docker::State,
    jobs: HashMap<u32, (String, String)>,
}

impl Scan {
    fn owner(&self, port: u16, pid: u32, path: Option<&str>) -> Owner {
        if let Some((id, name)) = self.jobs.get(&pid) {
            return Owner::Project { id: id.clone(), name: name.clone() };
        }
        let exe = self.procs.get(&pid).map(|p| p.name.to_ascii_lowercase()).unwrap_or_default();
        if exe.starts_with("com.docker") || exe.starts_with("wslrelay") || exe.starts_with("docker") || exe == "vpnkit.exe" {
            if let Some(c) = self.docker.containers.iter().find(|c| c.running && c.ports.contains(&port)) {
                return Owner::Container { name: c.name.clone() };
            }
            return if exe.starts_with("wslrelay") { Owner::Wsl } else { Owner::Docker };
        }
        // PostgreSQL écoute depuis un enfant du processus de service : on remonte les parents.
        let mut cur = pid;
        for _ in 0..4 {
            if let Some(s) = self.services.iter().find(|s| s.pid == cur && cur != 0) {
                return if win::is_dev_service(&s.name) {
                    Owner::Service { name: s.name.clone(), label: s.label.clone() }
                } else {
                    Owner::System
                };
            }
            match self.procs.get(&cur) {
                Some(p) if p.parent != 0 => cur = p.parent,
                _ => break,
            }
        }
        let windows = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase() + "\\";
        match path {
            Some(p) if pid > 4 && pid != std::process::id() && !p.to_lowercase().starts_with(&windows) => Owner::App,
            _ => Owner::System,
        }
    }

    fn rows(&self) -> Vec<PortRow> {
        let mut out: Vec<PortRow> = Vec::new();
        for l in &self.listeners {
            let network = !l.addr.is_loopback();
            if let Some(r) = out.iter_mut().find(|r| r.port == l.port && r.pid == l.pid) {
                r.network |= network;
                continue;
            }
            let info = win::process_info(l.pid);
            let path = info.as_ref().map(|i| i.0.clone());
            out.push(PortRow {
                port: l.port,
                pid: l.pid,
                process: self.procs.get(&l.pid).map(|p| p.name.trim_end_matches(".exe").to_string()).unwrap_or("inconnu".into()),
                owner: self.owner(l.port, l.pid, path.as_deref()),
                path,
                started_at: info.map(|i| i.1.to_string()),
                network,
                http: false,
            });
        }
        out.sort_by_key(|r| (r.port, r.pid));
        out
    }
}

pub fn is_http(port: u16) -> bool {
    let t = Duration::from_millis(400);
    [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))].iter().any(|a| {
        let Ok(mut s) = TcpStream::connect_timeout(a, t) else { return false };
        // Un serveur de développement peut compiler avant de répondre.
        let _ = s.set_read_timeout(Some(Duration::from_secs(4)));
        let _ = s.write_all(format!("HEAD / HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n").as_bytes());
        let mut b = [0u8; 5];
        s.read_exact(&mut b).is_ok() && &b == b"HTTP/"
    })
}

pub struct Core {
    pub store: Store,
    runs: Mutex<HashMap<String, Arc<Run>>>,
    docker: Mutex<docker::State>,
    /// Dernière lecture de l'interface : sans fenêtre visible, rien n'est interrogé.
    seen: Mutex<Instant>,
    http: Mutex<HashMap<(u32, u16), (bool, Instant)>>,
    git: Mutex<HashMap<String, git::State>>,
}

/// Une commande est rangée sous « projet:commande ». Le nom vide désigne l'installation des dépendances.
fn task(id: &str, script: &str) -> String {
    format!("{id}:{script}")
}

fn root(key: &str) -> &str {
    key.split(':').next().unwrap_or(key)
}

impl Core {
    pub fn new(dir: &Path) -> Res<Arc<Core>> {
        let core = Arc::new(Core {
            store: Store::open(dir)?,
            runs: Default::default(),
            docker: Mutex::new(docker::State { engine: "off".into(), containers: vec![] }),
            seen: Mutex::new(Instant::now()),
            http: Default::default(),
            git: Default::default(),
        });
        // À part : un gros dépôt lent ne doit pas retarder le reste.
        let weak = Arc::downgrade(&core);
        thread::spawn(move || {
            while let Some(c) = weak.upgrade() {
                if c.seen.lock().unwrap().elapsed() < Duration::from_secs(8) {
                    let ids: Vec<String> = c.store.projects.lock().unwrap().iter().map(|p| p.id.clone()).collect();
                    c.git.lock().unwrap().retain(|k, _| ids.contains(k));
                    ids.iter().for_each(|id| c.refresh_git(id));
                }
                drop(c);
                thread::sleep(Duration::from_secs(6));
            }
        });
        let weak = Arc::downgrade(&core);
        thread::spawn(move || {
            while let Some(c) = weak.upgrade() {
                if c.seen.lock().unwrap().elapsed() < Duration::from_secs(8) {
                    c.refresh_docker();
                }
                drop(c);
                thread::sleep(Duration::from_secs(4));
            }
        });
        Ok(core)
    }

    fn refresh_docker(&self) -> docker::State {
        let s = docker::read();
        *self.docker.lock().unwrap() = s.clone();
        s
    }

    pub fn refresh_git(&self, id: &str) {
        let Ok(p) = self.store.get(id) else { return };
        let s = git::state(Path::new(&p.dir));
        let mut g = self.git.lock().unwrap();
        match s {
            Some(s) => g.insert(id.into(), s),
            None => g.remove(id),
        };
    }

    fn run_of(&self, id: &str) -> Option<Arc<Run>> {
        self.runs.lock().unwrap().get(id).cloned()
    }

    pub fn any_active(&self) -> bool {
        self.runs.lock().unwrap().values().any(|r| r.active())
    }

    fn scan(&self) -> Scan {
        let names: HashMap<String, String> =
            self.store.projects.lock().unwrap().iter().map(|p| (p.id.clone(), p.settings.name.clone())).collect();
        let mut jobs = HashMap::new();
        for (key, r) in self.runs.lock().unwrap().iter().filter(|(_, r)| r.active()) {
            let id = root(key);
            for pid in r.job.pids() {
                jobs.insert(pid, (id.to_string(), names.get(id).cloned().unwrap_or_default()));
            }
        }
        Scan {
            listeners: win::listeners(),
            procs: win::processes(),
            services: win::services(),
            docker: self.docker.lock().unwrap().clone(),
            jobs,
        }
    }

    /// Réponse connue tout de suite ; la vérification se fait à côté.
    fn http_state(self: &Arc<Self>, pid: u32, port: u16) -> bool {
        let mut g = self.http.lock().unwrap();
        let known = g.get(&(pid, port)).copied();
        if let Some((yes, at)) = known {
            if yes || at.elapsed() < Duration::from_secs(10) {
                return yes;
            }
        }
        g.retain(|_, v| v.1.elapsed() < Duration::from_secs(3600));
        g.insert((pid, port), (false, Instant::now()));
        let me = self.clone();
        thread::spawn(move || {
            let r = is_http(port);
            me.http.lock().unwrap().insert((pid, port), (r, Instant::now()));
        });
        false
    }

    pub fn snapshot(self: &Arc<Self>) -> Snapshot {
        *self.seen.lock().unwrap() = Instant::now();
        let scan = self.scan();
        let mut ports = scan.rows();
        for r in &mut ports {
            let web = match &r.owner {
                Owner::App | Owner::Project { .. } => !docker::speaks_raw(r.port),
                Owner::Container { .. } => !scan.docker.containers.iter().any(|c| c.running && c.raw_ports.contains(&r.port)),
                _ => false,
            };
            if web {
                r.http = self.http_state(r.pid, r.port);
            }
        }
        let list = self.store.projects.lock().unwrap().clone();
        let projects = list.into_iter().map(|p| self.view(p, &scan, &ports)).collect();
        let mut services: Vec<ServiceView> = scan
            .services
            .iter()
            .filter(|s| win::is_dev_service(&s.name))
            .map(|s| ServiceView { name: s.name.clone(), label: s.label.clone(), state: s.state })
            .collect();
        services.sort_by(|a, b| a.label.cmp(&b.label));
        Snapshot { projects, ports, services, docker: scan.docker }
    }

    fn view(&self, p: Project, scan: &Scan, ports: &[PortRow]) -> ProjectView {
        let d = project::detect(Path::new(&p.dir));
        let run = self.run_of(&p.id);
        let own: Vec<_> = scan
            .docker
            .containers
            .iter()
            .filter(|c| c.compose_dir.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(&p.dir)))
            .collect();
        let mut phase = run.as_ref().map(|r| r.phase()).unwrap_or(Phase::Stopped);
        // Projet uniquement Compose : son état est celui de ses conteneurs.
        if p.settings.script.is_none() && phase == Phase::Stopped && own.iter().any(|c| c.running) {
            phase = Phase::Running;
        }
        let expected = p.settings.port.or_else(|| d.guess_port(p.settings.script.as_deref()));
        let mut live: Vec<u16> = ports
            .iter()
            .filter(|r| matches!(&r.owner, Owner::Project { id, .. } if *id == p.id))
            .map(|r| r.port)
            .collect();
        if p.settings.script.is_none() {
            live.extend(own.iter().filter(|c| c.running).flat_map(|c| c.ports.iter().copied()));
        }
        // Le port attendu en premier, puis les ports qui répondent en HTTP.
        live.sort_by_key(|x| (Some(*x) != expected, !ports.iter().any(|r| r.port == *x && r.http), *x));
        live.dedup();
        let idle = matches!(phase, Phase::Stopped | Phase::Failed { .. });
        let conflict = idle && p.settings.script.is_some() && ports.iter().any(|r| Some(r.port) == expected);
        let mut links = Vec::new();
        for s in &p.settings.services {
            let f = scan.services.iter().find(|x| x.name == *s);
            links.push(Link {
                kind: "service",
                name: f.map(|x| x.label.clone()).unwrap_or(s.clone()),
                state: f.map(|x| x.state).unwrap_or("missing").into(),
            });
        }
        if p.settings.compose {
            let up = own.iter().filter(|c| c.running).count();
            links.push(Link {
                kind: "compose",
                name: if own.is_empty() { "Compose".into() } else { format!("Compose {up}/{}", own.len()) },
                state: if up > 0 { "running" } else { "stopped" }.into(),
            });
        }
        for c in &p.settings.containers {
            let f = scan.docker.containers.iter().find(|x| x.name == *c);
            links.push(Link {
                kind: "container",
                name: c.clone(),
                state: match f {
                    Some(x) if x.running => "running",
                    None if scan.docker.engine == "on" => "missing",
                    _ => "stopped",
                }
                .into(),
            });
        }
        let prefix = task(&p.id, "");
        let mut tasks: Vec<Task> = self.runs.lock().unwrap().iter().filter_map(|(k, r)| Some(Task { script: k.strip_prefix(&prefix)?.into(), phase: r.phase(), at: r.at })).collect();
        tasks.sort_by(|a, b| a.script.cmp(&b.script));
        ProjectView {
            tasks,
            git: self.git.lock().unwrap().get(&p.id).cloned(),
            trusted: p.approved.as_deref() == Some(&project::review(&p, &d).fingerprint),
            since: run.filter(|r| r.active()).map(|r| r.at),
            expected_port: expected,
            live_ports: live,
            project: p,
            detected: d,
            phase,
            conflict,
            links,
        }
    }

    // ------------------------------------------------------------ projets

    pub fn add(&self, dir: &Path) -> Res<String> {
        let dir = dunce::canonicalize(dir).map_err(|_| "Ce dossier est introuvable.")?;
        let d = project::detect(&dir);
        if d.scripts.is_empty() && d.compose_file.is_none() {
            return Err("Ce dossier ne contient ni scripts package.json ni fichier Docker Compose.".into());
        }
        let text = dir.display().to_string();
        let id = project::id_for(&text);
        let script = d.default_script();
        let wanted = d.wanted_services();
        let services = win::services()
            .into_iter()
            .map(|s| s.name)
            .filter(|n| win::is_dev_service(n) && wanted.iter().any(|w| n.to_ascii_lowercase().starts_with(w)))
            .collect();
        let settings = Settings {
            name: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(text.clone()),
            compose: d.compose_file.is_some(),
            script,
            services,
            ..Default::default()
        };
        self.store.edit(|v| {
            if v.iter().any(|p| p.id == id) {
                return Err("Ce projet est déjà dans la liste.".into());
            }
            v.push(Project { id: id.clone(), dir: text, settings, approved: None, opens: None });
            Ok(id.clone())
        })
    }

    pub fn update(&self, id: &str, mut s: Settings) -> Res<()> {
        let p = self.store.get(id)?;
        let d = project::detect(Path::new(&p.dir));
        s.name = s.name.trim().chars().take(60).collect();
        if s.name.is_empty() {
            return Err("Donne un nom au projet.".into());
        }
        if s.script.as_ref().is_some_and(|x| !d.scripts.contains_key(x)) {
            return Err("Ce script n'existe pas dans package.json.".into());
        }
        if s.port == Some(0) {
            return Err("Le port doit être compris entre 1 et 65535.".into());
        }
        if !s.services.iter().all(|x| win::is_dev_service(x)) || !s.containers.iter().all(|x| docker::valid_name(x)) {
            return Err("Un des liens n'est pas autorisé.".into());
        }
        if s.compose && d.compose_file.is_none() {
            return Err("Aucun fichier Docker Compose dans ce dossier.".into());
        }
        if s.script.is_none() && !s.compose {
            return Err("Choisis un script ou active Docker Compose.".into());
        }
        self.store.edit(|v| {
            let p = v.iter_mut().find(|p| p.id == id).ok_or("Projet inconnu.")?;
            p.settings = s;
            Ok(())
        })
    }

    /// Retire de la liste. Aucun fichier du projet n'est touché.
    pub fn remove(&self, id: &str) -> Res<()> {
        if self.runs.lock().unwrap().iter().any(|(k, r)| root(k) == id && r.active()) {
            return Err("Arrête d'abord ce projet et ses commandes.".into());
        }
        self.store.edit(|v| {
            v.retain(|p| p.id != id);
            Ok(())
        })?;
        self.runs.lock().unwrap().retain(|k, _| root(k) != id);
        Ok(())
    }

    pub fn set_opens(&self, id: &str, t: links::Target) -> Res<()> {
        self.store.edit(|v| {
            v.iter_mut().find(|p| p.id == id).ok_or("Projet inconnu.")?.opens = Some(t);
            Ok(())
        })
    }

    pub fn review(&self, id: &str) -> Res<project::Review> {
        let p = self.store.get(id)?;
        Ok(project::review(&p, &project::detect(Path::new(&p.dir))))
    }

    /// Accepte exactement ce qui a été affiché : si un fichier a changé depuis, on refuse.
    pub fn approve(&self, id: &str, fingerprint: &str) -> Res<()> {
        if self.review(id)?.fingerprint != fingerprint {
            return Err("Les commandes viennent de changer. Relis-les avant d'accepter.".into());
        }
        self.store.edit(|v| {
            let p = v.iter_mut().find(|p| p.id == id).ok_or("Projet inconnu.")?;
            p.approved = Some(fingerprint.into());
            Ok(())
        })
    }

    pub fn start(self: &Arc<Self>, id: &str) -> Res<()> {
        let p = self.store.get(id)?;
        let d = project::detect(Path::new(&p.dir));
        if !d.exists {
            return Err("Le dossier du projet est introuvable.".into());
        }
        if p.approved.as_deref() != Some(&project::review(&p, &d).fingerprint) {
            return Err("Les commandes de ce projet n'ont pas été approuvées.".into());
        }
        if p.settings.script.as_ref().is_some_and(|s| !d.scripts.contains_key(s)) {
            return Err("Le script choisi n'existe plus dans package.json.".into());
        }
        let run = self.begin(id, Phase::Starting { step: "Préparation".into() }, "Ce projet est déjà lancé.")?;
        let me = self.clone();
        thread::spawn(move || {
            let r = me.launch(&run, &p, &d);
            let asked = run.stop.load(Ordering::SeqCst);
            match r {
                Err(message) if !asked => {
                    run.line(format!("\u{1b}[31m{message}\u{1b}[0m"));
                    me.store.log::<()>("Échec du projet", &p.settings.name, &Err(message.clone()));
                    run.set(Phase::Failed { message });
                }
                _ => run.set(Phase::Stopped),
            }
        });
        Ok(())
    }

    fn begin(&self, key: &str, phase: Phase, twice: &str) -> Res<Arc<Run>> {
        let run = Arc::new(Run {
            at: now(),
            phase: Mutex::new(phase),
            logs: Default::default(),
            job: Job::new().map_err(|e| e.to_string())?,
            stop: AtomicBool::new(false),
        });
        let mut g = self.runs.lock().unwrap();
        if g.get(key).is_some_and(|r| r.active()) {
            return Err(twice.into());
        }
        g.insert(key.into(), run.clone());
        Ok(run)
    }

    /// Lance une commande de package.json. `seen` est le texte que l'utilisateur avait sous les yeux :
    /// s'il a changé depuis, rien n'est exécuté.
    pub fn run_script(self: &Arc<Self>, id: &str, script: &str, seen: &str) -> Res<()> {
        let p = self.store.get(id)?;
        let d = project::detect(Path::new(&p.dir));
        let install = script.is_empty();
        if install && d.scripts.is_empty() {
            return Err("Ce dossier n'a pas de package.json.".into());
        }
        if !install {
            if d.body(script).ok_or("Cette commande n'existe plus dans package.json.")? != seen {
                return Err("Cette commande vient de changer. Relis-la avant de la lancer.".into());
            }
            if d.needs_install {
                return Err("Installe d'abord les dépendances.".into());
            }
            if p.settings.script.as_deref() == Some(script) && self.run_of(id).is_some_and(|r| r.active()) {
                return Err("Cette commande tourne déjà : c'est celle du bouton « Lancer ».".into());
            }
        }
        let args: &[&str] = if install { &["install"] } else { &["run", script] };
        let mut cmd = project::pm_command(&d.pm, Path::new(&p.dir), args)?;
        let run = self.begin(&task(id, script), Phase::Running, "Cette commande tourne déjà.")?;
        run.line(format!("\u{1b}[2m· {} {}\u{1b}[0m", d.pm, args.join(" ")));
        thread::spawn(move || {
            let r = exec(&run, &mut cmd);
            run.set(match r {
                _ if run.stop.load(Ordering::SeqCst) => Phase::Failed { message: "Arrêtée".into() },
                Ok(st) if st.success() => Phase::Stopped,
                Ok(st) => Phase::Failed { message: st.code().map_or("Échec".into(), |c| format!("Échec, code {c}")) },
                Err(message) => Phase::Failed { message },
            });
        });
        Ok(())
    }

    pub fn stop_script(&self, id: &str, script: &str) {
        if let Some(r) = self.run_of(&task(id, script)) {
            r.halt();
        }
    }

    fn launch(self: &Arc<Self>, run: &Arc<Run>, p: &Project, d: &Detected) -> Res<()> {
        let dir = Path::new(&p.dir);
        let s = &p.settings;
        for name in &s.services {
            let up = win::services().iter().any(|x| x.name == *name && x.state == "running");
            if !up {
                run.step(format!("Démarrage de {name}"))?;
                let r = win::set_service(name, win::ServiceAction::Start);
                self.store.log("Démarrer le service", name, &r);
                r?;
            }
        }
        if s.compose || !s.containers.is_empty() {
            self.ensure_docker(run)?;
            if let (true, Some(f)) = (s.compose, &d.compose_file) {
                run.step("Démarrage des conteneurs Compose")?;
                let mut c = docker::compose(dir, f).ok_or("Docker n'est pas installé.")?;
                if !exec(run, c.args(["up", "-d"]))?.success() {
                    return Err("Docker Compose a échoué. Le détail est dans la sortie.".into());
                }
            }
            for c in &s.containers {
                run.step(format!("Démarrage de {c}"))?;
                docker::set(c, true)?;
            }
            self.refresh_docker();
        }
        let Some(script) = &s.script else { return Ok(()) };
        if d.needs_install {
            run.step("Installation des dépendances")?;
            if !exec(run, &mut project::pm_command(&d.pm, dir, &["install"])?)?.success() {
                return Err("L'installation des dépendances a échoué. Le détail est dans la sortie.".into());
            }
        }
        let expected = s.port.or_else(|| d.guess_port(Some(script)));
        if let Some(port) = expected {
            if win::listeners().iter().any(|l| l.port == port) {
                return Err(format!("Le port {port} est déjà pris."));
            }
        }
        run.step(format!("{} run {script}", d.pm))?;
        let mut cmd = project::pm_command(&d.pm, dir, &["run", script])?;
        if let Some(port) = s.port {
            // Convention suivie par la plupart des serveurs Node ; sans effet sur les autres.
            cmd.env("PORT", port.to_string());
        }
        self.watch(run.clone(), expected, s.open_browser.then(|| p.opens.clone().or(self.store.prefs().opens).unwrap_or(links::Target::Default)));
        let st = exec(run, &mut cmd)?;
        if st.success() {
            return Ok(());
        }
        Err(match st.code() {
            Some(c) => format!("Le script s'est arrêté avec le code {c}."),
            None => "Le script s'est arrêté.".into(),
        })
    }

    /// Passe à « en marche » dès que le projet ouvre un port, puis ouvre le navigateur si demandé.
    fn watch(self: &Arc<Self>, run: Arc<Run>, expected: Option<u16>, open: Option<links::Target>) {
        thread::spawn(move || {
            let t = Instant::now();
            let mut opened = open.is_none();
            while run.active() && !run.stop.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(120) {
                thread::sleep(Duration::from_millis(300));
                let pids = run.job.pids();
                let mut mine: Vec<u16> = win::listeners().iter().filter(|l| pids.contains(&l.pid)).map(|l| l.port).collect();
                if mine.is_empty() && t.elapsed() < Duration::from_secs(30) {
                    continue;
                }
                {
                    let mut g = run.phase.lock().unwrap();
                    if matches!(*g, Phase::Starting { .. }) {
                        *g = Phase::Running;
                    }
                }
                mine.sort_by_key(|p| (Some(*p) != expected, *p));
                if !opened {
                    if let Some(p) = mine.iter().find(|p| is_http(**p)) {
                        opened = true;
                        let url = format!("http://localhost:{p}");
                        if let Err(e) = links::open(&url, open.as_ref().unwrap_or(&links::Target::Default)) {
                            run.line(format!("\u{1b}[33mLe site n'a pas pu s'ouvrir : {e}\u{1b}[0m"));
                        }
                    }
                }
                if opened {
                    break;
                }
            }
        });
    }

    fn ensure_docker(&self, run: &Run) -> Res<()> {
        match self.refresh_docker().engine.as_str() {
            "on" => return Ok(()),
            "starting" => run.step("Attente de Docker")?,
            _ => {
                run.step("Ouverture de Docker Desktop")?;
                docker::open_desktop()?;
            }
        }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(180) {
            thread::sleep(Duration::from_secs(2));
            if run.stop.load(Ordering::SeqCst) {
                return Err("interrompu".into());
            }
            if self.refresh_docker().engine == "on" {
                return Ok(());
            }
        }
        Err("Docker ne répond pas après 3 minutes. Ouvre sa fenêtre pour voir ce qui le bloque.".into())
    }

    pub fn stop(&self, id: &str) -> Res<()> {
        let p = self.store.get(id)?;
        if let Some(r) = self.run_of(id).filter(|r| r.active()) {
            r.halt();
        }
        if p.settings.compose {
            let d = project::detect(Path::new(&p.dir));
            if let (Some(f), "on") = (&d.compose_file, self.refresh_docker().engine.as_str()) {
                let mut c = docker::compose(Path::new(&p.dir), f).ok_or("Docker n'est pas installé.")?;
                let o = docker::output(c.arg("stop"), docker::ACT)?;
                self.refresh_docker();
                if !o.status.success() {
                    return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
                }
            }
        }
        Ok(())
    }

    pub fn logs(&self, id: &str, run: u64, since: u64) -> LogChunk {
        let Some(r) = self.run_of(id) else { return LogChunk { run: 0, next: 0, lines: vec![] } };
        let g = r.logs.lock().unwrap();
        let since = if run == r.at { since } else { 0 };
        let first = g.0 - g.1.len() as u64;
        let skip = since.saturating_sub(first) as usize;
        LogChunk { run: r.at, next: g.0, lines: g.1.iter().skip(skip).cloned().collect() }
    }

    // ------------------------------------------------------------ ports, services, conteneurs

    /// Libère un port par le moyen qui convient à son propriétaire, réévalué ici.
    pub fn free_port(&self, port: u16, pid: u32, started_at: &str) -> Res<()> {
        self.refresh_docker();
        let row = self
            .scan()
            .rows()
            .into_iter()
            .find(|r| r.port == port && r.pid == pid)
            .ok_or("Ce port est déjà libre ou a changé de programme.")?;
        match row.owner {
            Owner::App => win::kill(pid, started_at.parse().map_err(|_| "Date de démarrage invalide.")?),
            Owner::Project { id, .. } => self.stop(&id),
            Owner::Container { name } => self.set_container(&name, false),
            Owner::Service { name, .. } => win::set_service(&name, win::ServiceAction::Stop),
            Owner::Docker | Owner::Wsl => Err("Ce port appartient au moteur Docker ou à WSL. L'arrêter couperait tout le reste.".into()),
            Owner::System => Err("Ce port appartient à Windows. Portique n'y touche pas.".into()),
        }
    }

    /// Dossier d'un projet dont les commandes sont approuvées : condition pour modifier ses paquets.
    pub fn trusted_dir(&self, id: &str) -> Res<(std::path::PathBuf, Detected)> {
        let p = self.store.get(id)?;
        let d = project::detect(Path::new(&p.dir));
        if p.approved.as_deref() != Some(&project::review(&p, &d).fingerprint) {
            return Err("Approuve d'abord les commandes de ce projet : clique sur « Lancer » dans Projets.".into());
        }
        if self.run_of(id).is_some_and(|r| r.active()) {
            return Err("Arrête d'abord ce projet : ses paquets sont en cours d'utilisation.".into());
        }
        Ok((p.dir.into(), d))
    }

    pub fn set_container(&self, name: &str, start: bool) -> Res<()> {
        let r = docker::set(name, start);
        self.refresh_docker();
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn setup(tag: &str, pkg: &str) -> (Arc<Core>, String, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("portique-core-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("app & demo");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), pkg).unwrap();
        std::fs::write(
            dir.join("s.js"),
            "require('http').createServer((q,r)=>r.end('ok')).listen(+process.env.PORT,'127.0.0.1',()=>console.log('pret'))",
        )
        .unwrap();
        let core = Core::new(&root.join("data")).unwrap();
        let id = core.add(&dir).unwrap();
        (core, id, root)
    }

    fn until(what: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(20), "délai dépassé : {what}");
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn free() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[test]
    fn parcours_complet_d_un_projet_node() {
        let (core, id, root) = setup("vie", r#"{"scripts":{"dev":"node s.js"}}"#);
        assert!(core.start(&id).unwrap_err().contains("approuvées"));
        let port = free();
        let s = Settings { name: "demo".into(), script: Some("dev".into()), port: Some(port), open_browser: false, ..Default::default() };
        core.update(&id, s).unwrap();
        assert!(core.approve(&id, "faux").is_err());
        core.approve(&id, &core.review(&id).unwrap().fingerprint).unwrap();

        // Port occupé : signalé, puis refusé au lancement.
        let busy = TcpListener::bind(("127.0.0.1", port)).unwrap();
        assert!(core.snapshot().projects[0].conflict);
        core.start(&id).unwrap();
        until("échec sur port pris", || matches!(core.snapshot().projects[0].phase, Phase::Failed { .. }));
        drop(busy);

        core.start(&id).unwrap();
        assert!(core.start(&id).is_err(), "pas de double lancement");
        until("en marche", || core.snapshot().projects[0].phase == Phase::Running);
        until("HTTP détecté", || core.snapshot().ports.iter().any(|r| r.port == port && r.http));
        let snap = core.snapshot();
        assert_eq!(snap.projects[0].live_ports, vec![port]);
        let row = snap.ports.iter().find(|r| r.port == port).unwrap();
        assert!(matches!(&row.owner, Owner::Project { id: i, .. } if *i == id));
        assert!(!row.network);
        let l = core.logs(&id, 0, 0);
        assert!(l.lines.iter().any(|x| x == "pret"), "{:?}", l.lines);
        assert!(core.logs(&id, l.run, l.next).lines.is_empty());
        assert!(core.remove(&id).is_err());

        core.free_port(port, row.pid, row.started_at.as_ref().unwrap()).unwrap();
        assert_eq!(core.snapshot().projects[0].phase, Phase::Stopped);
        until("port libéré", || !win::listeners().iter().any(|l| l.port == port));

        // Un script modifié annule l'approbation.
        std::fs::write(root.join("app & demo/package.json"), r#"{"scripts":{"dev":"node s.js --x"}}"#).unwrap();
        assert!(!core.snapshot().projects[0].trusted);
        assert!(core.start(&id).unwrap_err().contains("approuvées"));
        core.remove(&id).unwrap();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn commandes_a_la_demande() {
        let pkg = r#"{"scripts":{"dev":"node s.js","prebuild":"node -e 1","build":"node -e \"console.log('construit')\"","rate":"node -e \"process.exit(4)\"","long":"node -e \"setInterval(()=>0,999)\""}}"#;
        let (core, id, root) = setup("cmd", pkg);
        let body = |s: &str| project::detect(&root.join("app & demo")).body(s).unwrap();
        assert!(body("build").starts_with("node -e 1\n"));
        assert!(core.run_script(&id, "build", "autre chose").unwrap_err().contains("changer"));
        assert!(core.run_script(&id, "absent", "").is_err());
        let phase = |s: &str| core.snapshot().projects[0].tasks.iter().find(|t| t.script == s).map(|t| t.phase.clone());
        for s in ["build", "rate", "long"] {
            core.run_script(&id, s, &body(s)).unwrap();
        }
        until("construction finie", || phase("build") == Some(Phase::Stopped));
        until("échec signalé", || matches!(phase("rate"), Some(Phase::Failed { message }) if message.contains('4')));
        assert!(core.logs(&task(&id, "build"), 0, 0).lines.iter().any(|l| l == "construit"));
        assert_eq!(core.snapshot().projects[0].phase, Phase::Stopped, "le projet lui-même n'est pas lancé");
        assert!(core.run_script(&id, "long", &body("long")).is_err() && core.remove(&id).is_err());
        core.stop_script(&id, "long");
        assert!(matches!(phase("long"), Some(Phase::Failed { .. })));
        core.remove(&id).unwrap();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn un_script_en_erreur_est_signale() {
        let (core, id, root) = setup("err", r#"{"scripts":{"start":"node -e \"process.exit(3)\""}}"#);
        core.approve(&id, &core.review(&id).unwrap().fingerprint).unwrap();
        core.start(&id).unwrap();
        until("échec", || matches!(&core.snapshot().projects[0].phase, Phase::Failed { message } if message.contains('3')));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn refuse_les_reglages_non_autorises() {
        let (core, id, root) = setup("set", r#"{"scripts":{"dev":"node s.js"}}"#);
        let ok = Settings { name: "x".into(), script: Some("dev".into()), ..Default::default() };
        for bad in [
            Settings { script: Some("dev & calc".into()), ..ok.clone() },
            Settings { services: vec!["WinDefend".into()], ..ok.clone() },
            Settings { containers: vec!["--all".into()], ..ok.clone() },
            Settings { compose: true, ..ok.clone() },
            Settings { name: "  ".into(), ..ok.clone() },
            Settings { script: None, ..ok.clone() },
        ] {
            assert!(core.update(&id, bad.clone()).is_err(), "{bad:?}");
        }
        core.update(&id, ok).unwrap();
        assert!(core.start("inconnu").is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn les_ports_systeme_sont_proteges_et_la_lecture_est_rapide() {
        let (core, _, root) = setup("sys", r#"{"scripts":{"dev":"node s.js"}}"#);
        let t = Instant::now();
        let snap = core.snapshot();
        let ms = t.elapsed().as_millis();
        println!("lecture : {ms} ms, {} ports", snap.ports.len());
        assert!(ms < 1000, "{ms} ms");
        let r = snap.ports.iter().find(|r| r.port == 135).expect("135 est toujours ouvert sous Windows");
        assert_eq!(r.owner, Owner::System);
        assert!(core.free_port(135, r.pid, "0").unwrap_err().contains("Windows"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn attribue_les_ports_docker_et_postgres() {
        let proc = |n: &str, parent| Proc { name: n.into(), parent };
        let c = docker::Container {
            id: "1".into(), name: "db".into(), image: "x".into(), running: true, status: "".into(), ports: vec![6379], raw_ports: vec![6379], compose_dir: None,
        };
        let s = Scan {
            listeners: vec![],
            procs: HashMap::from([(10, proc("com.docker.backend.exe", 1)), (20, proc("postgres.exe", 21)), (21, proc("pg_ctl.exe", 2)), (30, proc("node.exe", 3))]),
            services: vec![Service { name: "postgresql-x64-17".into(), label: "PG".into(), pid: 21, state: "running" }],
            docker: docker::State { engine: "on".into(), containers: vec![c] },
            jobs: HashMap::new(),
        };
        assert_eq!(s.owner(6379, 10, None), Owner::Container { name: "db".into() });
        assert_eq!(s.owner(9999, 10, None), Owner::Docker);
        assert!(matches!(s.owner(5432, 20, Some("C:\\pg\\postgres.exe")), Owner::Service { .. }));
        assert_eq!(s.owner(3000, 30, Some("C:\\nodejs\\node.exe")), Owner::App);
        assert_eq!(s.owner(3000, 30, Some("C:\\WINDOWS\\x.exe")), Owner::System);
        assert_eq!(s.owner(3000, 30, None), Owner::System);
    }
}
