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

pub fn filter_clause(column: &str, value: &str, dialect: &str) -> String {
  let ident = crate::sql::quote_ident_for(column, dialect);
  if value.is_empty() {
    format!("{ident} IS NULL")
  } else {
    format!("{ident} = '{}'", value.replace('\'', "''"))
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
}
