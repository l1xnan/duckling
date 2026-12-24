#![cfg(test)]

use std::net::TcpStream;
use std::time::Duration;

use arrow::array::{Array, Int32Array, Int64Array, LargeStringArray, StringArray, UInt64Array};

use crate::config::{open, ConnectionConfig};
use crate::dialect::duckdb::duckdb_sync::DuckDbSyncConnection;
use crate::dialect::Connection;
use crate::session_ns::{with_editor_session, EditorSessionNs};
use crate::utils::RawArrowData;

fn port_open(port: u16) -> bool {
  TcpStream::connect_timeout(
    &format!("127.0.0.1:{port}").parse().unwrap(),
    Duration::from_millis(200),
  )
  .is_ok()
}

fn suffix() -> String {
  crate::dialect::contract::contract_table_name()
    .trim_start_matches("duckling_items_")
    .to_ascii_lowercase()
}

fn first_cell(data: &RawArrowData) -> String {
  assert!(data.batch.num_rows() >= 1, "expected at least one row");
  let col = data.batch.column(0);
  if let Some(arr) = col.as_any().downcast_ref::<StringArray>() {
    return arr.value(0).to_string();
  }
  if let Some(arr) = col.as_any().downcast_ref::<LargeStringArray>() {
    return arr.value(0).to_string();
  }
  if let Some(arr) = col.as_any().downcast_ref::<Int64Array>() {
    return arr.value(0).to_string();
  }
  if let Some(arr) = col.as_any().downcast_ref::<Int32Array>() {
    return arr.value(0).to_string();
  }
  if let Some(arr) = col.as_any().downcast_ref::<UInt64Array>() {
    return arr.value(0).to_string();
  }
  panic!("unsupported column type {:?}", col.data_type());
}

async fn query_marker(conn: &dyn Connection, session: EditorSessionNs, sql: &str) -> String {
  let data = with_editor_session(session, conn.query(sql, 0, 0))
    .await
    .unwrap_or_else(|e| panic!("query failed: {e}"));
  first_cell(&data)
}

fn temp_path(name: &str) -> String {
  std::env::temp_dir()
    .join(format!("duckling_session_{name}_{}", suffix()))
    .to_string_lossy()
    .to_string()
}

#[tokio::test]
async fn duckdb_session_switches_database_and_schema() {
  let path = temp_path("duck.db");
  let attached = temp_path("warehouse.db");
  {
    let setup = DuckDbSyncConnection::new(Some(path.clone()), None).unwrap();
    setup
      .inner
      .execute_batch(&format!(
        "CREATE SCHEMA staging;
         CREATE TABLE main.items (marker VARCHAR);
         INSERT INTO main.items VALUES ('main-main');
         CREATE TABLE staging.items (marker VARCHAR);
         INSERT INTO staging.items VALUES ('main-staging');
         ATTACH '{attached}' AS warehouse;
         CREATE SCHEMA warehouse.analytics;
         CREATE TABLE warehouse.analytics.items (marker VARCHAR);
         INSERT INTO warehouse.analytics.items VALUES ('warehouse-analytics');"
      ))
      .unwrap();
  }

  let conn = open(ConnectionConfig {
    dialect: "duckdb".into(),
    path: Some(path.clone()),
    ..Default::default()
  })
  .unwrap();
  let default_schema = query_marker(
    conn.as_ref(),
    EditorSessionNs {
      database: None,
      schema: Some("main".into()),
    },
    "SELECT marker FROM items",
  )
  .await;
  assert_eq!(default_schema, "main-main");

  let main = query_marker(
    conn.as_ref(),
    EditorSessionNs {
      database: None,
      schema: Some("staging".into()),
    },
    "SELECT marker FROM items",
  )
  .await;
  assert_eq!(main, "main-staging");

  let warehouse = query_marker(
    conn.as_ref(),
    EditorSessionNs {
      database: Some("warehouse".into()),
      schema: Some("analytics".into()),
    },
    "SELECT marker FROM items",
  )
  .await;
  assert_eq!(warehouse, "warehouse-analytics");

  let count = with_editor_session(
    EditorSessionNs {
      database: Some("warehouse".into()),
      schema: Some("analytics".into()),
    },
    conn.query_count("SELECT count(*) FROM items"),
  )
  .await
  .unwrap();
  assert_eq!(count, 1);

  let _ = std::fs::remove_file(&path);
  let _ = std::fs::remove_file(&attached);
}

