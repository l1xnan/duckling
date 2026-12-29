use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::copy::cell_text;

pub const ROW_NUMBER_COL: &str = "#";
pub const FIELD_COL: &str = "field";
pub const MIN_COL_WIDTH: f32 = 72.0;
pub const MAX_COL_WIDTH: f32 = 640.0;
pub const MIN_ROW_NUMBER_WIDTH: f32 = 48.0;
pub const MAX_ROW_NUMBER_WIDTH: f32 = 120.0;
pub const DEFAULT_PRECISION: u8 = 4;
pub const MAX_PRECISION: u8 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinSide {
  Left,
  Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutColumn {
  pub name: String,
  pub r#type: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrderedColumn {
  pub name: String,
  pub r#type: String,
  pub pin: Option<PinSide>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionStats {
  pub count: usize,
  pub non_null: usize,
  pub numeric_count: usize,
  pub sum: Option<f64>,
  pub avg: Option<f64>,
  pub min: Option<f64>,
  pub max: Option<f64>,
}

pub fn clamp_precision(precision: u8) -> u8 {
  precision.min(MAX_PRECISION)
}

pub fn clamp_col_width(width: f32, row_number: bool) -> f32 {
  if row_number {
    width.clamp(MIN_ROW_NUMBER_WIDTH, MAX_ROW_NUMBER_WIDTH)
  } else {
    width.clamp(MIN_COL_WIDTH, MAX_COL_WIDTH)
  }
}

pub fn is_float_type(type_name: &str) -> bool {
  let t = type_name.to_ascii_lowercase();
  t.contains("float")
    || t.contains("double")
    || t.contains("real")
    || (t.contains("decimal") && !t.contains('('))
    || t == "numeric"
    || t.contains("number")
}

pub fn is_numeric_type(type_name: &str) -> bool {
  let t = type_name.to_ascii_lowercase();
  matches!(
    t.as_str(),
    "int" | "integer" | "bigint" | "float" | "double" | "decimal" | "number" | "real"
  ) || t.contains("int")
    || t.contains("float")
    || t.contains("decimal")
    || t.contains("double")
    || t.contains("real")
    || t.contains("numeric")
}

fn json_number_f64(value: &Value) -> Option<f64> {
  match value {
    Value::Number(n) => n.as_f64(),
    Value::String(s) => {
      let text = s.trim();
      if text.is_empty() {
        None
      } else {
        text.parse().ok()
      }
    }
    _ => None,
  }
}

pub fn format_grid_cell(
  value: Option<&Value>,
  type_name: &str,
  beautify: bool,
  precision: u8,
) -> String {
  let Some(value) = value else {
    return String::new();
  };
  if value.is_null() {
    return String::new();
  }
  if beautify && is_float_type(type_name) {
    if let Some(n) = json_number_f64(value) {
      if n.is_finite() {
        return format!("{:.*}", clamp_precision(precision) as usize, n);
      }
    }
  }
  cell_text(Some(value))
}

pub fn estimate_column_width(header: &str, samples: &[String]) -> f32 {
  let mut longest = header.chars().count();
  for sample in samples {
    longest = longest.max(sample.chars().count().min(42));
  }
  clamp_col_width((longest as f32) * 8.0 + 36.0, false)
}

pub fn resolved_column_width(
  name: &str,
  header: &str,
  samples: &[String],
  stored: &HashMap<String, f32>,
) -> f32 {
  if let Some(width) = stored.get(name).copied() {
    clamp_col_width(width, name == ROW_NUMBER_COL)
  } else if name == ROW_NUMBER_COL {
    56.0
  } else {
    estimate_column_width(header, samples)
  }
}

pub fn pin_column(left: &mut Vec<String>, right: &mut Vec<String>, name: &str, side: PinSide) {
  if name.is_empty() || name == ROW_NUMBER_COL || name == FIELD_COL {
    return;
  }
  left.retain(|item| item != name);
  right.retain(|item| item != name);
  match side {
    PinSide::Left => left.push(name.to_string()),
    PinSide::Right => right.insert(0, name.to_string()),
  }
}

pub fn unpin_column(left: &mut Vec<String>, right: &mut Vec<String>, name: &str) {
  left.retain(|item| item != name);
  right.retain(|item| item != name);
}

pub fn clear_pinned(left: &mut Vec<String>, right: &mut Vec<String>) {
  left.clear();
  right.clear();
}

pub fn pin_side_of(left: &[String], right: &[String], name: &str) -> Option<PinSide> {
  if left.iter().any(|item| item == name) {
    Some(PinSide::Left)
  } else if right.iter().any(|item| item == name) {
    Some(PinSide::Right)
  } else {
    None
  }
}

pub fn ordered_columns(
  columns: &[LayoutColumn],
  pinned_left: &[String],
  pinned_right: &[String],
) -> Vec<OrderedColumn> {
  let by_name: HashMap<&str, &LayoutColumn> = columns.iter().map(|c| (c.name.as_str(), c)).collect();
  let mut seen = HashMap::new();
  let mut out = Vec::new();

  for name in pinned_left {
    if let Some(col) = by_name.get(name.as_str()) {
      if seen.insert(name.as_str(), ()).is_none() {
        out.push(OrderedColumn {
          name: col.name.clone(),
          r#type: col.r#type.clone(),
          pin: Some(PinSide::Left),
        });
      }
    }
  }
  for col in columns {
    if pin_side_of(pinned_left, pinned_right, &col.name).is_none()
      && seen.insert(col.name.as_str(), ()).is_none()
    {
      out.push(OrderedColumn {
        name: col.name.clone(),
        r#type: col.r#type.clone(),
        pin: None,
      });
    }
  }
  for name in pinned_right {
    if let Some(col) = by_name.get(name.as_str()) {
      if seen.insert(name.as_str(), ()).is_none() {
        out.push(OrderedColumn {
          name: col.name.clone(),
          r#type: col.r#type.clone(),
          pin: Some(PinSide::Right),
        });
      }
    }
  }
  out
}

pub fn transpose_projection(
  field_names: &[String],
  records: &[&Map<String, Value>],
  beautify: bool,
  precision: u8,
  types: &HashMap<String, String>,
) -> (Vec<String>, Vec<Vec<String>>) {
  let mut headers = vec![FIELD_COL.to_string()];
  headers.extend((0..records.len()).map(|i| (i + 1).to_string()));
  let rows = field_names
    .iter()
    .map(|name| {
      let type_name = types.get(name).map(String::as_str).unwrap_or("");
      let mut line = vec![name.clone()];
      for record in records {
        line.push(format_grid_cell(record.get(name), type_name, beautify, precision));
      }
      line
    })
    .collect();
  (headers, rows)
}

pub fn format_record_json(record: &Map<String, Value>, columns: &[String]) -> String {
  let mut ordered = Map::new();
  for name in columns {
    ordered.insert(
      name.clone(),
      record.get(name).cloned().unwrap_or(Value::Null),
    );
  }
  for (key, value) in record {
    if !ordered.contains_key(key) {
      ordered.insert(key.clone(), value.clone());
    }
  }
  serde_json::to_string_pretty(&Value::Object(ordered)).unwrap_or_else(|_| "{}".into())
}

fn is_nullish(value: Option<&Value>) -> bool {
  match value {
    None | Some(Value::Null) => true,
    Some(Value::String(s)) if s.is_empty() => true,
    _ => false,
  }
}

fn finite_number(value: &Value) -> Option<f64> {
  let n = json_number_f64(value)?;
  n.is_finite().then_some(n)
}

pub fn selection_stats(values: &[Option<&Value>]) -> SelectionStats {
  let count = values.len();
  if count == 0 {
    return SelectionStats::default();
  }
  let mut non_null = 0usize;
  let mut nums = Vec::new();
  for value in values {
    if is_nullish(*value) {
      continue;
    }
    non_null += 1;
    if let Some(n) = value.and_then(finite_number) {
      nums.push(n);
    }
  }
  if nums.is_empty() {
    return SelectionStats {
      count,
      non_null,
      numeric_count: 0,
      sum: None,
      avg: None,
      min: None,
      max: None,
    };
  }
  let sum: f64 = nums.iter().sum();
  let min = nums.iter().copied().fold(f64::INFINITY, f64::min);
  let max = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
  SelectionStats {
    count,
    non_null,
    numeric_count: nums.len(),
    sum: Some(sum),
    avg: Some(sum / nums.len() as f64),
    min: Some(min),
    max: Some(max),
  }
}

fn format_stat_number(value: f64) -> String {
  if value.fract() == 0.0 && value.abs() < 1e15 {
    format!("{value:.0}")
  } else {
    format!("{value:.4}")
      .trim_end_matches('0')
      .trim_end_matches('.')
      .to_string()
  }
}

pub fn format_selection_stats(stats: &SelectionStats) -> String {
  if stats.count < 2 {
    return String::new();
  }
  let mut parts = vec![
    format!("{} {}", rust_i18n::t!("app.count"), stats.count),
    format!("{} {}", rust_i18n::t!("app.non_null"), stats.non_null),
  ];
  if let (Some(sum), Some(avg), Some(min), Some(max)) = (stats.sum, stats.avg, stats.min, stats.max) {
    parts.push(format!("{} {}", rust_i18n::t!("app.sum"), format_stat_number(sum)));
    parts.push(format!("{} {}", rust_i18n::t!("app.avg"), format_stat_number(avg)));
    parts.push(format!("{} {}", rust_i18n::t!("app.min"), format_stat_number(min)));
    parts.push(format!("{} {}", rust_i18n::t!("app.max"), format_stat_number(max)));
  }
  parts.join(" · ")
}

pub fn selection_for_context_click(
  anchor: Option<(usize, usize)>,
  focus: Option<(usize, usize)>,
  row_ix: usize,
  col_ix: usize,
) -> ((usize, usize), (usize, usize)) {
  if let (Some((ar, ac)), Some((fr, fc))) = (anchor, focus.or(anchor)) {
    let inside = row_ix >= ar.min(fr)
      && row_ix <= ar.max(fr)
      && col_ix >= ac.min(fc)
      && col_ix <= ac.max(fc);
    if inside {
      return ((ar, ac), (fr, fc));
    }
  }
  ((row_ix, col_ix), (row_ix, col_ix))
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  fn cols(names: &[&str]) -> Vec<LayoutColumn> {
    names
      .iter()
      .map(|name| LayoutColumn {
        name: (*name).to_string(),
        r#type: "text".into(),
      })
      .collect()
  }

  #[test]
  fn pinning_orders_left_then_unpinned_then_right() {
    let columns = cols(&["id", "name", "qty", "price", "note"]);
    let ordered = ordered_columns(&columns, &["qty".into(), "id".into()], &["note".into()]);
    let names: Vec<_> = ordered.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["qty", "id", "name", "price", "note"]);
    assert_eq!(ordered[0].pin, Some(PinSide::Left));
    assert_eq!(ordered[1].pin, Some(PinSide::Left));
    assert_eq!(ordered[2].pin, None);
    assert_eq!(ordered[4].pin, Some(PinSide::Right));
  }

  #[test]
  fn pinning_ignores_missing_and_duplicate_names() {
    let columns = cols(&["id", "name"]);
    let mut left = Vec::new();
    let mut right = Vec::new();
    pin_column(&mut left, &mut right, "name", PinSide::Left);
    pin_column(&mut left, &mut right, "name", PinSide::Right);
    pin_column(&mut left, &mut right, "missing", PinSide::Left);
    pin_column(&mut left, &mut right, ROW_NUMBER_COL, PinSide::Left);
    assert_eq!(left, vec!["missing"]);
    assert_eq!(right, vec!["name"]);
    let ordered = ordered_columns(&columns, &["ghost".into(), "id".into()], &["id".into(), "name".into()]);
    let names: Vec<_> = ordered.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["id", "name"]);
  }

  #[test]
  fn unpin_and_clear_restore_original_order() {
    let columns = cols(&["a", "b", "c"]);
    let mut left = vec!["c".into()];
    let mut right = vec!["a".into()];
    unpin_column(&mut left, &mut right, "c");
    assert_eq!(
      ordered_columns(&columns, &left, &right)
        .into_iter()
        .map(|c| c.name)
        .collect::<Vec<_>>(),
      vec!["b", "c", "a"]
    );
    clear_pinned(&mut left, &mut right);
    assert_eq!(
      ordered_columns(&columns, &left, &right)
        .into_iter()
        .map(|c| c.name)
        .collect::<Vec<_>>(),
      vec!["a", "b", "c"]
    );
  }

  #[test]
  fn stored_widths_are_clamped_and_override_estimates() {
    let mut stored = HashMap::new();
    stored.insert("name".into(), 12.0);
    stored.insert("note".into(), 900.0);
    stored.insert(ROW_NUMBER_COL.into(), 10.0);
    assert_eq!(resolved_column_width("name", "name", &[], &stored), MIN_COL_WIDTH);
    assert_eq!(resolved_column_width("note", "note", &[], &stored), MAX_COL_WIDTH);
    assert_eq!(
      resolved_column_width(ROW_NUMBER_COL, ROW_NUMBER_COL, &[], &stored),
      MIN_ROW_NUMBER_WIDTH
    );
    let estimated = resolved_column_width("qty", "qty", &["12345".into()], &HashMap::new());
    assert!(estimated >= MIN_COL_WIDTH && estimated <= MAX_COL_WIDTH);
  }

  #[test]
  fn float_precision_formats_display_without_changing_raw_text() {
    let value = json!(1.23456);
    assert_eq!(format_grid_cell(Some(&value), "DOUBLE", true, 2), "1.23");
    assert_eq!(format_grid_cell(Some(&value), "float", true, 4), "1.2346");
    assert_eq!(format_grid_cell(Some(&value), "DOUBLE", false, 2), "1.23456");
    assert_eq!(format_grid_cell(Some(&value), "INTEGER", true, 2), "1.23456");
    assert_eq!(cell_text(Some(&value)), "1.23456");
    assert_eq!(format_grid_cell(Some(&json!("3.1")), "real", true, 3), "3.100");
    assert_eq!(format_grid_cell(Some(&Value::Null), "float", true, 2), "");
    assert_eq!(format_grid_cell(Some(&json!("NaN")), "float", true, 2), "NaN");
  }

  #[test]
  fn transpose_projection_makes_one_row_per_field() {
    let mut r0 = Map::new();
    r0.insert("id".into(), json!(1));
    r0.insert("price".into(), json!(1.5));
    let mut r1 = Map::new();
    r1.insert("id".into(), json!(2));
    r1.insert("price".into(), json!(2.25));
    let records = vec![&r0, &r1];
    let mut types = HashMap::new();
    types.insert("price".into(), "double".into());
    types.insert("id".into(), "int".into());
    let (headers, rows) = transpose_projection(
      &["id".into(), "price".into()],
      &records,
      true,
      2,
      &types,
    );
    assert_eq!(headers, vec!["field", "1", "2"]);
    assert_eq!(rows[0], vec!["id", "1", "2"]);
    assert_eq!(rows[1], vec!["price", "1.50", "2.25"]);
  }

  #[test]
  fn record_json_keeps_column_order_and_nulls() {
    let mut record = Map::new();
    record.insert("b".into(), json!(2));
    record.insert("a".into(), json!("x"));
    record.insert("extra".into(), json!(true));
    let json = format_record_json(&record, &["a".into(), "b".into(), "missing".into()]);
    let parsed: Value = serde_json::from_str(&json).unwrap();
    let keys: Vec<_> = parsed.as_object().unwrap().keys().cloned().collect();
    assert_eq!(keys, vec!["a", "b", "missing", "extra"]);
    assert_eq!(parsed["missing"], Value::Null);
    assert!(json.contains('\n'));
    assert!(json.contains("  \"a\""));
  }

  #[test]
  fn selection_stats_empty_nulls_mixed_and_non_finite() {
    let empty = selection_stats(&[]);
    assert_eq!(empty, SelectionStats::default());
    assert_eq!(format_selection_stats(&empty), "");

    let single = selection_stats(&[Some(&json!(1))]);
    assert_eq!(single.count, 1);
    assert_eq!(format_selection_stats(&single), "");

    let values = [
      Some(&json!(2)),
      Some(&Value::Null),
      Some(&json!("4")),
      Some(&json!("tea")),
      Some(&json!("")),
      None,
    ];
    let stats = selection_stats(&values);
    assert_eq!(stats.count, 6);
    assert_eq!(stats.non_null, 3);
    assert_eq!(stats.numeric_count, 2);
    assert_eq!(stats.sum, Some(6.0));
    assert_eq!(stats.avg, Some(3.0));
    assert_eq!(stats.min, Some(2.0));
    assert_eq!(stats.max, Some(4.0));

    let nan = json!("NaN");
    let inf = json!("inf");
    let edge = selection_stats(&[Some(&nan), Some(&inf), Some(&json!(5))]);
    assert_eq!(edge.non_null, 3);
    assert_eq!(edge.numeric_count, 1);
    assert_eq!(edge.sum, Some(5.0));
    assert_eq!(edge.min, Some(5.0));
    assert_eq!(edge.max, Some(5.0));

    let no_nums = selection_stats(&[Some(&json!("a")), Some(&json!("b"))]);
    assert_eq!(no_nums.count, 2);
    assert_eq!(no_nums.non_null, 2);
    assert!(no_nums.sum.is_none());
    let label = format_selection_stats(&no_nums);
    assert!(label.contains('2'));
    assert!(!label.to_lowercase().contains("sum"));
  }

  #[test]
  fn context_click_keeps_an_existing_range() {
    assert_eq!(
      selection_for_context_click(Some((0, 1)), Some((1, 2)), 1, 1),
      ((0, 1), (1, 2))
    );
  }

  #[test]
  fn context_click_outside_range_selects_that_cell() {
    assert_eq!(
      selection_for_context_click(Some((0, 1)), Some((0, 1)), 1, 2),
      ((1, 2), (1, 2))
    );
    assert_eq!(
      selection_for_context_click(None, None, 0, 1),
      ((0, 1), (0, 1))
    );
  }
}
