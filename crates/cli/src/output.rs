use std::io::{self, IsTerminal, Write};

use serde_json::Value;

use crate::redact::redact_json_value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
  Json,
  Table,
  Csv,
  Tsv,
  Markdown,
}

impl OutputFormat {
  pub fn parse(raw: &str) -> anyhow::Result<Self> {
    match raw.to_ascii_lowercase().as_str() {
      "json" => Ok(Self::Json),
      "table" | "text" => Ok(Self::Table),
      "csv" => Ok(Self::Csv),
      "tsv" => Ok(Self::Tsv),
      "markdown" | "md" => Ok(Self::Markdown),
      other => anyhow::bail!("unsupported format '{other}' (json|table|csv|tsv|markdown)"),
    }
  }

  pub fn default_for_stdout() -> Self {
    if io::stdout().is_terminal() {
      Self::Table
    } else {
      Self::Json
    }
  }
}

pub fn print_value(value: &Value, format: OutputFormat) -> anyhow::Result<()> {
  let mut redacted = value.clone();
  redact_json_value(&mut redacted);
  let rendered = render_value(&redacted, format)?;
  let mut stdout = io::stdout().lock();
  stdout.write_all(rendered.as_bytes())?;
  if !rendered.ends_with('\n') {
    stdout.write_all(b"\n")?;
  }
  Ok(())
}

pub fn render_value(value: &Value, format: OutputFormat) -> anyhow::Result<String> {
  match format {
    OutputFormat::Json => Ok(serde_json::to_string_pretty(value)?),
    OutputFormat::Table => Ok(render_table(value)),
    OutputFormat::Csv => Ok(render_delimited(value, ',')),
    OutputFormat::Tsv => Ok(render_delimited(value, '\t')),
    OutputFormat::Markdown => Ok(render_markdown(value)),
  }
}

fn rows_and_columns(value: &Value) -> (Vec<String>, Vec<Vec<String>>) {
  if let Some(rows) = value.get("rows").and_then(|v| v.as_array()) {
    let columns = value
      .get("columns")
      .and_then(|v| v.as_array())
      .map(|cols| {
        cols
          .iter()
          .map(|c| {
            c.get("name")
              .and_then(|n| n.as_str())
              .or_else(|| c.as_str())
              .unwrap_or("")
              .to_string()
          })
          .collect::<Vec<_>>()
      })
      .unwrap_or_else(|| {
        rows
          .first()
          .and_then(|r| r.as_object())
          .map(|o| o.keys().cloned().collect())
          .unwrap_or_default()
      });
    let data = rows
      .iter()
      .map(|row| {
        columns
          .iter()
          .map(|col| cell_to_string(row.get(col).unwrap_or(&Value::Null)))
          .collect()
      })
      .collect();
    return (columns, data);
  }

  if let Some(arr) = value.as_array() {
    if arr.iter().all(|v| v.is_object()) {
      let mut columns = Vec::new();
      for item in arr {
        if let Some(obj) = item.as_object() {
          for key in obj.keys() {
            if !columns.contains(key) {
              columns.push(key.clone());
            }
          }
        }
      }
      let data = arr
        .iter()
        .map(|row| {
          columns
            .iter()
            .map(|col| cell_to_string(row.get(col).unwrap_or(&Value::Null)))
            .collect()
        })
        .collect();
      return (columns, data);
    }
    let data = arr
      .iter()
      .map(|v| vec![cell_to_string(v)])
      .collect::<Vec<_>>();
    return (vec!["value".into()], data);
  }

  if let Some(obj) = value.as_object() {
    let columns = vec!["key".into(), "value".into()];
    let data = obj
      .iter()
      .map(|(k, v)| vec![k.clone(), cell_to_string(v)])
      .collect();
    return (columns, data);
  }

  (vec!["value".into()], vec![vec![cell_to_string(value)]])
}

fn cell_to_string(value: &Value) -> String {
  match value {
    Value::Null => "".into(),
    Value::String(s) => s.clone(),
    other => other.to_string(),
  }
}