#[tokio::test]
async fn sqlite_session_ignores_schema_and_queries() {
  let path = temp_path("sqlite.db");
  {
    let setup = rusqlite::Connection::open(&path).unwrap();
    setup
      .execute_batch(
        "CREATE TABLE items (marker TEXT);
         INSERT INTO items VALUES ('sqlite-main');",
      )
      .unwrap();
  }
  let conn = open(ConnectionConfig {
    dialect: "sqlite".into(),
    path: Some(path.clone()),
    ..Default::default()
  })
  .unwrap();
  let marker = query_marker(
    conn.as_ref(),
    EditorSessionNs {
      database: Some("sqlite".into()),
      schema: Some("ignored".into()),
    },
    "SELECT marker FROM items",
  )
  .await;
  assert_eq!(marker, "sqlite-main");
  let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn folder_session_ignores_namespace_and_queries() {
  let dir = temp_path("folder");
  std::fs::create_dir_all(&dir).unwrap();
  let csv = format!("{dir}/items.csv");
  std::fs::write(&csv, "marker\nfolder-row\n").unwrap();
  let conn = open(ConnectionConfig {
    dialect: "folder".into(),
    path: Some(dir.clone()),
    ..Default::default()
  })
  .unwrap();
  let marker = query_marker(
    conn.as_ref(),
    EditorSessionNs {
      database: Some("ignored".into()),
      schema: Some("ignored".into()),
    },
    "SELECT marker FROM 'items.csv'",
  )
  .await;
  assert_eq!(marker, "folder-row");
  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn file_session_ignores_namespace_and_queries() {
  let path = temp_path("file.csv");
  std::fs::write(&path, "marker\nfile-row\n").unwrap();
  let conn = open(ConnectionConfig {
    dialect: "file".into(),
    path: Some(path.clone()),
    ..Default::default()
  })
  .unwrap();
  let marker = query_marker(
    conn.as_ref(),
    EditorSessionNs {
      database: Some("ignored".into()),
      schema: Some("ignored".into()),
    },
    &format!("SELECT marker FROM read_csv('{path}')"),
  )
  .await;
  assert_eq!(marker, "file-row");
  let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn quack_session_ignores_namespace_when_server_available() {
  let probe = DuckDbSyncConnection::new(None, None);
  let Ok(setup) = probe else {
    return;
  };
  if setup
    .inner
    .execute_batch("INSTALL quack; LOAD quack;")
    .is_err()
  {
    return;
  }

  let token = "duckling_quack_session_token";
  let uri = "quack:127.0.0.1:19494";
  if setup
    .inner
    .execute_batch(&format!(
      "CREATE TABLE items (marker VARCHAR);
       INSERT INTO items VALUES ('quack-row');
       CALL quack_serve('{uri}', token => '{token}');"
    ))
    .is_err()
  {
    return;
  }

  let conn = open(ConnectionConfig {
    dialect: "quack".into(),
    uri: Some(uri.into()),
    token: Some(token.into()),
    disable_ssl: Some(true),
    ..Default::default()
  })
  .unwrap();

  let result = with_editor_session(
    EditorSessionNs {
      database: Some("ignored".into()),
      schema: Some("ignored".into()),
    },
    conn.query("SELECT marker FROM items", 0, 0),
  )
  .await;
  let _ = setup
    .inner
    .execute_batch(&format!("CALL quack_stop('{uri}');"));
  let data = result.expect("quack query");
  assert_eq!(first_cell(&data), "quack-row");
}

async fn assert_pg_family_session(
  dialect: &str,
  port: &str,
  username: &str,
  password: &str,
  admin_db: &str,
) {
  let admin = crate::dialect::postgres::PostgresConnection::with_dialect(
    "127.0.0.1".into(),
    port.into(),
    username.into(),
    password.into(),
    Some(admin_db.into()),
    None,
    crate::dialect::postgres::SslMode::Disable,
    if dialect == "cockroachdb" {
      "cockroachdb"
    } else {
      "postgres"
    },
  );
  let id = suffix();
  let db_a = format!("sess_a_{id}");
  let db_b = format!("sess_b_{id}");
  let client = admin.get_client(admin_db).await.expect("admin client");
  client
    .batch_execute(&format!("CREATE DATABASE {db_a}"))
    .await
    .unwrap();
  client
    .batch_execute(&format!("CREATE DATABASE {db_b}"))
    .await
    .unwrap();

  let client_a = admin.get_client(&db_a).await.unwrap();
  client_a
    .batch_execute(
      "CREATE SCHEMA sales;
       CREATE TABLE sales.items (marker TEXT);
       INSERT INTO sales.items VALUES ('schema-sales');
       CREATE TABLE public.items (marker TEXT);
       INSERT INTO public.items VALUES ('schema-public');",
    )
    .await
    .unwrap();
  let client_b = admin.get_client(&db_b).await.unwrap();
  client_b
    .batch_execute(
      "CREATE SCHEMA mart;
       CREATE TABLE mart.items (marker TEXT);
       INSERT INTO mart.items VALUES ('db-b-mart');",
    )
    .await
    .unwrap();

  let conn_a = open(ConnectionConfig {
    dialect: dialect.into(),
    host: Some("127.0.0.1".into()),
    port: Some(port.into()),
    username: Some(username.into()),
    password: Some(password.into()),
    database: Some(db_a.clone()),
    disable_ssl: Some(true),
    ssl_mode: Some("disable".into()),
    ..Default::default()
  })
  .unwrap();
  assert_eq!(
    query_marker(
      conn_a.as_ref(),
      EditorSessionNs {
        database: Some(db_a.clone()),
        schema: Some("sales".into()),
      },
      "SELECT current_database()",
    )
    .await,
    db_a
  );
  assert_eq!(
    query_marker(
      conn_a.as_ref(),
      EditorSessionNs {
        database: Some(db_a.clone()),
        schema: Some("sales".into()),
      },
      "SELECT marker FROM items",
    )
    .await,
    "schema-sales"
  );
  assert_eq!(
    query_marker(
      conn_a.as_ref(),
      EditorSessionNs {
        database: Some(db_a.clone()),
        schema: Some("public".into()),
      },
      "SELECT marker FROM items",
    )
    .await,
    "schema-public"
  );
  let count = with_editor_session(
    EditorSessionNs {
      database: Some(db_a.clone()),
      schema: Some("sales".into()),
    },
    conn_a.query_count("SELECT count(*) FROM items"),
  )
  .await
  .unwrap();
  assert_eq!(count, 1);

  let conn_b = open(ConnectionConfig {
    dialect: dialect.into(),
    host: Some("127.0.0.1".into()),
    port: Some(port.into()),
    username: Some(username.into()),
    password: Some(password.into()),
    database: Some(db_b.clone()),
    disable_ssl: Some(true),
    ssl_mode: Some("disable".into()),
    ..Default::default()
  })
  .unwrap();
  assert_eq!(
    query_marker(
      conn_b.as_ref(),
      EditorSessionNs {
        database: Some(db_b.clone()),
        schema: Some("mart".into()),
      },
      "SELECT current_database()",
    )
    .await,
    db_b
  );
  assert_eq!(
    query_marker(
      conn_b.as_ref(),
      EditorSessionNs {
        database: Some(db_b.clone()),
        schema: Some("mart".into()),
      },
      "SELECT marker FROM items",
    )
    .await,
    "db-b-mart"
  );

  let _ = client
    .batch_execute(&format!("DROP DATABASE IF EXISTS {db_a} CASCADE"))
    .await;
  let _ = client
    .batch_execute(&format!("DROP DATABASE IF EXISTS {db_b} CASCADE"))
    .await;
}

#[tokio::test]
async fn postgres_session_switches_database_and_schema() {
  if !port_open(5432) {
    return;
  }
  assert_pg_family_session("postgres", "5432", "duckling", "duckling", "duckling").await;
}

#[tokio::test]
async fn cockroach_session_switches_database_and_schema() {
  if !port_open(26257) {
    return;
  }
  assert_pg_family_session("cockroachdb", "26257", "root", "", "defaultdb").await;
}

fn mysql_exec(conn: &crate::dialect::mysql::MySqlConnection, sql: &str) {
  use mysql::prelude::*;
  let mut session = conn.get_conn().expect("mysql conn");
  session.query_drop(sql).unwrap();
}

async fn assert_mysql_family_session(dialect: &str, port: &str, username: &str, password: &str) {
  let admin = crate::dialect::mysql::MySqlConnection::with_dialect(
    "127.0.0.1".into(),
    port.into(),
    username.into(),
    password.into(),
    None,
    None,
    if dialect == "mariadb" {
      "mariadb"
    } else if dialect == "tidb" {
      "tidb"
    } else {
      "mysql"
    },
  );
  let id = suffix();
  let db_a = format!("sess_a_{id}");
  let db_b = format!("sess_b_{id}");
  mysql_exec(&admin, &format!("CREATE DATABASE `{db_a}`"));
  mysql_exec(&admin, &format!("CREATE DATABASE `{db_b}`"));
  mysql_exec(
    &admin,
    &format!("CREATE TABLE `{db_a}`.items (marker VARCHAR(64))"),
  );
  mysql_exec(
    &admin,
    &format!("INSERT INTO `{db_a}`.items VALUES ('db-a')"),
  );
  mysql_exec(
    &admin,
    &format!("CREATE TABLE `{db_b}`.items (marker VARCHAR(64))"),
  );
  mysql_exec(
    &admin,
    &format!("INSERT INTO `{db_b}`.items VALUES ('db-b')"),
  );

  for (db, expected) in [(&db_a, "db-a"), (&db_b, "db-b")] {
    let conn = open(ConnectionConfig {
      dialect: dialect.into(),
      host: Some("127.0.0.1".into()),
      port: Some(port.into()),
      username: Some(username.into()),
      password: Some(password.into()),
      database: Some(db.clone()),
      ..Default::default()
    })
    .unwrap();
    assert_eq!(
      query_marker(
        conn.as_ref(),
        EditorSessionNs {
          database: Some(db.clone()),
          schema: Some("ignored".into()),
        },
        "SELECT DATABASE()",
      )
      .await,
      *db
    );
    assert_eq!(
      query_marker(
        conn.as_ref(),
        EditorSessionNs {
          database: Some(db.clone()),
          schema: Some("ignored".into()),
        },
        "SELECT marker FROM items",
      )
      .await,
      expected
    );
  }

  mysql_exec(&admin, &format!("DROP DATABASE `{db_a}`"));
  mysql_exec(&admin, &format!("DROP DATABASE `{db_b}`"));
}

#[tokio::test]
async fn mysql_session_switches_database() {
  if !port_open(3306) {
    return;
  }
  assert_mysql_family_session("mysql", "3306", "duckling", "duckling").await;
}

#[tokio::test]
async fn mariadb_session_switches_database() {
  if !port_open(3307) {
    return;
  }
  assert_mysql_family_session("mariadb", "3307", "duckling", "duckling").await;
}

#[tokio::test]
async fn tidb_session_switches_database() {
  if !port_open(4000) {
    return;
  }
  assert_mysql_family_session("tidb", "4000", "root", "").await;
}

fn clickhouse_http(sql: &str) {
  let output = std::process::Command::new("curl")
    .args(["-sS", "-f", "--data-binary", sql, "http://127.0.0.1:8123/"])
    .output()
    .expect("curl clickhouse");
  assert!(
    output.status.success(),
    "clickhouse sql failed: {sql}: {}",
    String::from_utf8_lossy(&output.stderr)
  );
}

#[tokio::test]
async fn clickhouse_session_switches_database() {
  if !port_open(8123) {
    return;
  }
  let id = suffix();
  let db_a = format!("sess_a_{id}");
  let db_b = format!("sess_b_{id}");
  clickhouse_http(&format!("CREATE DATABASE {db_a}"));
  clickhouse_http(&format!("CREATE DATABASE {db_b}"));
  clickhouse_http(&format!(
    "CREATE TABLE {db_a}.items (marker String) ENGINE = Memory"
  ));
  clickhouse_http(&format!("INSERT INTO {db_a}.items VALUES ('db-a')"));
  clickhouse_http(&format!(
    "CREATE TABLE {db_b}.items (marker String) ENGINE = Memory"
  ));
  clickhouse_http(&format!("INSERT INTO {db_b}.items VALUES ('db-b')"));

  for (db, expected) in [(&db_a, "db-a"), (&db_b, "db-b")] {
    let conn = open(ConnectionConfig {
      dialect: "clickhouse".into(),
      host: Some("127.0.0.1".into()),
      port: Some("8123".into()),
      username: Some("default".into()),
      password: Some(String::new()),
      database: Some(db.clone()),
      ..Default::default()
    })
    .unwrap();
    assert_eq!(
      query_marker(
        conn.as_ref(),
        EditorSessionNs {
          database: Some(db.clone()),
          schema: Some("ignored".into()),
        },
        "SELECT currentDatabase()",
      )
      .await,
      *db
    );
    assert_eq!(
      query_marker(
        conn.as_ref(),
        EditorSessionNs {
          database: Some(db.clone()),
          schema: Some("ignored".into()),
        },
        "SELECT marker FROM items",
      )
      .await,
      expected
    );
  }

  clickhouse_http(&format!("DROP DATABASE {db_a}"));
  clickhouse_http(&format!("DROP DATABASE {db_b}"));
}
