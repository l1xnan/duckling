use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use sqlformat::{FormatOptions, QueryParams};

use connector::utils::TreeNode;

pub fn format_sql(sql: &str) -> String {
  let params = QueryParams::default();
  let options = FormatOptions::default();
  sqlformat::format(sql, &params, &options)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SqlfmtCheckResult {
  pub available: bool,
  pub path: String,
  pub version: Option<String>,
  pub error: Option<String>,
}

fn resolve_sqlfmt_bin(path: Option<&str>) -> String {
  path
    .map(str::trim)
    .filter(|p| !p.is_empty())
    .unwrap_or("sqlfmt")
    .to_string()
}

fn configure_no_window(cmd: &mut Command) {
  #[cfg(windows)]
  {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
  }
  #[cfg(not(windows))]
  {
    let _ = cmd;
  }
}

pub fn check_sqlfmt(path: Option<String>) -> SqlfmtCheckResult {
  let bin = resolve_sqlfmt_bin(path.as_deref());
  let mut cmd = Command::new(&bin);
  cmd.arg("--version");
  cmd.stdout(Stdio::piped());
  cmd.stderr(Stdio::piped());
  configure_no_window(&mut cmd);

  match cmd.output() {
    Ok(output) if output.status.success() => {
      let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
      let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
      let version = if !stdout.is_empty() {
        Some(stdout)
      } else if !stderr.is_empty() {
        Some(stderr)
      } else {
        Some("ok".to_string())
      };
      SqlfmtCheckResult {
        available: true,
        path: bin,
        version,
        error: None,
      }
    }
    Ok(output) => {
      let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
      let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
      let detail = if !stderr.is_empty() {
        stderr
      } else if !stdout.is_empty() {
        stdout
      } else {
        format!("exit code {}", output.status)
      };
      SqlfmtCheckResult {
        available: false,
        path: bin,
        version: None,
        error: Some(detail),
      }
    }
    Err(err) => SqlfmtCheckResult {
      available: false,
      path: bin,
      version: None,
      error: Some(err.to_string()),
    },
  }
}

pub fn format_sql_sqlfmt(
  sql: String,
  path: Option<String>,
  line_length: Option<u32>,
  dialect: Option<String>,
) -> Result<String, String> {
  let bin = resolve_sqlfmt_bin(path.as_deref());
  let mut cmd = Command::new(&bin);
  if let Some(len) = line_length {
    cmd.arg("--line-length").arg(len.to_string());
  }
  if let Some(d) = dialect
    .as_deref()
    .map(str::trim)
    .filter(|d| !d.is_empty() && *d != "polyglot")
  {
    cmd.arg("--dialect").arg(d);
  }
  cmd.arg("-");
  cmd.stdin(Stdio::piped());
  cmd.stdout(Stdio::piped());
  cmd.stderr(Stdio::piped());
  configure_no_window(&mut cmd);

  let mut child = cmd
    .spawn()
    .map_err(|e| format!("failed to start `{bin}`: {e}"))?;

  {
    let mut stdin = child
      .stdin
      .take()
      .ok_or_else(|| format!("failed to open stdin for `{bin}`"))?;
    stdin
      .write_all(sql.as_bytes())
      .map_err(|e| format!("failed to write SQL to `{bin}`: {e}"))?;
  }

  let output = child
    .wait_with_output()
    .map_err(|e| format!("failed to wait for `{bin}`: {e}"))?;

  if !output.status.success() {
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let detail = if !stderr.is_empty() {
      stderr
    } else if !stdout.is_empty() {
      stdout
    } else {
      format!("exit code {}", output.status)
    };
    return Err(format!("`{bin}` failed: {detail}"));
  }

  String::from_utf8(output.stdout).map_err(|e| format!("invalid utf-8 from `{bin}`: {e}"))
}

pub fn list_sql_dir(path: &str) -> Result<TreeNode, String> {
  let p = Path::new(path);
  if !p.exists() {
    return Err(format!("the path does not exist: {path}"));
  }
  connector::dialect::folder::sql_directory_tree(p)
    .ok_or_else(|| format!("unable to list sql directory: {path}"))
}

const SQL_CONTENT_SCAN_LIMIT: u64 = 1_048_576;

fn sql_file_contains(path: &str, query_lower: &str) -> bool {
  let meta = match std::fs::metadata(path) {
    Ok(meta) if meta.is_file() => meta,
    _ => return false,
  };
  if meta.len() > SQL_CONTENT_SCAN_LIMIT {
    return false;
  }
  let text = match std::fs::read_to_string(path) {
    Ok(text) => text,
    Err(_) => return false,
  };
  text.to_lowercase().contains(query_lower)
}

pub fn search_sql_contents(paths: Vec<String>, query: String) -> Vec<String> {
  let query = query.trim().to_lowercase();
  if query.is_empty() {
    return Vec::new();
  }
  paths
    .into_iter()
    .filter(|path| sql_file_contains(path, &query))
    .collect()
}

pub fn read_text_file(path: &str) -> Result<String, String> {
  let p = Path::new(path);
  if !p.is_file() {
    return Err(format!("not a file: {path}"));
  }
  std::fs::read_to_string(p).map_err(|e| e.to_string())
}

pub fn write_text_file(path: &str, contents: String) -> Result<(), String> {
  let p = Path::new(path);
  if let Some(parent) = p.parent() {
    if !parent.as_os_str().is_empty() {
      std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
  }
  std::fs::write(p, contents).map_err(|e| e.to_string())
}

const SCRATCH_DIR: &str = "scratch";

fn sanitize_scratch_id(id: &str) -> String {
  id.chars()
    .map(|c| {
      if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
        c
      } else {
        '_'
      }
    })
    .collect()
}

pub fn scratch_dir(data_dir: &Path) -> Result<PathBuf, String> {
  let dir = data_dir.join(SCRATCH_DIR);
  std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
  Ok(dir)
}

fn scratch_file_path(data_dir: &Path, id: &str) -> Result<PathBuf, String> {
  let safe = sanitize_scratch_id(id);
  if safe.is_empty() {
    return Err("invalid scratch id".into());
  }
  Ok(scratch_dir(data_dir)?.join(format!("{safe}.sql")))
}

pub fn get_scratch_dir(data_dir: &Path) -> Result<String, String> {
  let dir = scratch_dir(data_dir)?;
  Ok(dir.to_string_lossy().replace('\\', "/"))
}

pub fn write_scratch_sql(data_dir: &Path, id: &str, contents: String) -> Result<String, String> {
  let path = scratch_file_path(data_dir, id)?;
  std::fs::write(&path, contents).map_err(|e| e.to_string())?;
  Ok(path.to_string_lossy().replace('\\', "/"))
}

pub fn read_scratch_sql(data_dir: &Path, id: &str) -> Result<String, String> {
  let path = scratch_file_path(data_dir, id)?;
  if !path.is_file() {
    return Ok(String::new());
  }
  std::fs::read_to_string(&path).map_err(|e| e.to_string())
}

pub fn delete_scratch_sql(data_dir: &Path, id: &str) -> Result<(), String> {
  let path = scratch_file_path(data_dir, id)?;
  if path.is_file() {
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
  }
  Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct ScratchSqlEntry {
  pub id: String,
  pub path: String,
}

pub fn list_scratch_sql(data_dir: &Path) -> Result<Vec<ScratchSqlEntry>, String> {
  let dir = scratch_dir(data_dir)?;
  let mut out = Vec::new();
  let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
  for entry in entries.flatten() {
    let path = entry.path();
    if !path.is_file() {
      continue;
    }
    let is_sql = path
      .extension()
      .and_then(|e| e.to_str())
      .map(|e| e.eq_ignore_ascii_case("sql"))
      .unwrap_or(false);
    if !is_sql {
      continue;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
      continue;
    };
    out.push(ScratchSqlEntry {
      id: stem.to_string(),
      path: path.to_string_lossy().replace('\\', "/"),
    });
  }
  out.sort_by(|a, b| a.id.cmp(&b.id));
  Ok(out)
}

pub fn open_path(path: &str) -> Result<(), String> {
  let p = Path::new(path);
  if !p.exists() {
    return Err(format!("the path does not exist: {path}"));
  }

  if p.is_file() {
    #[cfg(target_os = "windows")]
    {
      let cmd = format!("/select,{}", path.replace('/', "\\"));
      log::info!("command: {cmd}");
      let _ = Command::new("explorer").arg(cmd).status();
      return Ok(());
    }
  }

  let to_open = if p.is_file() {
    p.parent()
      .ok_or_else(|| format!("unable to obtain the parent directory: {path}"))?
  } else {
    p
  };

  match open::that(to_open) {
    Ok(()) => log::info!("Opened '{path}' successfully."),
    Err(err) => log::warn!("An error occurred when opening '{path}': {err}"),
  }
  Ok(())
}

pub fn list_system_fonts() -> Result<Vec<String>, String> {
  let mut db = fontdb::Database::new();
  db.load_system_fonts();

  let mut families: Vec<String> = db
    .faces()
    .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
    .collect();

  families.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
  families.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
  Ok(families)
}

pub fn default_data_dir(identifier: &str) -> PathBuf {
  #[cfg(windows)]
  {
    if let Ok(appdata) = std::env::var("APPDATA") {
      return PathBuf::from(appdata).join(identifier);
    }
  }
  #[cfg(target_os = "macos")]
  {
    if let Ok(home) = std::env::var("HOME") {
      return PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join(identifier);
    }
  }
  #[cfg(all(unix, not(target_os = "macos")))]
  {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
      return PathBuf::from(xdg).join(identifier);
    }
    if let Ok(home) = std::env::var("HOME") {
      return PathBuf::from(home)
        .join(".local")
        .join("share")
        .join(identifier);
    }
  }
  PathBuf::from(".").join(identifier)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn resolve_sqlfmt_bin_defaults_and_custom() {
    assert_eq!(resolve_sqlfmt_bin(None), "sqlfmt");
    assert_eq!(resolve_sqlfmt_bin(Some("")), "sqlfmt");
    assert_eq!(resolve_sqlfmt_bin(Some("  ")), "sqlfmt");
    assert_eq!(
      resolve_sqlfmt_bin(Some(" /usr/bin/sqlfmt ")),
      "/usr/bin/sqlfmt"
    );
  }

  #[test]
  fn format_sql_roundtrip_smoke() {
    let out = format_sql("select 1");
    assert!(out.to_lowercase().contains("select"));
  }
}
