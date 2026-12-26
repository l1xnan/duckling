use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::app_data::{app_data_dir, candidate_dirs};
use crate::redact::redact_text;

pub fn query_history(connection: Option<&str>, limit: usize) -> anyhow::Result<Value> {
  let state = load_workspace_state()?;
  let mut runs = state
    .get("runs")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();
  if let Some(connection) = connection.filter(|value| !value.is_empty()) {
    runs.retain(|item| {
      item
        .get("dbId")
        .and_then(|v| v.as_str())
        .is_some_and(|id| id == connection)
        || item
          .get("displayName")
          .and_then(|v| v.as_str())
          .is_some_and(|name| name == connection)
    });
  }
  runs.truncate(limit.max(1));
  let items: Vec<Value> = runs.into_iter().map(public_run).collect();
  Ok(json!({ "runs": items }))
}

pub fn saved_queries(connection: Option<&str>) -> anyhow::Result<Value> {
  let state = load_workspace_state()?;
  let mut bookmarks = state
    .get("bookmarks")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();
  if let Some(connection) = connection.filter(|value| !value.is_empty()) {
    bookmarks.retain(|item| {
      item
        .get("dbId")
        .and_then(|v| v.as_str())
        .is_some_and(|id| id == connection)
    });
  }
  let items: Vec<Value> = bookmarks.into_iter().map(public_bookmark).collect();
  Ok(json!({ "bookmarks": items }))
}

fn load_workspace_state() -> anyhow::Result<Value> {
  let path = workspace_path();
  if !path.exists() {
    return Ok(json!({ "runs": [], "bookmarks": [] }));
  }
  let raw = fs::read_to_string(path)?;
  parse_workspace_state(&raw)
}

pub fn parse_workspace_state(raw: &str) -> anyhow::Result<Value> {
  let parsed: Value = serde_json::from_str(raw)?;
  if let Some(state) = parsed.get("state") {
    return Ok(normalize_workspace_state(state.clone()));
  }
  if let Some(inner) = parsed.get("workspace") {
    if let Some(state) = inner.get("state") {
      return Ok(normalize_workspace_state(state.clone()));
    }
    return Ok(normalize_workspace_state(inner.clone()));
  }
  Ok(normalize_workspace_state(parsed))
}

fn workspace_path() -> PathBuf {
  let primary = app_data_dir().join("workspace.json");
  if primary.exists() {
    return primary;
  }
  for resolved in candidate_dirs() {
    let path = resolved.dir.join("workspace.json");
    if path.exists() {
      return path;
    }
  }
  primary
}

fn normalize_workspace_state(state: Value) -> Value {
  let runs = state
    .get("runs")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default()
    .into_iter()
    .map(normalize_run)
    .collect::<Vec<_>>();
  let bookmarks = state
    .get("bookmarks")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default()
    .into_iter()
    .map(normalize_bookmark)
    .collect::<Vec<_>>();
  json!({ "runs": runs, "bookmarks": bookmarks })
}

fn normalize_run(item: Value) -> Value {
  json!({
    "id": item.get("id"),
    "dbId": item.get("dbId").cloned().or_else(|| item.get("connection_id").cloned()),
    "schema": item.get("schema"),
    "stmt": item.get("stmt").cloned().or_else(|| item.get("sql").cloned()),
    "sql": item.get("sql").cloned().or_else(|| item.get("stmt").cloned()),
    "createdAt": item.get("createdAt").cloned().or_else(|| item.get("at").cloned()),
    "elapsed": item.get("elapsed").cloned().or_else(|| item.get("elapsed_ms").cloned()),
    "total": item.get("total"),
    "displayName": item.get("displayName"),
  })
}

fn normalize_bookmark(item: Value) -> Value {
  json!({
    "id": item.get("id"),
    "dbId": item.get("dbId").cloned().or_else(|| item.get("connection_id").cloned()),
    "title": item.get("title"),
    "note": item.get("note"),
    "stmt": item.get("stmt").cloned().or_else(|| item.get("sql").cloned()),
    "createdAt": item.get("createdAt"),
  })
}

fn public_run(item: Value) -> Value {
  json!({
    "id": item.get("id"),
    "dbId": item.get("dbId"),
    "schema": item.get("schema"),
    "stmt": item.get("stmt").and_then(|v| v.as_str()).map(redact_text),
    "sql": item.get("sql").and_then(|v| v.as_str()).map(redact_text),
    "createdAt": item.get("createdAt"),
    "elapsed": item.get("elapsed"),
    "total": item.get("total"),
    "displayName": item.get("displayName"),
  })
}

fn public_bookmark(item: Value) -> Value {
  json!({
    "id": item.get("id"),
    "dbId": item.get("dbId"),
    "title": item.get("title"),
    "note": item.get("note"),
    "stmt": item.get("stmt").and_then(|v| v.as_str()).map(redact_text),
    "createdAt": item.get("createdAt"),
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::Mutex;

  static ENV_LOCK: Mutex<()> = Mutex::new(());

  #[test]
  fn reads_runs_and_bookmarks_from_workspace_json() {
    let _guard = ENV_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!(
      "duckling_workspace_{}_{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
      dir.join("workspace.json"),
      r#"{
        "state": {
          "runs": [
            {"id":"r1","dbId":"conn_demo","stmt":"SELECT 1","displayName":"Demo DB"},
            {"id":"r2","dbId":"other","stmt":"SELECT 2"}
          ],
          "bookmarks": [
            {"id":"b1","dbId":"conn_demo","title":"Recent","stmt":"SELECT name FROM items","note":"demo"}
          ]
        },
        "version": 0
      }"#,
    )
    .unwrap();
    unsafe { std::env::set_var("DUCKLING_APP_DATA", &dir) };
    let history = query_history(Some("conn_demo"), 10).unwrap();
    assert_eq!(history["runs"].as_array().unwrap().len(), 1);
    assert_eq!(history["runs"][0]["id"], "r1");
    let saved = saved_queries(Some("conn_demo")).unwrap();
    assert_eq!(saved["bookmarks"][0]["title"], "Recent");
    unsafe { std::env::remove_var("DUCKLING_APP_DATA") };
    let _ = std::fs::remove_dir_all(dir);
  }

  #[test]
  fn reads_gpui_workspace_runs_and_bookmarks() {
    let state = parse_workspace_state(
      r#"{
        "runs": [
          {"id":"r1","connection_id":"conn_demo","sql":"SELECT 1","at": 10, "elapsed_ms": 4, "ok": true},
          {"id":"r2","connection_id":"other","sql":"SELECT 2","at": 11, "ok": true}
        ],
        "bookmarks": [
          {"id":"b1","connection_id":"conn_demo","title":"Recent","sql":"SELECT name FROM items"}
        ]
      }"#,
    )
    .unwrap();
    assert_eq!(state["runs"].as_array().unwrap().len(), 2);
    assert_eq!(state["runs"][0]["dbId"], "conn_demo");
    assert_eq!(state["runs"][0]["sql"], "SELECT 1");
    assert_eq!(state["bookmarks"][0]["stmt"], "SELECT name FROM items");
    assert_eq!(state["bookmarks"][0]["dbId"], "conn_demo");
  }
}
