/// Folder / file-connection helpers matching the Tauri table context menu.

pub fn sql_string(value: &str) -> String {
  format!("'{}'", value.replace('\'', "''"))
}

pub fn normalize_folder_path(path: &str) -> String {
  let trimmed = path.trim().trim_end_matches(['/', '\\']);
  trimmed.replace('\\', "/")
}

pub fn union_glob_expr(path: &str, ext: &str) -> String {
  let dir = normalize_folder_path(path);
  let glob = format!("{dir}/*.{ext}");
  let literal = sql_string(&glob);
  match ext {
    "parquet" => format!("read_parquet({literal}, union_by_name=true, filename=true)"),
    "csv" => format!("read_csv({literal}, union_by_name=true, filename=true)"),
    "tsv" => format!("read_csv({literal}, union_by_name=true, filename=true, delim='\\t')"),
    other => format!("read_csv({literal}, union_by_name=true, filename=true) /* {other} */"),
  }
}

pub fn union_parquet_expr(path: &str) -> String {
  union_glob_expr(path, "parquet")
}

pub fn union_csv_expr(path: &str) -> String {
  union_glob_expr(path, "csv")
}

pub fn open_in_file_manager(path: &str) -> Result<(), String> {
  duckling_core::files::open_path(path)
}

pub fn row_field<'a>(row: &'a serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<&'a str> {
  for key in keys {
    for (name, value) in row {
      if name.eq_ignore_ascii_case(key) {
        if let Some(text) = value.as_str() {
          if !text.trim().is_empty() {
            return Some(text);
          }
        } else if !value.is_null() {
          // numeric / bool values are not table identifiers
        }
      }
    }
  }
  None
}

pub fn resolve_table_id(row: &serde_json::Map<String, serde_json::Value>, schema: Option<&str>) -> Option<String> {
  let name = row_field(
    row,
    &[
      "table_name",
      "TABLE_NAME",
      "name",
      "Name",
      "NAME",
      "filename",
      "file",
      "path",
    ],
  )?;
  let table_schema = row_field(row, &["table_schema", "TABLE_SCHEMA", "schema", "Schema"]).or(schema);
  if let Some(table_schema) = table_schema {
    if !table_schema.is_empty() && !name.contains('.') && !name.contains('/') && !name.contains('\\') {
      return Some(format!("{table_schema}.{name}"));
    }
  }
  Some(name.to_string())
}

pub fn resolve_open_target(row: &serde_json::Map<String, serde_json::Value>, schema: Option<&str>) -> Option<String> {
  if let Some(filename) = row_field(row, &["filename", "file", "path"]) {
    return Some(filename.to_string());
  }
  resolve_table_id(row, schema)
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn union_sql_quotes_spaces_and_quotes() {
    assert_eq!(
      union_parquet_expr("/data/sales"),
      "read_parquet('/data/sales/*.parquet', union_by_name=true, filename=true)"
    );
    assert_eq!(
      union_csv_expr("/data/sales"),
      "read_csv('/data/sales/*.csv', union_by_name=true, filename=true)"
    );
    assert_eq!(
      union_parquet_expr("/data/my files/"),
      "read_parquet('/data/my files/*.parquet', union_by_name=true, filename=true)"
    );
    assert_eq!(
      union_csv_expr(r"C:\data\o'reilly"),
      "read_csv('C:/data/o''reilly/*.csv', union_by_name=true, filename=true)"
    );
    assert_eq!(
      union_parquet_expr(r"D:\sets\Q1 reports"),
      "read_parquet('D:/sets/Q1 reports/*.parquet', union_by_name=true, filename=true)"
    );
  }

  #[test]
  fn resolve_table_and_file_rows() {
    let table = json!({"table_schema":"sales","table_name":"orders"})
      .as_object()
      .unwrap()
      .clone();
    assert_eq!(resolve_table_id(&table, None).as_deref(), Some("sales.orders"));
    let file = json!({"filename":"/data/a.csv","size":12}).as_object().unwrap().clone();
    assert_eq!(resolve_open_target(&file, None).as_deref(), Some("/data/a.csv"));
    let hit = json!({"filename":"/data/a.csv","col":"id","count":2})
      .as_object()
      .unwrap()
      .clone();
    assert_eq!(resolve_open_target(&hit, None).as_deref(), Some("/data/a.csv"));
  }
}
