use serde::{Deserialize, Serialize};

/// DuckDB `read_csv` options persisted with GPUI settings.
/// Field names match the Tauri app's `csv` settings (`delim`, `quote`, `escape`, `new_line`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CsvReadParams {
  pub delim: String,
  pub quote: String,
  pub escape: String,
  pub new_line: String,
  pub header: String,
}

pub fn is_file_dialect(dialect: &str) -> bool {
  matches!(dialect.to_ascii_lowercase().as_str(), "file" | "folder")
}

pub fn is_read_function(table: &str) -> bool {
  let t = table.trim().to_ascii_lowercase();
  (t.starts_with("read_csv(")
    || t.starts_with("read_parquet(")
    || t.starts_with("read_json(")
    || t.starts_with("read_xlsx("))
    && t.ends_with(')')
}

fn sql_string(value: &str) -> String {
  format!("'{}'", value.replace('\'', "''"))
}

fn file_extension(path: &str) -> String {
  std::path::Path::new(path)
    .extension()
    .and_then(|ext| ext.to_str())
    .unwrap_or("")
    .to_ascii_lowercase()
}

fn csv_params_sql(csv: &CsvReadParams, force_tab: bool) -> Vec<String> {
  let mut params = vec!["auto_detect=true".into(), "union_by_name=true".into()];
  let delim = csv.delim.trim();
  if force_tab && delim.is_empty() {
    params.push("delim='\\t'".into());
  } else if !delim.is_empty() {
    params.push(format!("delim={}", sql_string(delim)));
  }
  if !csv.quote.trim().is_empty() {
    params.push(format!("quote={}", sql_string(csv.quote.trim())));
  }
  if !csv.escape.trim().is_empty() {
    params.push(format!("escape={}", sql_string(csv.escape.trim())));
  }
  if !csv.new_line.trim().is_empty() {
    params.push(format!("new_line={}", sql_string(csv.new_line.trim())));
  }
  match csv.header.trim().to_ascii_lowercase().as_str() {
    "true" | "1" | "yes" => params.push("header=true".into()),
    "false" | "0" | "no" => params.push("header=false".into()),
    _ => {}
  }
  params
}

/// Rewrite a file/folder table path into a DuckDB `read_*` expression.
/// Non-file dialects and already-rewritten expressions are returned unchanged.
pub fn rewrite_table_expr(table: &str, dialect: &str, csv: &CsvReadParams) -> String {
  let table = table.trim();
  if table.is_empty() || is_read_function(table) || !is_file_dialect(dialect) {
    return table.to_string();
  }
  let ext = file_extension(table);
  let path = sql_string(table);
  match ext.as_str() {
    "csv" => format!("read_csv({path}, {})", csv_params_sql(csv, false).join(", ")),
    "tsv" => format!("read_csv({path}, {})", csv_params_sql(csv, true).join(", ")),
    "parquet" => format!("read_parquet({path}, union_by_name=true)"),
    "xlsx" => format!("read_xlsx({path}, ignore_errors=true, all_varchar=true)"),
    "json" | "jsonl" | "ndjson" => format!("read_json({path}, union_by_name=true)"),
    _ => table.to_string(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn csv() -> CsvReadParams {
    CsvReadParams::default()
  }

  #[test]
  fn rewrites_known_extensions_for_file_and_folder() {
    assert_eq!(
      rewrite_table_expr("/data/sales.csv", "file", &csv()),
      "read_csv('/data/sales.csv', auto_detect=true, union_by_name=true)"
    );
    assert_eq!(
      rewrite_table_expr("/data/sales.tsv", "folder", &csv()),
      "read_csv('/data/sales.tsv', auto_detect=true, union_by_name=true, delim='\\t')"
    );
    assert_eq!(
      rewrite_table_expr("/data/sales.parquet", "folder", &csv()),
      "read_parquet('/data/sales.parquet', union_by_name=true)"
    );
    assert_eq!(
      rewrite_table_expr("/data/book.xlsx", "file", &csv()),
      "read_xlsx('/data/book.xlsx', ignore_errors=true, all_varchar=true)"
    );
    assert_eq!(
      rewrite_table_expr("/data/rows.json", "file", &csv()),
      "read_json('/data/rows.json', union_by_name=true)"
    );
    assert_eq!(
      rewrite_table_expr("/data/rows.jsonl", "folder", &csv()),
      "read_json('/data/rows.jsonl', union_by_name=true)"
    );
    assert_eq!(
      rewrite_table_expr("/data/rows.ndjson", "file", &csv()),
      "read_json('/data/rows.ndjson', union_by_name=true)"
    );
  }

  #[test]
  fn csv_params_are_appended_when_set() {
    let csv = CsvReadParams {
      delim: ";".into(),
      quote: "\"".into(),
      escape: "\\".into(),
      new_line: "\\n".into(),
      header: "true".into(),
    };
    assert_eq!(
      rewrite_table_expr("a.csv", "file", &csv),
      "read_csv('a.csv', auto_detect=true, union_by_name=true, delim=';', quote='\"', escape='\\', new_line='\\n', header=true)"
    );
  }

  #[test]
  fn custom_delim_overrides_tsv_tab() {
    let csv = CsvReadParams {
      delim: "|".into(),
      ..Default::default()
    };
    assert!(rewrite_table_expr("a.tsv", "folder", &csv).contains("delim='|'"));
    assert!(!rewrite_table_expr("a.tsv", "folder", &csv).contains("delim='\\t'"));
  }

  #[test]
  fn leaves_sql_tables_and_existing_functions_alone() {
    assert_eq!(rewrite_table_expr("orders", "postgres", &csv()), "orders");
    assert_eq!(
      rewrite_table_expr("read_csv('a.csv')", "file", &csv()),
      "read_csv('a.csv')"
    );
    assert_eq!(rewrite_table_expr("/data/notes.txt", "folder", &csv()), "/data/notes.txt");
  }

  #[test]
  fn escapes_quotes_in_paths() {
    assert_eq!(
      rewrite_table_expr("/data/o'reilly.csv", "file", &csv()),
      "read_csv('/data/o''reilly.csv', auto_detect=true, union_by_name=true)"
    );
  }
}
