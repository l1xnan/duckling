use std::collections::BTreeMap;

use serde_json::Value;

use crate::preview::{grid_to_raw_arrow_data, LogicalKind, PreviewCell, PreviewColumn, PreviewGrid};
use crate::utils::RawArrowData;

pub fn json_to_cell(value: &Value) -> PreviewCell {
  match value {
    Value::Null => PreviewCell::Null,
    Value::Bool(v) => PreviewCell::Bool(*v),
    Value::Number(n) => {
      if let Some(i) = n.as_i64() {
        PreviewCell::Int(i)
      } else if let Some(u) = n.as_u64() {
        if u <= i64::MAX as u64 {
          PreviewCell::Int(u as i64)
        } else {
          PreviewCell::Text(u.to_string())
        }
      } else if let Some(f) = n.as_f64() {
        PreviewCell::Float(f)
      } else {
        PreviewCell::Text(n.to_string())
      }
    }
    Value::String(s) => PreviewCell::Text(s.clone()),
    other => PreviewCell::Text(other.to_string()),
  }
}

pub fn flatten_json(prefix: &str, value: &Value, out: &mut BTreeMap<String, Value>) {
  match value {
    Value::Object(map) => {
      if map.is_empty() && !prefix.is_empty() {
        out.insert(prefix.to_string(), value.clone());
        return;
      }
      for (key, child) in map {
        let next = if prefix.is_empty() {
          key.clone()
        } else {
          format!("{prefix}.{key}")
        };
        flatten_json(&next, child, out);
      }
    }
    _ => {
      if prefix.is_empty() {
        out.insert("value".to_string(), value.clone());
      } else {
        out.insert(prefix.to_string(), value.clone());
      }
    }
  }
}

pub fn maps_to_raw(
  rows: &[BTreeMap<String, Value>],
  sql: Option<String>,
  total: Option<usize>,
) -> anyhow::Result<RawArrowData> {
  let mut names: Vec<String> = Vec::new();
  for row in rows {
    for key in row.keys() {
      if !names.iter().any(|n| n == key) {
        names.push(key.clone());
      }
    }
  }
  if names.is_empty() {
    names.push("value".to_string());
  }

  let mut columns: Vec<PreviewColumn> = names
    .iter()
    .map(|name| PreviewColumn::new(name.clone(), "json", LogicalKind::Unknown))
    .collect();

  for row in rows {
    for (i, name) in names.iter().enumerate() {
      let cell = row
        .get(name)
        .map(json_to_cell)
        .unwrap_or(PreviewCell::Null);
      columns[i].push(cell);
    }
  }

  let mut grid = PreviewGrid {
    columns,
    sql: sql.clone(),
    total,
  };
  if let Some(sql) = sql {
    grid = grid.with_sql(sql);
  }
  if let Some(total) = total {
    grid = grid.with_total(total);
  }
  grid_to_raw_arrow_data(grid)
}

pub fn columns_to_raw(
  names: &[String],
  native_types: &[String],
  rows: &[Vec<PreviewCell>],
  sql: Option<String>,
  total: Option<usize>,
) -> anyhow::Result<RawArrowData> {
  let mut columns: Vec<PreviewColumn> = names
    .iter()
    .enumerate()
    .map(|(i, name)| {
      PreviewColumn::new(
        name.clone(),
        native_types
          .get(i)
          .cloned()
          .unwrap_or_else(|| "text".to_string()),
        LogicalKind::Unknown,
      )
    })
    .collect();
  for row in rows {
    for (i, cell) in row.iter().enumerate() {
      if let Some(col) = columns.get_mut(i) {
        col.push(cell.clone());
      }
    }
  }
  let mut grid = PreviewGrid {
    columns,
    sql: sql.clone(),
    total,
  };
  if let Some(sql) = sql {
    grid = grid.with_sql(sql);
  }
  if let Some(total) = total {
    grid = grid.with_total(total);
  }
  grid_to_raw_arrow_data(grid)
}

pub fn sql_literal(value: &str) -> String {
  format!("'{}'", value.replace('\'', "''"))
}

pub fn split_table_ref(table: &str) -> (Option<String>, String) {
  let parts: Vec<&str> = table
    .split('.')
    .map(str::trim)
    .filter(|p| !p.is_empty())
    .collect();
  match parts.as_slice() {
    [] => (None, table.to_string()),
    [one] => (None, (*one).to_string()),
    [schema, name] => (Some((*schema).to_string()), (*name).to_string()),
    many => (
      Some(many[many.len() - 2].to_string()),
      many[many.len() - 1].to_string(),
    ),
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn flatten_nested_document() {
    let mut out = BTreeMap::new();
    flatten_json(
      "",
      &json!({"_id": 1, "user": {"name": "ada", "age": 3}, "tags": ["a"]}),
      &mut out,
    );
    assert_eq!(out.get("_id"), Some(&json!(1)));
    assert_eq!(out.get("user.name"), Some(&json!("ada")));
    assert_eq!(out.get("user.age"), Some(&json!(3)));
    assert!(out.get("tags").unwrap().is_array());
  }

  #[test]
  fn maps_to_grid_unions_sparse_keys() {
    let mut a = BTreeMap::new();
    a.insert("id".into(), json!(1));
    let mut b = BTreeMap::new();
    b.insert("id".into(), json!(2));
    b.insert("name".into(), json!("b"));
    let raw = maps_to_raw(&[a, b], Some("q".into()), Some(2)).unwrap();
    assert_eq!(raw.batch.num_rows(), 2);
    assert_eq!(raw.batch.num_columns(), 2);
    assert_eq!(raw.total, 2);
  }
}
