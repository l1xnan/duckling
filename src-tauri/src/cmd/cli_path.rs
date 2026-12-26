pub use duckling_cli::cli_path::CliPathStatus;

#[tauri::command]
pub fn cli_path_status() -> Result<CliPathStatus, String> {
  duckling_cli::cli_path::status_for(duckling_cli::cli_path::DEFAULT_COMMAND_NAME)
}

#[tauri::command]
pub fn cli_path_install() -> Result<CliPathStatus, String> {
  duckling_cli::cli_path::install_for(duckling_cli::cli_path::DEFAULT_COMMAND_NAME)
}

#[tauri::command]
pub fn cli_path_uninstall() -> Result<CliPathStatus, String> {
  duckling_cli::cli_path::uninstall_for(duckling_cli::cli_path::DEFAULT_COMMAND_NAME)
}
