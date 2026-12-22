use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

fn bin() -> &'static str {
  env!("CARGO_BIN_EXE_duckling-cli")
}

fn dk_bin() -> &'static str {
  env!("CARGO_BIN_EXE_dk")
}

fn temp_db() -> std::path::PathBuf {
  let path = std::env::temp_dir().join(format!(
    "duckling_cli_{}_{}.db",
    std::process::id(),
    std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  let conn = rusqlite::Connection::open(&path).unwrap();
  conn
    .execute(
      "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT, score REAL, password TEXT)",
      [],
    )
    .unwrap();
  conn
    .execute(
      "INSERT INTO items (id, name, score, password) VALUES (1, 'alpha', 1.5, 'hidden'), (2, 'beta', 2.5, 'hidden')",
      [],
    )
    .unwrap();
  path
}

fn run(args: &[&str]) -> (i32, String, String) {
  let output = Command::new(bin())
    .args(args)
    .output()
    .expect("run duckling-cli");
  (
    output.status.code().unwrap_or(1),
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
  )
}

#[test]
fn dk_alias_runs_cli_without_opening_gui() {
  let output = Command::new(dk_bin())
    .arg("version")
    .output()
    .expect("run dk");
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(stdout.contains("duckling") || stdout.contains("version"));

  let help = Command::new(dk_bin())
    .output()
    .expect("run dk with no args");
  assert!(!help.status.success());
  let help_text = format!(
    "{}{}",
    String::from_utf8_lossy(&help.stdout),
    String::from_utf8_lossy(&help.stderr)
  );
  assert!(help_text.contains("Usage:") || help_text.contains("dk"));
}

#[test]
fn query_sqlite_json() {
  let db = temp_db();
  let (code, stdout, stderr) = run(&[
    "--json",
    "--dialect",
    "sqlite",
    "--path",
    db.to_str().unwrap(),
    "query",
    "SELECT id, name FROM items ORDER BY id",
  ]);
  assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
  let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
  assert_eq!(v["row_count"], 2);
  assert_eq!(v["rows"][0]["name"], "alpha");
  let _ = std::fs::remove_file(db);
}

#[test]
fn dry_run_keeps_original_create_table_sql() {
  let db = temp_db();
  let sql = "CREATE TABLE extra (id INTEGER, name VARCHAR)";
  let (code, stdout, stderr) = run(&[
    "--json",
    "--dry-run",
    "--dialect",
    "sqlite",
    "--path",
    db.to_str().unwrap(),
    "query",
    sql,
  ]);
  assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
  let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
  assert_eq!(v["statements"][0], sql);
  let _ = std::fs::remove_file(db);
}

#[test]
fn read_only_blocks_writes() {
  let db = temp_db();
  let (code, _stdout, stderr) = run(&[
    "--json",
    "--read-only",
    "--dialect",
    "sqlite",
    "--path",
    db.to_str().unwrap(),
    "query",
    "DELETE FROM items",
  ]);
  assert_ne!(code, 0);
  assert!(stderr.contains("read-only") || stderr.contains("blocked"));
  let _ = std::fs::remove_file(db);
}

#[test]
fn read_only_blocks_mutating_pragma_and_stacked_browse() {
  let db = temp_db();
  let path = db.to_str().unwrap();
  let (code, _stdout, stderr) = run(&[
    "--json",
    "--read-only",
    "--dialect",
    "sqlite",
    "--path",
    path,
    "query",
    "PRAGMA user_version = 7",
  ]);
  assert_ne!(code, 0, "stderr={stderr}");
  assert!(stderr.contains("read-only") || stderr.contains("blocked"));

  let conn = rusqlite::Connection::open(&db).unwrap();
  let version: i64 = conn
    .query_row("PRAGMA user_version", [], |row| row.get(0))
    .unwrap();
  assert_eq!(version, 0);

  let (code, _stdout, stderr) = run(&[
    "--json",
    "--read-only",
    "--dialect",
    "sqlite",
    "--path",
    path,
    "browse",
    "--table",
    "items",
    "--where",
    "1=1; DELETE FROM items",
  ]);
  assert_ne!(code, 0, "stderr={stderr}");
  let count: i64 = conn
    .query_row("SELECT COUNT(*) FROM items", [], |row| row.get(0))
    .unwrap();
  assert_eq!(count, 2);
  let _ = std::fs::remove_file(db);
}

#[test]
fn table_format_handles_multibyte_cells() {
  let db = temp_db();
  let long = "测".repeat(70);
  let sql = format!("SELECT '{long}' AS name");
  let (code, stdout, stderr) = run(&[
    "--format",
    "table",
    "--dialect",
    "sqlite",
    "--path",
    db.to_str().unwrap(),
    "query",
    &sql,
  ]);
  assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
  assert!(stdout.contains('测'));
  let _ = std::fs::remove_file(db);
}

#[test]
fn describe_and_profile_column() {
  let db = temp_db();
  let path = db.to_str().unwrap();
  let (code, stdout, stderr) = run(&[
    "--json",
    "--dialect",
    "sqlite",
    "--path",
    path,
    "describe",
    "--table",
    "items",
  ]);
  assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
  let (code, stdout, stderr) = run(&[
    "--json",
    "--dialect",
    "sqlite",
    "--path",
    path,
    "profile-column",
    "--table",
    "items",
    "--column",
    "score",
  ]);
  assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
  let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
  assert!(v["stats"]["rows"].as_array().unwrap().len() >= 1);
  let _ = std::fs::remove_file(db);
}

#[test]
fn browse_reports_next_offset() {
  let db = temp_db();
  let (code, stdout, stderr) = run(&[
    "--json",
    "--dialect",
    "sqlite",
    "--path",
    db.to_str().unwrap(),
    "browse",
    "--table",
    "items",
    "--limit",
    "1",
  ]);
  assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
  let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
  assert_eq!(v["row_count"], 1);
  assert_eq!(v["next_offset"], 1);
  let _ = std::fs::remove_file(db);
}

#[test]
fn folder_tables_lists_csv_files() {
  let dir = std::env::temp_dir().join(format!("duckling_cli_folder_{}", std::process::id()));
  let _ = std::fs::create_dir_all(&dir);
  std::fs::write(dir.join("demo.csv"), "a,b\n1,2\n").unwrap();
  let (code, stdout, stderr) = run(&[
    "--json",
    "--dialect",
    "folder",
    "--path",
    dir.to_str().unwrap(),
    "tables",
  ]);
  assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
  let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
  let names: Vec<&str> = v["tables"]
    .as_array()
    .unwrap()
    .iter()
    .map(|t| t["name"].as_str().unwrap())
    .collect();
  assert!(names.contains(&"demo.csv"), "tables={v}");
  let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mcp_initialize_list_and_query() {
  let db = temp_db();
  let mut child = Command::new(bin())
    .args(["--dialect", "sqlite", "--path", db.to_str().unwrap(), "mcp"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();

  let mut stdin = child.stdin.take().unwrap();
  let stdout = child.stdout.take().unwrap();
  let mut reader = BufReader::new(stdout);

  fn send(stdin: &mut impl Write, body: &str) {
    stdin.write_all(body.as_bytes()).unwrap();
    stdin.write_all(b"\n").unwrap();
    stdin.flush().unwrap();
  }

  fn recv(reader: &mut BufReader<impl Read>) -> serde_json::Value {
    loop {
      let mut line = String::new();
      reader.read_line(&mut line).unwrap();
      let value: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
      if value.get("id").is_some() {
        return value;
      }
    }
  }

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
  );
  let init = recv(&mut reader);
  assert_eq!(init["result"]["serverInfo"]["name"], "duckling");

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
  );

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
  );
  let tools = recv(&mut reader);
  let names: Vec<String> = tools["result"]["tools"]
    .as_array()
    .unwrap()
    .iter()
    .map(|t| t["name"].as_str().unwrap().to_string())
    .collect();
  assert!(names.contains(&"duckling_query".to_string()));
  assert!(names.contains(&"duckling_list_tables".to_string()));

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"duckling_query","arguments":{"sql":"SELECT name FROM items ORDER BY id","limit":10}}}"#,
  );
  let query = recv(&mut reader);
  assert_eq!(query["result"]["isError"], false);
  let structured = &query["result"]["structuredContent"]["data"];
  assert_eq!(structured["rows"][0]["name"], "alpha");

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"duckling_query","arguments":{"sql":"DELETE FROM items"}}}"#,
  );
  let blocked = recv(&mut reader);
  assert_eq!(blocked["result"]["isError"], true);

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"duckling_query","arguments":{"sql":"DELETE FROM items","read_only":false}}}"#,
  );
  let still_blocked = recv(&mut reader);
  assert_eq!(still_blocked["result"]["isError"], true);

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"duckling_query","arguments":{"sql":"SELECT COUNT(*) AS n FROM items"}}}"#,
  );
  let remaining = recv(&mut reader);
  assert_eq!(remaining["result"]["isError"], false);
  assert_eq!(
    remaining["result"]["structuredContent"]["data"]["rows"][0]["n"],
    2
  );

  drop(stdin);
  let _ = child.kill();
  let _ = child.wait();
  let _ = std::fs::remove_file(db);
}

