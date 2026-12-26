use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyFormat {
  Text,
  Csv,
  Tsv,
  Markdown,
  Html,
  Json,
}

pub fn cell_text(value: Option<&Value>) -> String {
  match value {
    None | Some(Value::Null) => String::new(),
    Some(Value::String(s)) => s.clone(),
    Some(Value::Bool(b)) => b.to_string(),
    Some(Value::Number(n)) => n.to_string(),
    Some(other) => other.to_string(),
  }
}

pub fn format_rows(
  columns: &[String],
  rows: &[Vec<String>],
  format: CopyFormat,
  header: bool,
) -> String {
  match format {
    CopyFormat::Text => rows
      .iter()
      .map(|r| r.join("\t"))
      .collect::<Vec<_>>()
      .join("\n"),
    CopyFormat::Csv => delimited(columns, rows, ',', header),
    CopyFormat::Tsv => delimited(columns, rows, '\t', header),
    CopyFormat::Markdown => markdown(columns, rows),
    CopyFormat::Html => html(columns, rows),
    CopyFormat::Json => json_rows(columns, rows),
  }
}

fn escape_csv(value: &str, delim: char) -> String {
  if value.contains(delim) || value.contains('"') || value.contains('\n') {
    format!("\"{}\"", value.replace('"', "\"\""))
  } else {
    value.to_string()
  }
}

fn delimited(columns: &[String], rows: &[Vec<String>], delim: char, header: bool) -> String {
  let mut out = String::new();
  if header {
    out.push_str(
      &columns
        .iter()
        .map(|c| escape_csv(c, delim))
        .collect::<Vec<_>>()
        .join(&delim.to_string()),
    );
    out.push('\n');
  }
  for row in rows {
    out.push_str(
      &row
        .iter()
        .map(|c| escape_csv(c, delim))
        .collect::<Vec<_>>()
        .join(&delim.to_string()),
    );
    out.push('\n');
  }
  out
}

fn markdown(columns: &[String], rows: &[Vec<String>]) -> String {
  let mut out = String::new();
  out.push('|');
  for c in columns {
    out.push(' ');
    out.push_str(&c.replace('|', "\\|"));
    out.push_str(" |");
  }
  out.push('\n');
  out.push('|');
  for _ in columns {
    out.push_str(" --- |");
  }
  out.push('\n');
  for row in rows {
    out.push('|');
    for cell in row {
      out.push(' ');
      out.push_str(&cell.replace('|', "\\|"));
      out.push_str(" |");
    }
    out.push('\n');
  }
  out
}

fn html(columns: &[String], rows: &[Vec<String>]) -> String {
  let mut out = String::from("<table><thead><tr>");
  for c in columns {
    out.push_str("<th>");
    out.push_str(&html_escape(c));
    out.push_str("</th>");
  }
  out.push_str("</tr></thead><tbody>");
  for row in rows {
    out.push_str("<tr>");
    for cell in row {
      out.push_str("<td>");
      out.push_str(&html_escape(cell));
      out.push_str("</td>");
    }
    out.push_str("</tr>");
  }
  out.push_str("</tbody></table>");
  out
}

fn html_escape(s: &str) -> String {
  s.replace('&', "&amp;")
    .replace('<', "&lt;")
    .replace('>', "&gt;")
    .replace('"', "&quot;")
}

fn json_rows(columns: &[String], rows: &[Vec<String>]) -> String {
  let values: Vec<serde_json::Map<String, Value>> = rows
    .iter()
    .map(|row| {
      let mut map = serde_json::Map::new();
      for (i, col) in columns.iter().enumerate() {
        map.insert(
          col.clone(),
          Value::String(row.get(i).cloned().unwrap_or_default()),
        );
      }
      map
    })
    .collect();
  serde_json::to_string_pretty(&values).unwrap_or_else(|_| "[]".into())
}

