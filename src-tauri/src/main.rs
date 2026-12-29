#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod claude;
mod core;
mod docker;
mod exec;
mod forge;
mod git;
mod honey;
mod packages;
mod prefs;
mod project;
mod links;
mod pty;
mod service_logs;
mod store;
mod update;
mod win;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;

use crate::claude::Claude;
use crate::core::{Core, LogChunk, Snapshot};
use crate::forge::{Forge, Kind};
use crate::honey::Cloner;

type C<'a> = State<'a, Arc<Core>>;
type F<'a> = State<'a, Forges>;
type K<'a> = State<'a, Arc<Claude>>;
type H<'a> = State<'a, Arc<Cloner>>;
type Res<T> = Result<T, String>;

struct Forges {
    github: Arc<Forge>,
    gitlab: Arc<Forge>,
}

impl Forges {
    fn of(&self, k: Kind) -> &Arc<Forge> {
        match k {
            Kind::Github => &self.github,
            Kind::Gitlab => &self.gitlab,
        }
    }
}

fn label(k: Kind) -> &'static str {
    match k {
        Kind::Github => "GitHub",
        Kind::Gitlab => "GitLab",
    }
}

fn key(k: Kind) -> &'static str {
    match k {
        Kind::Github => "github",
        Kind::Gitlab => "gitlab",
    }
}

fn name(c: &Core, id: &str) -> String {
    c.store.get(id).map(|p| p.settings.name).unwrap_or_default()
}

fn logged<T>(c: &Core, action: &str, target: &str, r: Res<T>) -> Res<T> {
    c.store.log(action, target, &r);
    r
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    #[serde(flatten)]
    machine: Snapshot,
    terminals: Vec<claude::Terminal>,
    usage: Option<claude::Usage>,
    editors: Vec<Opener>,
    clone: Option<honey::View>,
    /// Terminal à montrer après un clic sur une notification.
    show: Option<u32>,
}

#[tauri::command(async)]
fn snapshot(c: C, k: K, h: H) -> View {
    let editors = [Opener::Code, Opener::Antigravity].into_iter().filter(|o| o.exe().is_some()).collect();
    View { machine: c.snapshot(), terminals: k.terminals(), usage: k.usage(), editors, clone: h.view(), show: k.take_wanted() }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Opener {
    Folder,
    Code,
    Antigravity,
}

impl Opener {
    fn exe(self) -> Option<&'static PathBuf> {
        static CODE: OnceLock<Option<PathBuf>> = OnceLock::new();
        static ANTI: OnceLock<Option<PathBuf>> = OnceLock::new();
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Programs");
        // Le lanceur .cmd est dans bin/, l'exécutable juste au-dessus.
        let above = |cmd: &str, exe: &str| Some(docker::find_exe(cmd)?.parent()?.parent()?.join(exe));
        let first = |v: [Option<PathBuf>; 2]| v.into_iter().flatten().find(|p| p.is_file());
        match self {
            Opener::Folder => None,
            Opener::Code => CODE.get_or_init(|| first([above("code.cmd", "Code.exe"), Some(local.join(r"Microsoft VS Code\Code.exe"))])).as_ref(),
            Opener::Antigravity => ANTI
                .get_or_init(|| first([above("antigravity-ide.cmd", "Antigravity IDE.exe"), Some(local.join(r"Antigravity IDE\Antigravity IDE.exe"))]))
                .as_ref(),
        }
    }

    fn open(self, dir: &str) -> Res<()> {
        if !Path::new(dir).is_dir() {
            return Err("Ce dossier est introuvable.".into());
        }
        if matches!(self, Opener::Folder) {
            return tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string());
        }
        let exe = self.exe().ok_or("Cet éditeur est introuvable.")?;
        std::process::Command::new(exe).arg(dir).env_remove("ELECTRON_RUN_AS_NODE").spawn().map(drop).map_err(|e| e.to_string())
    }
}

