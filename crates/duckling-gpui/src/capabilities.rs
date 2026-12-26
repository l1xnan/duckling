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
