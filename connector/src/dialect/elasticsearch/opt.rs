//! Elasticsearch search, paging, and mapping helpers.

use serde_json::{json, Value};

pub const SEARCH_PAGE: usize = 100;
pub const DEEP_PAGE_THRESHOLD: usize = 10_000;

pub fn is_hidden_index(name: &str) -> bool {
  name.starts_with('.')
}

pub fn search_path(index: &str) -> String {
  format!("/{index}/_search")
}

pub fn count_path(index: &str) -> String {
  format!("/{index}/_count")
}

pub fn mapping_path(index: &str) -> String {
  format!("/{index}/_mapping")
}

pub fn apply_page(body: &mut Value, limit: usize, offset: usize) {
  if let Some(obj) = body.as_object_mut() {
    obj.entry("from").or_insert(json!(offset));
    obj
      .entry("size")
      .or_insert(json!(if limit == 0 { SEARCH_PAGE } else { limit }));
    obj.entry("track_total_hits").or_insert(json!(true));
  }
}

pub fn needs_search_after(limit: usize, offset: usize) -> bool {
  offset + limit.max(1) > DEEP_PAGE_THRESHOLD
}

pub fn search_after_body(body: &Value, size: usize, cursor: Option<&Value>) -> Value {
  let mut payload = body.clone();
  if let Some(obj) = payload.as_object_mut() {
    obj.insert("size".into(), json!(size.max(SEARCH_PAGE)));
    obj.insert("track_total_hits".into(), json!(true));
    obj.insert("sort".into(), json!(["_doc"]));
    obj.remove("from");
    if let Some(cursor) = cursor {
      obj.insert("search_after".into(), cursor.clone());
    }
  }
  payload
}

pub fn source_projection(fields: &[&str]) -> Value {
  json!(fields)
}

pub fn query_string(clause: &str) -> Value {
  json!({ "query_string": { "query": clause } })
}

pub fn cat_indices_path() -> &'static str {
  "/_cat/indices?format=json&h=index,docs.count,store.size,health,status"
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn es_round_01_hides_dot_indices() {
    assert!(is_hidden_index(".security"));
    assert!(!is_hidden_index("logs"));
  }

  #[test]
  fn es_round_02_search_path() {
    assert_eq!(search_path("logs"), "/logs/_search");
  }

  #[test]
  fn es_round_03_count_path() {
    assert_eq!(count_path("logs"), "/logs/_count");
  }

  #[test]
  fn es_round_04_track_total_hits() {
    let mut body = json!({ "query": { "match_all": {} } });
    apply_page(&mut body, 10, 5);
    assert_eq!(body["track_total_hits"], json!(true));
    assert_eq!(body["from"], json!(5));
    assert_eq!(body["size"], json!(10));
  }

  #[test]
  fn es_round_05_deep_page_threshold() {
    assert!(needs_search_after(10, 10_000));
    assert!(!needs_search_after(10, 0));
  }

  #[test]
  fn es_round_06_search_after_drops_from() {
    let body = search_after_body(&json!({ "from": 20 }), 50, Some(&json!([1])));
    assert!(body.get("from").is_none());
    assert_eq!(body["search_after"], json!([1]));
  }

  #[test]
  fn es_round_07_source_projection() {
    assert_eq!(source_projection(&["title"]), json!(["title"]));
  }

  #[test]
  fn es_round_08_query_string() {
    assert_eq!(
      query_string("status:ok")["query_string"]["query"],
      json!("status:ok")
    );
  }

  #[test]
  fn es_round_09_mapping_path() {
    assert_eq!(mapping_path("logs"), "/logs/_mapping");
  }

  #[test]
  fn es_round_10_cat_indices() {
    assert!(cat_indices_path().contains("_cat/indices"));
    assert_eq!(SEARCH_PAGE, 100);
  }
}