/// Le dossier vient du sélecteur de Windows, jamais d'un texte envoyé par l'interface.
#[tauri::command(async)]
fn add_project(app: AppHandle, c: C) -> Res<Option<String>> {
    let Some(f) = app.dialog().file().set_title("Choisir le dossier du projet").blocking_pick_folder() else { return Ok(None) };
    let dir = f.into_path().map_err(|e| e.to_string())?;
    logged(&c, "Ajouter un projet", &dir.display().to_string(), c.add(&dir)).map(Some)
}

#[tauri::command(async)]
fn update_project(c: C, id: String, settings: project::Settings) -> Res<()> {
    logged(&c, "Régler un projet", &name(&c, &id), c.update(&id, settings))
}

#[tauri::command(async)]
fn remove_project(c: C, id: String) -> Res<()> {
    logged(&c, "Retirer un projet", &name(&c, &id), c.remove(&id))
}

#[tauri::command(async)]
fn review_project(c: C, id: String) -> Res<project::Review> {
    c.review(&id)
}

#[tauri::command(async)]
fn approve_project(c: C, id: String, fingerprint: String) -> Res<()> {
    logged(&c, "Approuver les commandes", &name(&c, &id), c.approve(&id, &fingerprint))
}

#[tauri::command(async)]
fn start_project(c: C, id: String) -> Res<()> {
    logged(&c, "Lancer un projet", &name(&c, &id), c.start(&id))
}

#[tauri::command(async)]
fn stop_project(c: C, id: String) -> Res<()> {
    logged(&c, "Arrêter un projet", &name(&c, &id), c.stop(&id))
}

#[tauri::command(async)]
fn project_logs(c: C, id: String, run: u64, since: u64) -> LogChunk {
    c.logs(&id, run, since)
}

#[tauri::command(async)]
fn free_port(c: C, port: u16, pid: u32, started_at: String) -> Res<()> {
    logged(&c, "Libérer un port", &port.to_string(), c.free_port(port, pid, &started_at))
}

#[tauri::command(async)]
fn set_service(c: C, service: String, action: win::ServiceAction) -> Res<()> {
    let label = match action {
        win::ServiceAction::Start => "Démarrer le service",
        win::ServiceAction::Stop => "Arrêter le service",
        win::ServiceAction::Restart => "Redémarrer le service",
    };
    logged(&c, label, &service, win::set_service(&service, action))
}

#[tauri::command(async)]
fn set_container(c: C, container: String, start: bool) -> Res<()> {
    let action = if start { "Démarrer le conteneur" } else { "Arrêter le conteneur" };
    logged(&c, action, &container, c.set_container(&container, start))
}

#[tauri::command(async)]
fn container_logs(container: String) -> Res<Vec<String>> {
    docker::logs(&container)
}

#[tauri::command(async)]
fn open_docker() -> Res<()> {
    docker::open_desktop()
}

#[tauri::command(async)]
fn link_choices() -> Vec<links::Choice> {
    links::choices()
}

#[tauri::command(async)]
fn open_link(url: String, target: links::Target) -> Res<()> {
    links::open(&url, &target)
}

#[tauri::command(async)]
fn open_folder(c: C, id: String, opener: Opener) -> Res<()> {
    opener.open(&c.store.get(&id)?.dir)
}

#[tauri::command(async)]
fn journal(c: C) -> Vec<store::Entry> {
    c.store.journal()
}

#[tauri::command(async)]
fn service_logs(service: String) -> Res<Vec<String>> {
    service_logs::read(&service)
}

#[tauri::command(async)]
fn docker_storage() -> Res<docker::Storage> {
    docker::storage()
}

#[tauri::command(async)]
fn docker_delete(c: C, kind: String, target: String, label: String) -> Res<()> {
    let action = match kind.as_str() {
        "container" => "Supprimer le conteneur",
        "image" => "Supprimer l'image",
        _ => "Supprimer le volume",
    };
    let label: String = label.chars().filter(|c| !c.is_control()).take(120).collect();
    logged(&c, action, &label, docker::delete(&kind, &target))
}

#[tauri::command(async)]
fn list_packages(c: C, id: String) -> Res<Vec<packages::Package>> {
    Ok(packages::list(Path::new(&c.store.get(&id)?.dir)))
}

