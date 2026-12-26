use std::env;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Command;

use serde::Serialize;

pub const DEFAULT_COMMAND_NAME: &str = "duckling";
pub const GPUI_COMMAND_NAME: &str = "duckling-gpui";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliPathStatus {
  pub exe_path: String,
  pub command: String,
  pub available: bool,
  pub managed: bool,
  pub system_managed: bool,
  pub resolved_path: Option<String>,
  pub shim_path: Option<String>,
  pub path_entry: Option<String>,
  pub path_hint: Option<String>,
  pub conflict_path: Option<String>,
  pub mcp_command: String,
}

pub fn command_name_for_bin(arg0: &str) -> &'static str {
  match crate::run::invoked_bin_name(arg0).as_str() {
    "duckling-gpui" => GPUI_COMMAND_NAME,
    _ => DEFAULT_COMMAND_NAME,
  }
}

pub fn current_command_name() -> &'static str {
  command_name_for_bin(&env::args().next().unwrap_or_default())
}

pub fn status() -> Result<CliPathStatus, String> {
  status_for(current_command_name())
}

pub fn install() -> Result<CliPathStatus, String> {
  install_for(current_command_name())
}

pub fn uninstall() -> Result<CliPathStatus, String> {
  uninstall_for(current_command_name())
}

pub fn status_for(command: &str) -> Result<CliPathStatus, String> {
  current_status(command)
}

pub fn install_for(command: &str) -> Result<CliPathStatus, String> {
  install_command(command)?;
  current_status(command)
}

pub fn uninstall_for(command: &str) -> Result<CliPathStatus, String> {
  uninstall_command(command)?;
  current_status(command)
}

pub fn build_mcp_server_config(command: &str) -> String {
  serde_json::to_string_pretty(&serde_json::json!({
    "mcpServers": {
      "duckling": {
        "command": command,
        "args": ["mcp"]
      }
    }
  }))
  .unwrap_or_else(|_| {
    format!(
      "{{\n  \"mcpServers\": {{\n    \"duckling\": {{\n      \"command\": {command:?},\n      \"args\": [\"mcp\"]\n    }}\n  }}\n}}"
    )
  })
}

fn current_status(command: &str) -> Result<CliPathStatus, String> {
  let target = cli_target_path()?;
  let resolved = resolve_command(command);
  let available = resolved
    .as_ref()
    .is_some_and(|path| paths_point_to_same_file(path, &target));
  let conflict_path = resolved.as_ref().and_then(|path| {
    if paths_point_to_same_file(path, &target) {
      None
    } else {
      Some(display_path(path))
    }
  });
  let managed = is_managed(command, &target);
  let system_managed = is_system_managed(&target, available);
  let shim_path = managed_shim_path(command, &target);
  let path_entry = managed_path_entry(&target);
  let path_hint = if managed && !available {
    #[cfg(windows)]
    {
      None
    }
    #[cfg(not(windows))]
    {
      local_bin_hint()
    }
  } else {
    None
  };
  let mcp_command = if available {
    command.to_string()
  } else {
    display_path(&target)
  };

  Ok(CliPathStatus {
    exe_path: display_path(&target),
    command: command.to_string(),
    available,
    managed,
    system_managed,
    resolved_path: resolved.as_ref().map(|path| display_path(path)),
    shim_path: shim_path.as_ref().map(|path| display_path(path)),
    path_entry,
    path_hint,
    conflict_path,
    mcp_command,
  })
}

fn install_command(command: &str) -> Result<(), String> {
  let target = cli_target_path()?;
  if is_system_managed(&target, command_points_to_target(command, &target)) {
    return Ok(());
  }

  #[cfg(windows)]
  {
    install_windows_path(&target)?;
  }

  #[cfg(not(windows))]
  {
    install_unix_shim(command, &target)?;
  }

  Ok(())
}

fn uninstall_command(command: &str) -> Result<(), String> {
  let target = cli_target_path()?;
  if is_system_managed(&target, command_points_to_target(command, &target)) {
    return Err(format!(
      "the {command} command is provided by the system package"
    ));
  }

  #[cfg(windows)]
  {
    uninstall_windows_path(&target)?;
  }

  #[cfg(not(windows))]
  {
    uninstall_unix_shim(command, &target)?;
  }

  Ok(())
}

