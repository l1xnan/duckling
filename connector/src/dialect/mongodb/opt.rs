//! MongoDB browse and query optimizations.

use mongodb::bson::{doc, Bson, Document};
use serde_json::Value;

pub const SAMPLE_DOCS: i64 = 50;
pub const FIND_BATCH: u32 = 256;
pub const MAX_TIME_MS: u64 = 30_000;

pub fn is_hidden_database(name: &str) -> bool {
  matches!(name, "admin" | "local" | "config")
}

pub fn flatten_key(prefix: &str, key: &str) -> String {
  if prefix.is_empty() {
    key.to_string()
  } else {
    format!("{prefix}.{key}")
  }
}

pub fn projection_from_select(select_part: &str) -> Option<Document> {
  if select_part.trim() == "*" {
    return None;
  }
  let mut doc = Document::new();
  for col in select_part.split(',') {
    let name = col
      .trim()
      .trim_matches(|c| c == '`' || c == '"')
      .split_whitespace()
      .next()
      .unwrap_or("");
    if !name.is_empty() && !name.eq_ignore_ascii_case("count(*)") {
      doc.insert(name, 1);
    }
  }
  if doc.is_empty() {
    None
  } else {
    Some(doc)
  }
}

pub fn object_id_hex(bytes_hex: &str) -> String {
  bytes_hex.to_ascii_lowercase()
}

pub fn estimated_count_allowed(filter: &Document) -> bool {
  filter.is_empty()
}

pub fn find_options(limit: i64, skip: u64) -> (u32, Option<i64>, u64, u64) {
  (FIND_BATCH, if limit > 0 { Some(limit) } else { None }, skip, MAX_TIME_MS)
}

pub fn count_only(select_part: &str) -> bool {
  let lower = select_part.to_ascii_lowercase();
  lower == "count(*)" || lower.starts_with("count(")
}

pub fn default_sort_id() -> Document {
  doc! { "_id": 1 }
}

pub fn json_type_name(value: &Value) -> &'static str {
  match value {
    Value::Null => "null",
    Value::Bool(_) => "bool",
    Value::Number(_) => "number",
    Value::String(_) => "string",
    Value::Array(_) => "array",
    Value::Object(_) => "object",
  }
}

pub fn bson_preview(value: &Bson) -> String {
  match value {
    Bson::ObjectId(id) => id.to_hex(),
    other => other.to_string(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn mongo_round_01_hides_system_databases() {
    assert!(is_hidden_database("admin"));
    assert!(!is_hidden_database("shop"));
  }

  #[test]
  fn mongo_round_02_flattens_nested_keys() {
    assert_eq!(flatten_key("user", "name"), "user.name");
  }

  #[test]
  fn mongo_round_03_projection_pushdown() {
    let proj = projection_from_select("name, age").unwrap();
    assert!(proj.contains_key("name"));
    assert!(projection_from_select("*").is_none());
  }

  #[test]
  fn mongo_round_04_find_batch_size() {
    assert_eq!(FIND_BATCH, 256);
  }

  #[test]
  fn mongo_round_05_estimated_count_for_empty_filter() {
    assert!(estimated_count_allowed(&Document::new()));
    assert!(!estimated_count_allowed(&doc! { "id": 1 }));
  }

  #[test]
  fn mongo_round_06_sample_docs() {
    assert_eq!(SAMPLE_DOCS, 50);
  }

  #[test]
  fn mongo_round_07_skip_limit_and_maxtime() {
    let (batch, limit, skip, max_ms) = find_options(10, 5);
    assert_eq!(batch, 256);
    assert_eq!(limit, Some(10));
    assert_eq!(skip, 5);
    assert_eq!(max_ms, 30_000);
  }

  #[test]
  fn mongo_round_08_count_only_select() {
    assert!(count_only("COUNT(*)"));
  }

  #[test]
  fn mongo_round_09_object_id_hex() {
    assert_eq!(object_id_hex("AABB"), "aabb");
    assert_eq!(bson_preview(&Bson::Int32(1)), "1");
  }

  #[test]
  fn mongo_round_10_default_sort_and_types() {
    assert!(default_sort_id().contains_key("_id"));
    assert_eq!(json_type_name(&json!([1])), "array");
  }
}