#[tauri::command(async)]
fn check_packages(c: C, id: String) -> Res<Vec<packages::Package>> {
    let p = c.store.get(&id)?;
    let dir = Path::new(&p.dir);
    packages::check(dir, &project::detect(dir))
}

#[tauri::command(async)]
fn search_packages(app: AppHandle, query: String) -> Res<Vec<packages::Found>> {
    // Dossier neutre : le .npmrc d'un projet ne doit pas détourner la recherche.
    packages::search(&app.path().app_data_dir().map_err(|e| e.to_string())?, &query)
}

#[tauri::command(async)]
fn package_info(app: AppHandle, package: String, version: String) -> Res<packages::Info> {
    packages::info(&app.path().app_data_dir().map_err(|e| e.to_string())?, &package, &version)
}

#[tauri::command(async)]
fn install_package(c: C, id: String, package: String, version: String, dev: bool, check: bool) -> Res<()> {
    let safe = if c.store.prefs().packages.wants(check) && packages::valid_name(&package) && packages::valid_version(&version) && honey::known_malware(&package, &version) {
        Err(format!("HoneyClone a arrêté l'installation : {package}@{version} est un malware connu."))
    } else {
        c.trusted_dir(&id)
    };
    let r = safe.and_then(|(dir, d)| packages::install(&dir, &d, &package, &version, dev));
    logged(&c, "Installer un paquet", &format!("{package}@{version} dans {}", name(&c, &id)), r)
}

#[tauri::command(async)]
fn remove_package(c: C, id: String, package: String) -> Res<()> {
    let r = c.trusted_dir(&id).and_then(|(dir, d)| packages::remove(&dir, &d, &package));
    logged(&c, "Retirer un paquet", &format!("{package} de {}", name(&c, &id)), r)
}

#[derive(serde::Serialize)]
struct ForgeView {
    client: String,
    status: forge::Status,
}

#[tauri::command(async)]
fn forge_status(c: C, f: F, forge: Kind) -> ForgeView {
    ForgeView { client: c.store.clients().remove(key(forge)).unwrap_or_default(), status: f.of(forge).status() }
}

#[tauri::command(async)]
fn forge_connect(c: C, f: F, forge: Kind, client: String) -> Res<forge::Status> {
    let client = client.trim();
    let r = f.of(forge).connect(client);
    if r.is_ok() {
        c.store.set_client(key(forge), client)?;
    }
    logged(&c, "Connecter un compte", label(forge), r)
}

#[tauri::command(async)]
fn forge_cancel(f: F, forge: Kind) {
    f.of(forge).cancel()
}

#[tauri::command(async)]
fn forge_disconnect(c: C, f: F, forge: Kind) -> Res<()> {
    logged(&c, "Déconnecter un compte", label(forge), f.of(forge).disconnect())
}

#[tauri::command(async)]
fn forge_repos(f: F, forge: Kind) -> Res<Vec<forge::Repo>> {
    f.of(forge).repos()
}