fn command_points_to_target(command: &str, target: &Path) -> bool {
  resolve_command(command).is_some_and(|path| paths_point_to_same_file(&path, target))
}

fn cli_target_path() -> Result<PathBuf, String> {
  if let Some(appimage) = env::var_os("APPIMAGE") {
    let path = PathBuf::from(appimage);
    if path.is_file() {
      return Ok(path);
    }
  }
  env::current_exe().map_err(|err| err.to_string())
}

fn display_path(path: &Path) -> String {
  path.to_string_lossy().replace('\\', "/")
}

#[cfg(not(windows))]
fn home_dir() -> Result<PathBuf, String> {
  env::var_os("HOME")
    .or_else(|| env::var_os("USERPROFILE"))
    .map(PathBuf::from)
    .filter(|path| !path.as_os_str().is_empty())
    .ok_or_else(|| "home directory not found".to_string())
}

#[cfg(not(windows))]
fn local_bin_dir() -> Result<PathBuf, String> {
  Ok(home_dir()?.join(".local").join("bin"))
}

#[cfg(not(windows))]
fn local_bin_hint() -> Option<String> {
  local_bin_dir()
    .ok()
    .map(|dir| format!("export PATH=\"{}:$PATH\"", display_path(&dir)))
}

fn paths_point_to_same_file(left: &Path, right: &Path) -> bool {
  let left = canonicalize_lossy(left);
  let right = canonicalize_lossy(right);
  paths_equal(&left, &right)
}

