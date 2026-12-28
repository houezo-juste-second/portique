#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod docker;
mod project;
mod store;
mod win;

use std::path::Path;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;

use crate::core::{Core, LogChunk, Snapshot};

type C<'a> = State<'a, Arc<Core>>;
type Res<T> = Result<T, String>;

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
fn set_service(c: C, service: String, start: bool) -> Res<()> {
    let action = if start { "Démarrer le service" } else { "Arrêter le service" };
    logged(&c, action, &service, win::set_service(&service, start))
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

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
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
            open_folder, journal
        ])
        .run(tauri::generate_context!())
        .expect("Portique n'a pas pu démarrer");
}