#[tauri::command(async)]
fn forge_requests(f: F, forge: Kind, repo: String) -> Res<Vec<forge::Request>> {
    f.of(forge).requests(&repo)
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Source {
    Link { url: String },
    Forge { forge: Kind, repo: String },
}

/// Un dépôt gardé rejoint les projets s'il s'y prête. Le journal retient ce que HoneyClone en disait.
fn adder(c: &Arc<Core>) -> Arc<dyn Fn(&str, &Path) -> Option<String> + Send + Sync> {
    let c = c.clone();
    Arc::new(move |level, dir| {
        let how = match level { "clean" => "Cloner un dépôt", "suspect" => "Cloner malgré des signes suspects", "skipped" => "Cloner sans vérification, par choix", _ => "Cloner sans vérification" };
        c.store.log(how, &dir.display().to_string(), &Ok(()));
        c.add(dir).ok()
    })
}

/// Clone à l'écart, puis fait vérifier par HoneyClone. Renvoie faux si le choix du dossier est annulé.
#[tauri::command(async)]
fn clone_start(app: AppHandle, c: C, f: F, h: H, source: Source, check: bool, thorough: bool) -> Res<bool> {
    let p = c.store.prefs();
    let check = p.clone.wants(check);
    let care = honey::Care { check, thorough: check && thorough, gentle: p.gentle };
    let name = match &source {
        Source::Link { url } => honey::link(url)?.1,
        Source::Forge { repo, .. } if !forge::valid_repo(repo) => return Err("Nom de dépôt invalide.".into()),
        Source::Forge { repo, .. } => repo.rsplit('/').next().unwrap_or(repo).to_string(),
    };
    let Some(p) = app.dialog().file().set_title(format!("Choisir où ranger {name}")).blocking_pick_folder() else { return Ok(false) };
    let parent = dunce::simplified(&p.into_path().map_err(|e| e.to_string())?).to_path_buf();
    let make: Box<dyn FnOnce(&Path) -> Res<std::process::Command> + Send> = match source {
        Source::Link { url } => {
            let url = honey::link(&url)?.0;
            Box::new(move |d| honey::clone_link(&url, d))
        }
        Source::Forge { forge, repo } => {
            let f = f.of(forge).clone();
            Box::new(move |d| f.clone_repo(&repo, d))
        }
    };
    h.start(&name, &parent, care, make, adder(&c)).map(|_| true)
}

#[tauri::command(async)]
fn clone_decide(c: C, h: H, answer: String) -> Res<()> {
    h.decide(&answer, adder(&c))
}

#[tauri::command(async)]
fn clone_cancel(h: H) {
    h.cancel()
}

#[tauri::command(async)]
fn run_script(c: C, id: String, script: String, seen: String) -> Res<()> {
    let what = if script.is_empty() { "installer les dépendances" } else { &script };
    logged(&c, "Lancer une commande", &format!("{what} dans {}", name(&c, &id)), c.run_script(&id, &script, &seen))
}

#[derive(serde::Serialize)]
struct System {
    autostart: bool,
    honey: bool,
}

#[tauri::command(async)]
fn system(app: AppHandle) -> System {
    System { autostart: prefs::starts_with_windows(&app.config().identifier), honey: honey::home().is_some() }
}

#[tauri::command(async)]
fn set_autostart(app: AppHandle, on: bool) -> Res<()> {
    prefs::start_with_windows(&app.config().identifier, on)
}

#[tauri::command(async)]
fn get_prefs(c: C) -> prefs::Prefs {
    c.store.prefs()
}

#[tauri::command(async)]
fn set_prefs(c: C, prefs: prefs::Prefs) -> Res<()> {
    c.store.set_prefs(prefs)
}

#[tauri::command(async)]
fn stop_script(c: C, id: String, script: String) {
    c.stop_script(&id, &script)
}

#[tauri::command(async)]
fn set_link_target(c: C, id: String, target: links::Target) -> Res<()> {
    c.set_opens(&id, target)
}

fn dir_of(c: &Core, id: &str) -> Res<PathBuf> {
    Ok(PathBuf::from(c.store.get(id)?.dir))
}

#[tauri::command(async)]
fn git_changes(c: C, id: String) -> Res<Vec<git::Change>> {
    git::changes(&dir_of(&c, &id)?)
}

#[tauri::command(async)]
fn git_save(c: C, id: String, message: String, paths: Vec<String>) -> Res<()> {
    let r = dir_of(&c, &id).and_then(|d| git::save(&d, &message, &paths));
    c.refresh_git(&id);
    logged(&c, "Enregistrer dans git", &name(&c, &id), r)
}

#[tauri::command(async)]
fn git_sync(c: C, id: String, action: String) -> Res<()> {
    let (label, f): (&str, fn(&Path) -> Res<()>) = match action.as_str() {
        "push" => ("Envoyer en ligne", git::push),
        "pull" => ("Récupérer depuis le serveur", git::pull),
        _ => ("", git::fetch),
    };
    let r = dir_of(&c, &id).and_then(|d| f(&d));
    c.refresh_git(&id);
    if label.is_empty() { r } else { logged(&c, label, &name(&c, &id), r) }
}

#[tauri::command(async)]
fn claude_lost(k: K) -> Vec<claude::Session> {
    k.lost()
}

#[tauri::command(async)]
fn claude_forget(k: K) {
    k.forget_lost()
}

#[tauri::command(async)]
fn terminal_read(k: K, id: u32) {
    k.read(id)
}

#[tauri::command(async)]
fn open_page(url: String) -> Res<()> {
    if !forge::valid_page(&url) {
        return Err("Cette adresse n'est pas autorisée.".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn claude_sessions(k: K) -> Vec<claude::Session> {
    k.sessions()
}

#[tauri::command(async)]
fn claude_account(k: K, fresh: bool) -> claude::Account {
    k.account(fresh)
}

/// Où ouvrir la session. Un chemin n'arrive jamais de l'interface.
#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Place {
    /// Le dossier de la session reprise.
    Own,
    Project { id: String },
    /// Le même dossier qu'une autre session.
    Session { session: String },
    Pick,
}

/// Renvoie le terminal, ou rien si le choix du dossier est annulé.
#[tauri::command(async)]
fn claude_start(app: AppHandle, c: C, k: K, start: claude::Start, place: Place, cols: u16, rows: u16) -> Res<Option<u32>> {
    let dir = match place {
        Place::Own => None,
        Place::Project { id } => Some(PathBuf::from(c.store.get(&id)?.dir)),
        Place::Session { session } => Some(PathBuf::from(k.session(&session)?.dir)),
        Place::Pick => match app.dialog().file().set_title("Choisir le dossier de la session").blocking_pick_folder() {
            Some(f) => Some(dunce::simplified(&f.into_path().map_err(|e| e.to_string())?).to_path_buf()),
            None => return Ok(None),
        },
    };
    let action = match &start {
        claude::Start::New => "Nouvelle session Claude",
        claude::Start::Resume { .. } => "Continuer une session Claude",
        claude::Start::Fork { .. } => "Copier une session Claude",
        claude::Start::Move { .. } => "Transférer une session Claude",
    };
    let target = dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
    logged(&c, action, &target, k.start(start, dir, cols, rows)).map(Some)
}

#[tauri::command(async)]
fn open_session_folder(k: K, session: String, opener: Opener) -> Res<()> {
    opener.open(&k.session(&session)?.dir)
}

#[tauri::command(async)]
fn terminal_attach(k: K, id: u32, output: Channel<InvokeResponseBody>) -> Res<()> {
    k.attach(id, output)
}

/// Commande synchrone : les touches doivent arriver dans l'ordre de frappe.
#[tauri::command]
fn terminal_write(k: K, id: u32, data: String) -> Res<()> {
    k.write(id, &data)
}

#[tauri::command(async)]
fn terminal_resize(k: K, id: u32, cols: u16, rows: u16) -> Res<()> {
    k.resize(id, cols, rows)
}

#[tauri::command(async)]
fn terminal_close(k: K, id: u32) -> Res<()> {
    k.close(id)
}

/// Prévient quand Claude a fini ou attend, selon le réglage.
fn announce(app: &AppHandle, id: u32, news: claude::News, title: &str) {
    let Some(w) = app.get_webview_window("main") else { return };
    let here = w.is_focused().unwrap_or(false);
    match app.state::<Arc<Core>>().store.prefs().notify {
        prefs::Notify::Off => return,
        prefs::Notify::Away if here => return,
        _ => {}
    }
    if !here {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    let head = if news == claude::News::Ask { "Claude attend ton accord" } else { "Claude a fini" };
    let _ = toast(app, head, title, Some(id));
}

fn toast(app: &AppHandle, head: &str, text: &str, id: Option<u32>) -> Res<()> {
    let a = app.clone();
    tauri_winrt_notification::Toast::new(&app.config().identifier)
        .title(head)
        .text1(text)
        .on_activated(move |_| {
            if let Some(id) = id {
                a.state::<Arc<Claude>>().want(id);
            }
            show(&a);
            Ok(())
        })
        .show()
        .map_err(|e| format!("Windows a refusé la notification : {e}"))
}

#[tauri::command(async)]
fn try_notification(app: AppHandle) -> Res<()> {
    toast(&app, "Claude a fini", "Voici à quoi ressemblera une notification.", None)
}

fn watch_claude(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        for (id, news, title) in app.state::<Arc<Claude>>().tick() {
            announce(&app, id, news, &title);
        }
    });
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Si le moteur d'affichage plante, la page se recharge : les projets, eux, tournent toujours.
/// La page, qui vient seulement de Portique, peut aussi lire le presse-papiers pour coller d'un clic droit.
fn prepare_view(app: &tauri::App) -> tauri::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ as READ, COREWEBVIEW2_PERMISSION_STATE_ALLOW as ALLOW, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED as EXITED,
    };
    let Some(w) = app.get_webview_window("main") else { return Ok(()) };
    w.with_webview(|v| unsafe {
        let Ok(web) = v.controller().CoreWebView2() else { return };
        let on_fail = webview2_com::ProcessFailedEventHandler::create(Box::new(|web, args| {
            let mut kind = Default::default();
            if let (Some(web), Some(args)) = (web, args) {
                args.ProcessFailedKind(&mut kind)?;
                if kind == EXITED {
                    web.Reload()?;
                }
            }
            Ok(())
        }));
        let _ = web.add_ProcessFailed(&on_fail, &mut 0);
        let on_ask = webview2_com::PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let mut kind = Default::default();
            if let Some(args) = args {
                args.PermissionKind(&mut kind)?;
                if kind == READ {
                    args.SetState(ALLOW)?;
                }
            }
            Ok(())
        }));
        let _ = web.add_PermissionRequested(&on_ask, &mut 0);
    })
}