fn render_table(value: &Value) -> String {
  let (columns, rows) = rows_and_columns(value);
  if columns.is_empty() {
    return serde_json::to_string_pretty(value).unwrap_or_default();
  }
  let mut widths: Vec<usize> = columns.iter().map(|c| char_len(c)).collect();
  for row in &rows {
    for (i, cell) in row.iter().enumerate() {
      if i < widths.len() {
        widths[i] = widths[i].max(char_len(cell).min(60));
      }
    }
  }
  let mut out = String::new();
  out.push_str(&fmt_row(&columns, &widths));
  out.push('\n');
  out.push_str(
    &widths
      .iter()
      .map(|w| "-".repeat(*w))
      .collect::<Vec<_>>()
      .join("-+-"),
  );
  out.push('\n');
  for row in rows {
    out.push_str(&fmt_row(&row, &widths));
    out.push('\n');
  }
  if let Some(meta) = value.get("truncated").and_then(|v| v.as_bool())
    && meta
  {
    out.push_str("(truncated)\n");
  }
  out
}

fn fmt_row(cells: &[String], widths: &[usize]) -> String {
  cells
    .iter()
    .enumerate()
    .map(|(i, cell)| {
      let width = widths.get(i).copied().unwrap_or_else(|| char_len(cell));
      let clipped = clip_cell(cell, width);
      format!("{clipped:<width$}")
    })
    .collect::<Vec<_>>()
    .join(" | ")
}

fn char_len(value: &str) -> usize {
  value.chars().count()
}

fn clip_cell(cell: &str, width: usize) -> String {
  if char_len(cell) <= width {
    return cell.to_string();
  }
  if width == 0 {
    return String::new();
  }
  let mut clipped: String = cell.chars().take(width.saturating_sub(1)).collect();
  clipped.push('…');
  clipped
}

fn render_delimited(value: &Value, delim: char) -> String {
  let (columns, rows) = rows_and_columns(value);
  let mut out = String::new();
  out.push_str(
    &columns
      .iter()
      .map(|c| csv_escape(c, delim))
      .collect::<Vec<_>>()
      .join(&delim.to_string()),
  );
  out.push('\n');
  for row in rows {
    out.push_str(
      &row
        .iter()
        .map(|c| csv_escape(c, delim))
        .collect::<Vec<_>>()
        .join(&delim.to_string()),
    );
    out.push('\n');
  }
  out
}

fn csv_escape(value: &str, delim: char) -> String {
  if value.contains(delim) || value.contains('"') || value.contains('\n') {
    format!("\"{}\"", value.replace('"', "\"\""))
  } else {
    value.to_string()
  }
}

fn render_markdown(value: &Value) -> String {
  let (columns, rows) = rows_and_columns(value);
  if columns.is_empty() {
    return format!(
      "```json\n{}\n```",
      serde_json::to_string_pretty(value).unwrap_or_default()
    );
  }
  let mut out = String::new();
  out.push('|');
  for col in &columns {
    out.push_str(&format!(" {} |", col.replace('|', "\\|")));
  }
  out.push('\n');
  out.push('|');
  for _ in &columns {
    out.push_str(" --- |");
  }
  out.push('\n');
  for row in rows {
    out.push('|');
    for cell in row {
      out.push_str(&format!(
        " {} |",
        cell.replace('|', "\\|").replace('\n', " ")
      ));
    }
    out.push('\n');
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn markdown_renders_query_rows() {
    let value = serde_json::json!({
      "columns": [{"name": "id"}, {"name": "name"}],
      "rows": [{"id": 1, "name": "a"}]
    });
    let md = render_markdown(&value);
    assert!(md.contains("| id | name |"));
    assert!(md.contains("| 1 | a |"));
  }

  #[test]
  fn table_clips_multibyte_cells_without_panicking() {
    let long = "测".repeat(70);
    let value = serde_json::json!({
      "columns": [{"name": "name"}],
      "rows": [{"name": long}]
    });
    let table = render_table(&value);
    assert!(table.contains('测'));
    assert!(table.contains('…'));
  }
}
