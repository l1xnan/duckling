use std::fs;

use serde_json::{Value, json};

use crate::app_connections::app_data_dir;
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
  let path = app_data_dir().join("workspace.json");
  if !path.exists() {
    return Ok(json!({ "runs": [], "bookmarks": [] }));
  }
  let raw = fs::read_to_string(path)?;
  let parsed: Value = serde_json::from_str(&raw)?;
  if let Some(state) = parsed.get("state") {
    return Ok(state.clone());
  }
  Ok(parsed)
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
}