fn leave(app: &AppHandle) {
    app.state::<Arc<Claude>>().close_all();
    app.state::<Arc<Cloner>>().close();
    app.exit(0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = win::elevated_main(&args).or_else(|| claude::status_main(&args)) {
        std::process::exit(code);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            std::env::set_var(claude::DATA, app.path().app_data_dir()?);
            app.manage(Core::new(&app.path().app_data_dir()?)?);
            app.manage(Arc::new(Claude::new(&app.path().app_data_dir()?)));
            app.manage(Cloner::new(&app.path().app_data_dir()?));
            app.manage(Forges { github: Forge::new(Kind::Github), gitlab: Forge::new(Kind::Gitlab) });
            let open = MenuItem::with_id(app, "open", "Ouvrir Portique", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Tout arrêter et quitter", true, None::<&str>)?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("Portique")
                .menu(&Menu::with_items(app, &[&open, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "open" => show(app),
                    "quit" => leave(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show(tray.app_handle());
                    }
                });
            if let Some(i) = app.default_window_icon() {
                tray = tray.icon(i.clone());
            }
            tray.build(app)?;
            prepare_view(app)?;
            watch_claude(app.handle().clone());
            if !std::env::args().any(|a| a == prefs::QUIET) {
                show(app.handle());
            }
            if let Some(h) = app.get_webview_window("main").and_then(|w| w.hwnd().ok()) {
                win::tint_title_bar(h.0);
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                let core = w.state::<Arc<Core>>();
                let stay = match core.store.prefs().close {
                    prefs::Close::Auto => core.any_active() || w.state::<Arc<Claude>>().any_open(),
                    prefs::Close::Tray => true,
                    prefs::Close::Quit => false,
                };
                api.prevent_close();
                let _ = w.hide();
                if !stay {
                    leave(w.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot, add_project, update_project, remove_project, review_project, approve_project, start_project,
            stop_project, project_logs, free_port, set_service, set_container, container_logs, open_docker,
            open_folder, link_choices, open_link, journal, service_logs, docker_storage, docker_delete, list_packages, check_packages, search_packages, package_info, install_package, remove_package, forge_status, forge_connect, forge_cancel, forge_disconnect, forge_repos, forge_requests, open_page, clone_start, clone_decide, clone_cancel, run_script, stop_script, system, try_notification, set_autostart, get_prefs, set_prefs, set_link_target, git_changes, git_save, git_sync, claude_lost, claude_forget, terminal_read, update::update_check, update::update_install,
            claude_sessions, claude_account, claude_start, open_session_folder, terminal_attach, terminal_write, terminal_resize, terminal_close
        ])
        .run(tauri::generate_context!())
        .expect("Portique n'a pas pu démarrer");
}
