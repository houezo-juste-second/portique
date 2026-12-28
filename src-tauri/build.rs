const COMMANDS: &[&str] = &[
    "snapshot", "add_project", "update_project", "remove_project", "review_project", "approve_project", "start_project",
    "stop_project", "project_logs", "free_port", "set_service", "set_container", "container_logs", "open_docker",
    "open_port", "open_folder", "journal",
];

fn main() {
    // Déclarer les commandes les rend interdites par défaut : seules celles de capabilities/ passent.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("tauri-build");
}
