use std::path::{Component, Path, PathBuf};

fn normalize_lexically(path: &Path) -> PathBuf {
  let mut out = PathBuf::new();
  for component in path.components() {
    match component {
      Component::CurDir => {}
      Component::ParentDir => {
        let _ = out.pop();
      }
      other => out.push(other.as_os_str()),
    }
  }
  out
}

fn strip_dot_slash(path: &str) -> &str {
  path
    .strip_prefix("./")
    .or_else(|| path.strip_prefix(".\\"))
    .unwrap_or(path)
}

/// Resolve a folder-connection table path and ensure it stays inside `root`.
pub fn resolve_folder_drop_path(root: &str, table: &str) -> Result<PathBuf, String> {
  let root = root.trim();
  let table = table.trim();
  if root.is_empty() {
    return Err("folder connection has no path".into());
  }
  if table.is_empty() {
    return Err("table path is empty".into());
  }
  let root_path = normalize_lexically(Path::new(root));
  let raw = Path::new(table);
  let joined = if raw.is_absolute() {
    raw.to_path_buf()
  } else {
    root_path.join(strip_dot_slash(table))
  };
  let target = normalize_lexically(&joined);
  if target == root_path {
    return Err("cannot drop the folder root".into());
  }
  if !target.starts_with(&root_path) {
    return Err("path is outside the folder connection".into());
  }
  Ok(target)
}

pub fn delete_folder_table(root: &str, table: &str) -> Result<(), String> {
  let path = resolve_folder_drop_path(root, table)?;
  if path.is_dir() {
    std::fs::remove_dir_all(&path).map_err(|err| err.to_string())
  } else {
    std::fs::remove_file(&path).map_err(|err| err.to_string())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;

  #[test]
  fn accepts_file_inside_root() {
    let path = resolve_folder_drop_path("/data/sales", "/data/sales/a.csv").unwrap();
    assert_eq!(path, PathBuf::from("/data/sales/a.csv"));
  }

  #[test]
  fn joins_relative_paths() {
    let path = resolve_folder_drop_path("/data/sales", "./nested/a.csv").unwrap();
    assert_eq!(path, PathBuf::from("/data/sales/nested/a.csv"));
  }

  #[test]
  fn rejects_parent_escape() {
    let err = resolve_folder_drop_path("/data/sales", "/data/sales/../secret.csv").unwrap_err();
    assert!(err.contains("outside"));
    let err = resolve_folder_drop_path("/data/sales", "../secret.csv").unwrap_err();
    assert!(err.contains("outside"));
  }

  #[test]
  fn rejects_folder_root() {
    let err = resolve_folder_drop_path("/data/sales", "/data/sales").unwrap_err();
    assert!(err.contains("root"));
  }

  #[test]
  fn deletes_file_inside_temp_root() {
    let dir = std::env::temp_dir().join(format!("duckling-gpui-drop-{}", crate::persist::new_id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.csv");
    fs::write(&file, "id\n1\n").unwrap();
    delete_folder_table(dir.to_str().unwrap(), file.to_str().unwrap()).unwrap();
    assert!(!file.exists());
    let _ = fs::remove_dir_all(&dir);
  }
}