fn canonicalize_lossy(path: &Path) -> PathBuf {
  fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn paths_equal(left: &Path, right: &Path) -> bool {
  #[cfg(windows)]
  {
    left
      .to_string_lossy()
      .eq_ignore_ascii_case(&right.to_string_lossy())
  }
  #[cfg(not(windows))]
  {
    left == right
  }
}

#[cfg(any(windows, test))]
pub(crate) fn split_path_list(value: &str, sep: char) -> Vec<String> {
  value
    .split(sep)
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .map(ToOwned::to_owned)
    .collect()
}

#[cfg(any(windows, test))]
pub(crate) fn normalize_path_entry(entry: &str) -> String {
  let trimmed = entry.trim().trim_end_matches(['/', '\\']);
  #[cfg(windows)]
  {
    trimmed.replace('/', "\\").to_ascii_lowercase()
  }
  #[cfg(not(windows))]
  {
    trimmed.to_string()
  }
}

#[cfg(any(windows, test))]
pub(crate) fn path_list_contains(value: &str, entry: &str, sep: char) -> bool {
  let needle = normalize_path_entry(entry);
  split_path_list(value, sep)
    .iter()
    .any(|part| normalize_path_entry(part) == needle)
}

#[cfg(any(windows, test))]
pub(crate) fn append_path_entry(value: &str, entry: &str, sep: char) -> String {
  if path_list_contains(value, entry, sep) {
    return value.trim().trim_end_matches(sep).to_string();
  }
  let mut parts = split_path_list(value, sep);
  parts.push(entry.trim().trim_end_matches(['/', '\\']).to_string());
  parts.join(&sep.to_string())
}

#[cfg(any(windows, test))]
pub(crate) fn remove_path_entry(value: &str, entry: &str, sep: char) -> String {
  let needle = normalize_path_entry(entry);
  split_path_list(value, sep)
    .into_iter()
    .filter(|part| normalize_path_entry(part) != needle)
    .collect::<Vec<_>>()
    .join(&sep.to_string())
}

fn resolve_command(command: &str) -> Option<PathBuf> {
  #[cfg(windows)]
  {
    windows_which(command)
  }
  #[cfg(not(windows))]
  {
    unix_which(command)
  }
}

fn is_managed(command: &str, target: &Path) -> bool {
  #[cfg(windows)]
  {
    let _ = command;
    windows_user_path()
      .ok()
      .is_some_and(|path| path_list_contains(&path, &install_dir(target), ';'))
  }
  #[cfg(not(windows))]
  {
    unix_shim_candidates(command)
      .into_iter()
      .any(|shim| shim_points_to(&shim, target))
  }
}

fn is_system_managed(target: &Path, available: bool) -> bool {
  if !available {
    return false;
  }
  #[cfg(windows)]
  {
    let _ = target;
    false
  }
  #[cfg(not(windows))]
  {
    let system_bins = [Path::new("/usr/bin"), Path::new("/bin")];
    target
      .parent()
      .is_some_and(|dir| system_bins.iter().any(|bin| paths_equal(dir, bin)))
  }
}

fn managed_shim_path(command: &str, target: &Path) -> Option<PathBuf> {
  #[cfg(windows)]
  {
    let _ = (command, target);
    None
  }
  #[cfg(not(windows))]
  {
    unix_shim_candidates(command)
      .into_iter()
      .find(|shim| shim_points_to(shim, target))
  }
}

fn managed_path_entry(target: &Path) -> Option<String> {
  #[cfg(windows)]
  {
    let dir = install_dir(target);
    if windows_user_path()
      .ok()
      .is_some_and(|path| path_list_contains(&path, &dir, ';'))
    {
      Some(dir)
    } else {
      None
    }
  }
  #[cfg(not(windows))]
  {
    let _ = target;
    None
  }
}

#[cfg(windows)]
fn install_dir(target: &Path) -> String {
  target
    .parent()
    .map(|dir| {
      dir
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_string()
    })
    .unwrap_or_else(|| target.to_string_lossy().into_owned())
}

#[cfg(not(windows))]
fn unix_which(command: &str) -> Option<PathBuf> {
  if let Some(path) = login_shell_which(command) {
    return Some(path);
  }
  env::var_os("PATH").and_then(|paths| {
    env::split_paths(&paths).find_map(|dir| {
      let candidate = dir.join(command);
      candidate.is_file().then_some(candidate)
    })
  })
}

#[cfg(not(windows))]
fn login_shell_which(command: &str) -> Option<PathBuf> {
  let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
  let output = Command::new(shell)
    .args(["-lc", &format!("command -v {command}")])
    .output()
    .ok()?;
  if !output.status.success() {
    return None;
  }
  let stdout = String::from_utf8_lossy(&output.stdout);
  let line = stdout.lines().next()?.trim();
  if line.is_empty() {
    return None;
  }
  let path = PathBuf::from(line);
  path.exists().then_some(path)
}

#[cfg(not(windows))]
fn unix_shim_candidates(command: &str) -> Vec<PathBuf> {
  let mut paths = Vec::new();
  if let Ok(local) = local_bin_dir() {
    paths.push(local.join(command));
  }
  paths.push(PathBuf::from("/usr/local/bin").join(command));
  paths
}

#[cfg(not(windows))]
fn shim_points_to(shim: &Path, target: &Path) -> bool {
  if !shim.exists() && fs::symlink_metadata(shim).is_err() {
    return false;
  }
  if let Ok(link) = fs::read_link(shim) {
    let resolved = if link.is_absolute() {
      link
    } else {
      shim.parent().unwrap_or_else(|| Path::new(".")).join(link)
    };
    return paths_point_to_same_file(&resolved, target);
  }
  paths_point_to_same_file(shim, target)
}

#[cfg(not(windows))]
fn dir_writable(path: &Path) -> bool {
  if !path.is_dir() {
    return false;
  }
  let probe = path.join(".duckling-write-test");
  match fs::OpenOptions::new()
    .write(true)
    .create_new(true)
    .open(&probe)
  {
    Ok(_) => {
      let _ = fs::remove_file(&probe);
      true
    }
    Err(_) => false,
  }
}

#[cfg(not(windows))]
fn preferred_unix_shim_dir() -> Result<PathBuf, String> {
  let usr_local = PathBuf::from("/usr/local/bin");
  if dir_writable(&usr_local) {
    return Ok(usr_local);
  }
  let local = local_bin_dir()?;
  fs::create_dir_all(&local).map_err(|err| err.to_string())?;
  Ok(local)
}

#[cfg(not(windows))]
fn install_unix_shim(command: &str, target: &Path) -> Result<(), String> {
  let dir = preferred_unix_shim_dir()?;
  let shim = dir.join(command);
  if shim_points_to(&shim, target) {
    return Ok(());
  }
  if shim.exists() || fs::symlink_metadata(&shim).is_ok() {
    return Err(format!(
      "{} already exists and does not point to this Duckling install",
      display_path(&shim)
    ));
  }
  std::os::unix::fs::symlink(target, &shim).map_err(|err| err.to_string())
}

#[cfg(not(windows))]
fn uninstall_unix_shim(command: &str, target: &Path) -> Result<(), String> {
  let mut removed = false;
  for shim in unix_shim_candidates(command) {
    if shim_points_to(&shim, target) {
      fs::remove_file(&shim).map_err(|err| err.to_string())?;
      removed = true;
    }
  }
  if removed {
    Ok(())
  } else {
    Err("no Duckling command link was found to remove".into())
  }
}

#[cfg(windows)]
fn windows_which(command: &str) -> Option<PathBuf> {
  let mut dirs = Vec::new();
  if let Ok(user) = windows_user_path() {
    dirs.extend(split_path_list(&user, ';'));
  }
  if let Ok(machine) = windows_machine_path() {
    dirs.extend(split_path_list(&machine, ';'));
  }
  if let Some(path) = env::var_os("PATH") {
    dirs.extend(env::split_paths(&path).map(|dir| dir.to_string_lossy().into_owned()));
  }

  for dir in dirs {
    let expanded = expand_windows_env(&dir);
    for name in [format!("{command}.exe"), command.to_string()] {
      let candidate = PathBuf::from(&expanded).join(name);
      if candidate.is_file() {
        return Some(candidate);
      }
    }
  }
  None
}

#[cfg(windows)]
fn expand_windows_env(value: &str) -> String {
  let mut out = value.to_string();
  for (key, val) in env::vars() {
    let token = format!("%{key}%");
    if out
      .to_ascii_lowercase()
      .contains(&token.to_ascii_lowercase())
    {
      out = replace_ignore_ascii_case(&out, &token, &val);
    }
  }
  out
}

#[cfg(windows)]
fn replace_ignore_ascii_case(haystack: &str, needle: &str, replacement: &str) -> String {
  let lower_haystack = haystack.to_ascii_lowercase();
  let lower_needle = needle.to_ascii_lowercase();
  let mut result = String::new();
  let mut rest = haystack;
  let mut rest_lower = lower_haystack.as_str();
  while let Some(index) = rest_lower.find(&lower_needle) {
    result.push_str(&rest[..index]);
    result.push_str(replacement);
    rest = &rest[index + needle.len()..];
    rest_lower = &rest_lower[index + needle.len()..];
  }
  result.push_str(rest);
  result
}

#[cfg(windows)]
fn windows_user_path() -> Result<String, String> {
  read_windows_path(winreg::enums::HKEY_CURRENT_USER, "Environment")
}

#[cfg(windows)]
fn windows_machine_path() -> Result<String, String> {
  read_windows_path(
    winreg::enums::HKEY_LOCAL_MACHINE,
    r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
  )
}

#[cfg(windows)]
fn read_windows_path(root: winreg::HKEY, subkey: &str) -> Result<String, String> {
  let key = winreg::RegKey::predef(root)
    .open_subkey(subkey)
    .map_err(|err| err.to_string())?;
  Ok(key.get_value("Path").unwrap_or_default())
}

#[cfg(windows)]
fn write_windows_user_path(value: &str) -> Result<(), String> {
  use winreg::enums::{KEY_READ, KEY_WRITE, RegType};
  use winreg::{RegKey, RegValue};

  let hkcu = RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
  let env = hkcu
    .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
    .map_err(|err| err.to_string())?;
  let bytes = value
    .encode_utf16()
    .chain(std::iter::once(0))
    .flat_map(u16::to_le_bytes)
    .collect();
  env
    .set_raw_value(
      "Path",
      &RegValue {
        bytes,
        vtype: RegType::REG_EXPAND_SZ,
      },
    )
    .map_err(|err| err.to_string())?;
  broadcast_windows_env_change();
  Ok(())
}

#[cfg(windows)]
fn install_windows_path(target: &Path) -> Result<(), String> {
  let dir = target
    .parent()
    .ok_or_else(|| "install directory not found".to_string())?;
  let dir = dir
    .to_string_lossy()
    .trim_end_matches(['\\', '/'])
    .to_string();
  let current = windows_user_path().unwrap_or_default();
  let next = append_path_entry(&current, &dir, ';');
  write_windows_user_path(&next)
}

#[cfg(windows)]
fn uninstall_windows_path(target: &Path) -> Result<(), String> {
  let dir = target
    .parent()
    .ok_or_else(|| "install directory not found".to_string())?;
  let dir = dir
    .to_string_lossy()
    .trim_end_matches(['\\', '/'])
    .to_string();
  let current = windows_user_path().unwrap_or_default();
  if !path_list_contains(&current, &dir, ';') {
    return Err("the Duckling install directory is not on the user PATH".into());
  }
  let next = remove_path_entry(&current, &dir, ';');
  write_windows_user_path(&next)
}

#[cfg(windows)]
fn broadcast_windows_env_change() {
  const HWND_BROADCAST: isize = 0xffff;
  const WM_SETTINGCHANGE: u32 = 0x001A;
  const SMTO_ABORTIFHUNG: u32 = 0x0002;

  #[link(name = "user32")]
  unsafe extern "system" {
    fn SendMessageTimeoutW(
      hwnd: isize,
      msg: u32,
      wparam: usize,
      lparam: isize,
      flags: u32,
      timeout: u32,
      result: *mut usize,
    ) -> isize;
  }

  let mut environment: Vec<u16> = "Environment"
    .encode_utf16()
    .chain(std::iter::once(0))
    .collect();
  let mut result = 0usize;
  unsafe {
    SendMessageTimeoutW(
      HWND_BROADCAST,
      WM_SETTINGCHANGE,
      0,
      environment.as_mut_ptr() as isize,
      SMTO_ABORTIFHUNG,
      1000,
      &mut result,
    );
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn append_path_entry_skips_duplicates() {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let first = append_path_entry("", "/opt/duckling", sep);
    assert_eq!(first, "/opt/duckling");
    let second = append_path_entry(&first, "/opt/duckling/", sep);
    assert_eq!(second, "/opt/duckling");
  }

  #[test]
  fn remove_path_entry_keeps_other_entries() {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let joined = ["/usr/bin", "/opt/duckling", "/bin"].join(&sep.to_string());
    let next = remove_path_entry(&joined, "/opt/duckling", sep);
    assert_eq!(next, ["/usr/bin", "/bin"].join(&sep.to_string()));
  }

  #[test]
  fn path_list_contains_normalizes_trailing_slash() {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let joined = ["/usr/bin", "/opt/duckling/"].join(&sep.to_string());
    assert!(path_list_contains(&joined, "/opt/duckling", sep));
  }

  #[test]
  fn status_reports_the_current_program() {
    let status = current_status(DEFAULT_COMMAND_NAME).expect("status");
    assert_eq!(status.command, "duckling");
    assert!(!status.exe_path.is_empty());
    assert!(!status.mcp_command.is_empty());
  }

  #[test]
  fn command_name_follows_the_invoked_binary() {
    assert_eq!(command_name_for_bin("duckling"), DEFAULT_COMMAND_NAME);
    assert_eq!(
      command_name_for_bin("/usr/bin/duckling"),
      DEFAULT_COMMAND_NAME
    );
    assert_eq!(
      command_name_for_bin("/opt/duckling-gpui"),
      GPUI_COMMAND_NAME
    );
    assert_eq!(command_name_for_bin("duckling-gpui.exe"), GPUI_COMMAND_NAME);
  }

  #[test]
  fn mcp_config_uses_the_given_command() {
    let parsed: serde_json::Value =
      serde_json::from_str(&build_mcp_server_config("duckling")).unwrap();
    assert_eq!(parsed["mcpServers"]["duckling"]["command"], "duckling");
    assert_eq!(parsed["mcpServers"]["duckling"]["args"][0], "mcp");

    let path = "/Applications/Duckling.app/Contents/MacOS/duckling-gpui";
    let parsed: serde_json::Value = serde_json::from_str(&build_mcp_server_config(path)).unwrap();
    assert_eq!(parsed["mcpServers"]["duckling"]["command"], path);
  }

  #[cfg(not(windows))]
  #[test]
  fn unix_install_and_uninstall_roundtrip() {
    let command = "duckling-cli-path-test";
    if unix_shim_candidates(command)
      .into_iter()
      .any(|shim| shim.exists() || fs::symlink_metadata(&shim).is_ok())
    {
      return;
    }
    install_command(command).expect("install");
    let target = cli_target_path().expect("target");
    let status = current_status(command).expect("status");
    assert!(status.managed);
    assert!(
      unix_shim_candidates(command)
        .into_iter()
        .any(|shim| shim_points_to(&shim, &target))
    );
    uninstall_command(command).expect("uninstall");
    assert!(
      unix_shim_candidates(command)
        .into_iter()
        .all(|shim| fs::symlink_metadata(&shim).is_err())
    );
  }
}