pub fn sql_literal(value: &str, dialect: &str) -> String {
  if value.is_empty() {
    return "NULL".into();
  }
  if looks_like_number(value) {
    return value.to_string();
  }
  if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false") {
    let d = dialect.to_ascii_lowercase();
    if matches!(d.as_str(), "mysql" | "mariadb" | "tidb" | "sqlite") {
      return if value.eq_ignore_ascii_case("true") { "1".into() } else { "0".into() };
    }
    return value.to_ascii_uppercase();
  }
  format!("'{}'", value.replace('\'', "''"))
}

fn looks_like_number(value: &str) -> bool {
  let trimmed = value.trim();
  if trimmed.is_empty() {
    return false;
  }
  trimmed.parse::<i64>().is_ok() || trimmed.parse::<f64>().is_ok()
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn filter_clause(column: &str, value: &str, dialect: &str) -> String {
  filter_clause_value(column, &Value::String(value.to_string()), dialect)
}

pub fn filter_clause_value(column: &str, value: &Value, dialect: &str) -> String {
  let ident = crate::sql::quote_ident_for(column, dialect);
  match value {
    Value::Null => format!("{ident} IS NULL"),
    Value::Number(n) => format!("{ident} = {n}"),
    Value::Bool(flag) => {
      let d = dialect.to_ascii_lowercase();
      let lit = if matches!(d.as_str(), "mysql" | "mariadb" | "tidb" | "sqlite") {
        if *flag { "1" } else { "0" }
      } else if *flag {
        "TRUE"
      } else {
        "FALSE"
      };
      format!("{ident} = {lit}")
    }
    Value::String(text) if text.is_empty() => format!("{ident} IS NULL"),
    Value::String(text) => format!("{ident} = {}", sql_literal(text, dialect)),
    other => format!("{ident} = {}", sql_literal(&other.to_string(), dialect)),
  }
}

pub fn merge_where(existing: Option<&str>, predicate: &str) -> String {
  let prev = existing.map(str::trim).filter(|s| !s.is_empty());
  let predicate = predicate.trim();
  match prev {
    Some(prev) if !predicate.is_empty() => format!("({prev}) AND ({predicate})"),
    Some(prev) => prev.to_string(),
    None => predicate.to_string(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn csv_quotes_commas() {
    let out = format_rows(
      &["a".into()],
      &[vec!["x,y".into()]],
      CopyFormat::Csv,
      true,
    );
    assert!(out.contains("\"x,y\""));
  }

  #[test]
  fn markdown_table() {
    let out = format_rows(
      &["id".into(), "name".into()],
      &[vec!["1".into(), "ann".into()]],
      CopyFormat::Markdown,
      true,
    );
    assert!(out.contains("| id | name |"));
    assert!(out.contains("| 1 | ann |"));
  }

  #[test]
  fn filter_clause_quotes_by_dialect() {
    assert_eq!(filter_clause("order items", "tea", "mysql"), "`order items` = 'tea'");
    assert_eq!(filter_clause("金额", "", "mysql"), "`金额` IS NULL");
    assert_eq!(filter_clause("order items", "tea", "postgres"), "\"order items\" = 'tea'");
    assert_eq!(filter_clause("金额", "x", "duckdb"), "\"金额\" = 'x'");
  }

  #[test]
  fn filter_clause_handles_null_quotes_and_numbers() {
    assert_eq!(
      filter_clause_value("name", &Value::Null, "postgres"),
      "\"name\" IS NULL"
    );
    assert_eq!(
      filter_clause("name", "O'Reilly", "mysql"),
      "`name` = 'O''Reilly'"
    );
    assert_eq!(
      filter_clause_value("qty", &serde_json::json!(12), "duckdb"),
      "\"qty\" = 12"
    );
    assert_eq!(filter_clause("qty", "12", "mariadb"), "`qty` = 12");
    assert_eq!(
      filter_clause("name", "O'Reilly", "cockroachdb"),
      "\"name\" = 'O''Reilly'"
    );
    assert_eq!(
      merge_where(Some("id > 1"), "\"name\" = 'tea'"),
      "(id > 1) AND (\"name\" = 'tea')"
    );
  }
}