fn write_app_connection(app_data: &std::path::Path, db: &std::path::Path) {
  std::fs::create_dir_all(app_data).unwrap();
  let store = serde_json::json!({
    "connections": {
      "state": {
        "dbList": [{
          "id": "conn_demo",
          "dialect": "sqlite",
          "displayName": "Demo DB",
          "config": { "dialect": "sqlite", "path": db }
        }]
      },
      "version": 0
    }
  });
  std::fs::write(app_data.join("connections.json"), store.to_string()).unwrap();
}

#[test]
fn saved_app_connection_works_without_path_flags() {
  let db = temp_db();
  let app_data = std::env::temp_dir().join(format!(
    "duckling_app_data_{}_{}",
    std::process::id(),
    std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  write_app_connection(&app_data, &db);

  let output = Command::new(bin())
    .env("DUCKLING_APP_DATA", &app_data)
    .args(["--json", "connections"])
    .output()
    .unwrap();
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(listed["connections"][0]["id"], "conn_demo");
  assert_eq!(listed["connections"][0]["name"], "Demo DB");

  let output = Command::new(bin())
    .env("DUCKLING_APP_DATA", &app_data)
    .args([
      "--json",
      "--connection",
      "Demo DB",
      "query",
      "SELECT name FROM items ORDER BY id",
    ])
    .output()
    .unwrap();
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  let queried: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(queried["rows"][0]["name"], "alpha");

  let _ = std::fs::remove_file(db);
  let _ = std::fs::remove_dir_all(app_data);
}

#[test]
fn mcp_lists_and_queries_saved_connections_without_startup_db() {
  let db = temp_db();
  let app_data = std::env::temp_dir().join(format!(
    "duckling_mcp_app_{}_{}",
    std::process::id(),
    std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  write_app_connection(&app_data, &db);

  let mut child = Command::new(bin())
    .env("DUCKLING_APP_DATA", &app_data)
    .args(["mcp"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();

  let mut stdin = child.stdin.take().unwrap();
  let stdout = child.stdout.take().unwrap();
  let mut reader = BufReader::new(stdout);

  fn send(stdin: &mut impl Write, body: &str) {
    stdin.write_all(body.as_bytes()).unwrap();
    stdin.write_all(b"\n").unwrap();
    stdin.flush().unwrap();
  }

  fn recv(reader: &mut BufReader<impl Read>) -> serde_json::Value {
    loop {
      let mut line = String::new();
      reader.read_line(&mut line).unwrap();
      let value: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
      if value.get("id").is_some() {
        return value;
      }
    }
  }

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
  );
  let _ = recv(&mut reader);

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
  );

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"duckling_list_connections","arguments":{}}}"#,
  );
  let listed = recv(&mut reader);
  assert_eq!(listed["result"]["isError"], false);
  assert_eq!(
    listed["result"]["structuredContent"]["data"]["connections"][0]["name"],
    "Demo DB"
  );

  send(
    &mut stdin,
    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"duckling_query","arguments":{"connection":"conn_demo","sql":"SELECT name FROM items ORDER BY id","limit":10}}}"#,
  );
  let query = recv(&mut reader);
  assert_eq!(query["result"]["isError"], false);
  assert_eq!(
    query["result"]["structuredContent"]["data"]["rows"][0]["name"],
    "alpha"
  );

  drop(stdin);
  let _ = child.kill();
  let _ = child.wait();
  let _ = std::fs::remove_file(db);
  let _ = std::fs::remove_dir_all(app_data);
}
