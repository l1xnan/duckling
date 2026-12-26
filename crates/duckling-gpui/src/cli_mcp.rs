use std::sync::Mutex;

use duckling_cli::cli_path::{self, CliPathStatus, GPUI_COMMAND_NAME};

static STATUS: Mutex<Option<CliPathStatus>> = Mutex::new(None);

pub fn refresh_status() -> Result<CliPathStatus, String> {
  let status = cli_path::status_for(GPUI_COMMAND_NAME)?;
  *STATUS.lock().unwrap_or_else(|err| err.into_inner()) = Some(status.clone());
  Ok(status)
}

pub fn cached_status() -> Option<CliPathStatus> {
  STATUS
    .lock()
    .unwrap_or_else(|err| err.into_inner())
    .clone()
    .or_else(|| refresh_status().ok())
}

pub fn install() -> Result<CliPathStatus, String> {
  let status = cli_path::install_for(GPUI_COMMAND_NAME)?;
  *STATUS.lock().unwrap_or_else(|err| err.into_inner()) = Some(status.clone());
  Ok(status)
}

pub fn uninstall() -> Result<CliPathStatus, String> {
  let status = cli_path::uninstall_for(GPUI_COMMAND_NAME)?;
  *STATUS.lock().unwrap_or_else(|err| err.into_inner()) = Some(status.clone());
  Ok(status)
}

pub fn mcp_config(status: Option<&CliPathStatus>) -> String {
  let command = status
    .map(|item| item.mcp_command.as_str())
    .filter(|value| !value.is_empty())
    .unwrap_or(GPUI_COMMAND_NAME);
  cli_path::build_mcp_server_config(command)
}

pub fn should_dispatch_cli<I, S>(args: I) -> bool
where
  I: IntoIterator<Item = S>,
  S: AsRef<str>,
{
  duckling_cli::should_run_cli(args)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn gpui_binary_dispatches_cli_and_keeps_file_opens_in_gui() {
    assert!(should_dispatch_cli(["duckling-gpui", "mcp"]));
    assert!(should_dispatch_cli(["duckling-gpui", "--help"]));
    assert!(should_dispatch_cli(["duckling-gpui", "query", "select 1"]));
    assert!(!should_dispatch_cli(["duckling-gpui"]));
    assert!(!should_dispatch_cli(["duckling-gpui", "/tmp/demo.duckdb"]));
  }

  #[test]
  fn mcp_config_points_at_the_gpui_command() {
    let parsed: serde_json::Value = serde_json::from_str(&mcp_config(None)).expect("mcp json");
    assert_eq!(
      parsed["mcpServers"]["duckling"]["command"],
      GPUI_COMMAND_NAME
    );
    assert_eq!(parsed["mcpServers"]["duckling"]["args"][0], "mcp");
  }
}
