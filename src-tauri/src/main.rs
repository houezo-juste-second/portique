#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod docker;
mod forge;
mod packages;
mod project;
mod service_logs;
mod store;
mod win;

use std::path::Path;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;

use crate::core::{Core, LogChunk, Snapshot};
use crate::forge::{Forge, Kind};

type C<'a> = State<'a, Arc<Core>>;
type F<'a> = State<'a, Forges>;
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

#[tauri::command(async)]
fn snapshot(c: C) -> Snapshot {
    c.snapshot()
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
fn open_port(port: u16) -> Res<()> {
    core::open_url(port)
}

#[tauri::command(async)]
fn open_folder(c: C, id: String, editor: bool) -> Res<()> {
    let p = c.store.get(&id)?;
    if !Path::new(&p.dir).is_dir() {
        return Err("Le dossier du projet est introuvable.".into());
    }
    if !editor {
        return tauri_plugin_opener::open_path(&p.dir, None::<&str>).map_err(|e| e.to_string());
    }
    // code.cmd est dans bin/, l'exécutable juste au-dessus.
    let exe = docker::find_exe("code.cmd")
        .and_then(|p| Some(p.parent()?.parent()?.join("Code.exe")))
        .filter(|p| p.is_file())
        .ok_or("VS Code est introuvable.")?;
    std::process::Command::new(exe).arg(&p.dir).spawn().map(drop).map_err(|e| e.to_string())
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
fn install_package(c: C, id: String, package: String, version: String, dev: bool) -> Res<()> {
    let r = c.trusted_dir(&id).and_then(|(dir, d)| packages::install(&dir, &d, &package, &version, dev));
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

/// Clone, puis ajoute le dépôt aux projets s'il s'y prête. Renvoie l'identifiant du projet, ou rien.
#[tauri::command(async)]
fn forge_clone(app: AppHandle, c: C, f: F, forge: Kind, repo: String) -> Res<Option<String>> {
    let title = "Choisir où cloner le dépôt";
    let Some(p) = app.dialog().file().set_title(title).blocking_pick_folder() else { return Ok(None) };
    let parent = p.into_path().map_err(|e| e.to_string())?;
    let dir = logged(&c, "Cloner un dépôt", &repo, f.of(forge).clone_repo(&repo, &parent))?;
    Ok(c.add(&dir).ok())
}

#[tauri::command(async)]
fn open_page(url: String) -> Res<()> {
    if !forge::valid_page(&url) {
        return Err("Cette adresse n'est pas autorisée.".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Si le moteur d'affichage plante, la page se recharge : les projets, eux, tournent toujours.
fn reload_after_crash(app: &tauri::App) -> tauri::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED as EXITED;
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
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = win::elevated_main(&args) {
        std::process::exit(code);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            app.manage(Core::new(&app.path().app_data_dir()?)?);
            app.manage(Forges { github: Forge::new(Kind::Github), gitlab: Forge::new(Kind::Gitlab) });
            let open = MenuItem::with_id(app, "open", "Ouvrir Portique", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Arrêter les projets et quitter", true, None::<&str>)?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("Portique")
                .menu(&Menu::with_items(app, &[&open, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "open" => show(app),
                    "quit" => app.exit(0),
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
            reload_after_crash(app)?;
            Ok(())
        })
        // Tant qu'un projet tourne, fermer la fenêtre la range près de l'horloge.
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                if w.state::<Arc<Core>>().any_active() {
                    api.prevent_close();
                    let _ = w.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot, add_project, update_project, remove_project, review_project, approve_project, start_project,
            stop_project, project_logs, free_port, set_service, set_container, container_logs, open_docker, open_port,
            open_folder, journal, service_logs, docker_storage, docker_delete, list_packages, check_packages, search_packages, package_info, install_package, remove_package, forge_status, forge_connect, forge_cancel, forge_disconnect, forge_repos, forge_requests, forge_clone, open_page
        ])
        .run(tauri::generate_context!())
        .expect("Portique n'a pas pu démarrer");
}
