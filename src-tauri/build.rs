const COMMANDS: &[&str] = &[
    "snapshot", "add_project", "update_project", "remove_project", "review_project", "approve_project", "start_project",
    "stop_project", "project_logs", "free_port", "set_service", "set_container", "container_logs", "open_docker",
    "open_folder", "link_choices", "open_link", "journal",
    "service_logs", "docker_storage", "docker_delete", "list_packages", "check_packages", "search_packages", "package_info", "install_package", "remove_package", "forge_status", "forge_connect", "forge_cancel", "forge_disconnect", "forge_repos", "forge_requests", "open_page",
    "clone_start", "clone_decide", "clone_cancel", "run_script", "stop_script", "system", "try_notification", "set_autostart", "get_prefs", "set_prefs", "set_link_target", "git_changes", "git_save", "git_sync", "claude_lost", "claude_forget", "terminal_read", "update_check", "update_install",
    "claude_sessions", "claude_account", "claude_start", "open_session_folder", "terminal_attach", "terminal_write", "terminal_resize", "terminal_close",
];

fn main() {
    // Déclarer les commandes les rend interdites par défaut : seules celles de capabilities/ passent.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("tauri-build");
}
