/// Sync capability helpers matching `connector::dialect::caps_for_dialect`
/// and the Tauri frontend `capsForDialect` table.

pub fn caps_for_dialect(dialect: &str) -> connector::dialect::Caps {
  connector::dialect::caps_for_dialect(dialect)
}

pub fn has_capability(dialect: &str, name: &str) -> bool {
  caps_for_dialect(dialect)
    .names()
    .iter()
    .any(|item| *item == name)
}

pub fn can_export(dialect: &str) -> bool {
  has_capability(dialect, "export")
}

pub fn can_drop_table(dialect: &str) -> bool {
  has_capability(dialect, "drop_table")
}

pub fn can_find(dialect: &str) -> bool {
  has_capability(dialect, "find")
}

pub fn can_metadata(dialect: &str) -> bool {
  has_capability(dialect, "metadata")
}

pub fn can_list_files(dialect: &str) -> bool {
  matches!(dialect.to_ascii_lowercase().as_str(), "folder" | "quack")
}

pub fn can_union_query(dialect: &str) -> bool {
  matches!(dialect.to_ascii_lowercase().as_str(), "folder" | "quack")
}

pub fn can_open_path(dialect: &str) -> bool {
  dialect.eq_ignore_ascii_case("folder")
}

pub fn is_synthetic_schema_path(path: &str) -> bool {
  path.ends_with("-tables") || path.ends_with("-views") || path.ends_with("-files")
}

pub fn is_browsable_path_node(node_type: &str, path: &str, dialect: &str) -> bool {
  if node_type != "path" {
    return false;
  }
  let dialect = dialect.to_ascii_lowercase();
  if dialect == "folder" {
    return true;
  }
  dialect == "quack" && !is_synthetic_schema_path(path)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn file_cannot_export_or_drop() {
    assert!(!can_export("file"));
    assert!(!can_drop_table("file"));
    assert!(!has_capability("file", "find"));
  }

  #[test]
  fn folder_can_export_and_drop() {
    assert!(can_export("folder"));
    assert!(can_drop_table("folder"));
    assert!(has_capability("folder", "find"));
    assert!(can_find("folder"));
    assert!(can_metadata("folder"));
    assert!(can_list_files("folder"));
    assert!(can_union_query("folder"));
    assert!(can_open_path("folder"));
  }

  #[test]
  fn find_and_folder_actions_follow_capability_flags() {
    assert!(!can_find("file"));
    assert!(!can_find("duckdb"));
    assert!(!can_find("sqlite"));
    assert!(!can_metadata("file"));
    assert!(can_metadata("sqlite"));
    assert!(!can_list_files("file"));
    assert!(!can_list_files("duckdb"));
    assert!(can_list_files("quack"));
    assert!(can_union_query("quack"));
    assert!(!can_open_path("quack"));
    assert!(!can_open_path("file"));
    assert!(is_browsable_path_node("path", "/data", "folder"));
    assert!(!is_browsable_path_node("csv", "/data/a.csv", "folder"));
    assert!(is_browsable_path_node("path", "/remote/dir", "quack"));
    assert!(!is_browsable_path_node("path", "main-tables", "quack"));
    assert!(!is_browsable_path_node("path", "/data", "duckdb"));
  }

  #[test]
  fn duckdb_can_drop_mysql_cannot() {
    assert!(can_drop_table("duckdb"));
    assert!(!can_drop_table("mysql"));
    assert!(!can_drop_table("mariadb"));
    assert!(!can_drop_table("tidb"));
    assert!(!can_drop_table("cockroachdb"));
    assert!(can_export("mysql"));
    assert!(can_export("cockroachdb"));
  }
}
