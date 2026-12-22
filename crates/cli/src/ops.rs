use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::time::Instant;

use connector::dialect::Connection;
use connector::utils::{ExportOptions, RawArrowData};
use serde_json::{Value, json};

use crate::app_connections::{app_data_dir, list_app_connections, public_saved_connection};
use crate::conn::{
  self, ConnFlags, available_connection_names, public_conn_summary, resolve_flags,
  supported_dialects,
};
use crate::profiles::{Profile, default_config_path, load_store, save_store};
use crate::redact::redact_text;
use crate::sql_guard::{
  SqlKind, classify_sql, ensure_read_only, ensure_single_read_sql, is_read_only_sql,
  split_statements,
};
use crate::sql_params::{bind_params, parse_params};
use crate::sql_template::{analyze_sql_template_inner, expand_sql_template_inner};
use crate::workspace::{query_history, saved_queries};

#[derive(Debug, Clone)]
pub struct SessionOpts {
  pub limit: usize,
  pub offset: usize,
  pub timeout_ms: u64,
  pub read_only: bool,
  pub allow_write: bool,
  pub dry_run: bool,
  pub max_bytes: usize,
}

impl Default for SessionOpts {
  fn default() -> Self {
    Self {
      limit: 200,
      offset: 0,
      timeout_ms: 30_000,
      read_only: false,
      allow_write: false,
      dry_run: false,
      max_bytes: 10 * 1024 * 1024,
    }
  }
}

impl SessionOpts {
  pub fn writes_allowed(&self) -> bool {
    self.allow_write || !self.read_only
  }
}

pub fn ok(data: Value) -> Value {
  json!({ "ok": true, "data": data })
}

pub fn err_value(message: impl AsRef<str>) -> Value {
  json!({ "ok": false, "error": redact_text(message.as_ref()) })
}

async fn with_timeout<T, F>(timeout_ms: u64, fut: F) -> anyhow::Result<T>
where
  F: std::future::Future<Output = anyhow::Result<T>>,
{
  if timeout_ms == 0 {
    return fut.await;
  }
  match tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), fut).await {
    Ok(res) => res,
    Err(_) => anyhow::bail!("operation timed out after {timeout_ms}ms"),
  }
}

fn open(flags: &ConnFlags) -> anyhow::Result<(ConnFlags, Box<dyn Connection>)> {
  let resolved = resolve_flags(flags)?;
  let cfg = conn::flags_to_config(&resolved)?;
  let db = connector::open(cfg)?;
  Ok((resolved, db))
}

fn raw_to_payload(raw: &RawArrowData, limit: usize, max_bytes: usize) -> anyhow::Result<Value> {
  let preview = connector::utils::batch_to_preview_rows(&raw.batch)?;
  let mut rows: Vec<Value> = preview
    .rows
    .into_iter()
    .map(|m| Value::Object(m.into_iter().collect()))
    .collect();
  let fetched = rows.len();
  let mut truncated = raw.total > fetched || fetched > limit;
  if rows.len() > limit {
    rows.truncate(limit);
    truncated = true;
  }
  let mut payload = json!({
    "columns": preview.columns,
    "rows": rows,
    "row_count": rows.len(),
    "total": raw.total,
    "truncated": truncated,
    "sql": raw.sql,
  });
  let encoded = serde_json::to_vec(&payload)?;
  if encoded.len() > max_bytes {
    loop {
      let too_big = serde_json::to_vec(&payload)?.len() > max_bytes;
      let empty = payload
        .get("rows")
        .and_then(|v| v.as_array())
        .map(|a| a.is_empty())
        .unwrap_or(true);
      if !too_big || empty {
        break;
      }
      if let Some(arr) = payload.get_mut("rows").and_then(|v| v.as_array_mut()) {
        arr.pop();
      }
    }
    payload["truncated"] = json!(true);
    payload["row_count"] = json!(payload["rows"].as_array().map(|a| a.len()).unwrap_or(0));
  }
  Ok(payload)
}

fn quote_literal(value: &str) -> String {
  format!("'{}'", value.replace('\'', "''"))
}

pub fn build_explain_sql(source_sql: &str, dialect: &str, analyze: bool) -> String {
  let inner = source_sql.trim().trim_end_matches(';').trim();
  let d = dialect.to_ascii_lowercase();
  if d == "mysql" || d == "mariadb" || d == "tidb" {
    return if analyze {
      format!("EXPLAIN ANALYZE {inner}")
    } else {
      format!("EXPLAIN {inner}")
    };
  }
  if d == "postgres" || d == "cockroachdb" || d == "duckdb" {
    return if analyze {
      format!("EXPLAIN (ANALYZE, BUFFERS) {inner}")
    } else {
      format!("EXPLAIN {inner}")
    };
  }
  format!("EXPLAIN {inner}")
}

pub fn build_sample_sql(conn: &dyn Connection, table: &str, limit: usize) -> String {
  let from = conn.quote_table_ref(table);
  let dialect = conn.dialect();
  if dialect == "postgres" || dialect == "cockroachdb" {
    return format!("SELECT * FROM {from} TABLESAMPLE SYSTEM (1) LIMIT {limit}");
  }
  if dialect == "duckdb" {
    return format!("SELECT * FROM {from} USING SAMPLE {limit} ROWS");
  }
  if dialect == "clickhouse" {
    return format!("SELECT * FROM {from} SAMPLE 0.01 LIMIT {limit}");
  }
  if dialect == "mysql" || dialect == "mariadb" || dialect == "tidb" {
    return format!("SELECT * FROM {from} ORDER BY RAND() LIMIT {limit}");
  }
  format!("SELECT * FROM {from} ORDER BY RANDOM() LIMIT {limit}")
}

pub fn read_sql_input(sql: Option<String>, sql_file: Option<String>) -> anyhow::Result<String> {
  if let Some(path) = sql_file {
    return Ok(fs::read_to_string(path)?);
  }
  if let Some(sql) = sql {
    if sql == "-" {
      let mut buf = String::new();
      io::stdin().read_to_string(&mut buf)?;
      return Ok(buf);
    }
    return Ok(sql);
  }
  if !atty_stdin() {
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf)?;
    if !buf.trim().is_empty() {
      return Ok(buf);
    }
  }
  anyhow::bail!("SQL is required (positional argument, --sql-file, or stdin)")
}

fn atty_stdin() -> bool {
  use std::io::IsTerminal;
  io::stdin().is_terminal()
}

pub async fn dispatch(
  command: &str,
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> Value {
  match dispatch_inner(command, flags, opts, params).await {
    Ok(v) => v,
    Err(e) => err_value(e.to_string()),
  }
}

async fn dispatch_inner(
  command: &str,
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  match command {
    "version" => Ok(ok(json!({
      "name": crate::CLI_NAME,
      "version": crate::CLI_VERSION,
      "dialects": supported_dialects(),
    }))),
    "dialects" => Ok(ok(json!({ "dialects": supported_dialects() }))),
    "tools" => Ok(ok(tool_catalog())),
    "doctor" => doctor(flags).await,
    "profile_list" | "connection_list" => profile_list(flags),
    "profile_show" => profile_show(flags, param_str(params, "name")?),
    "profile_add" => profile_add(flags, param_str(params, "name")?),
    "profile_remove" => profile_remove(flags, param_str(params, "name")?),
    "profile_default" => profile_default(flags, params.get("name").and_then(|v| v.as_str())),
    "format" => {
      let sql = param_sql(params)?;
      Ok(ok(json!({
        "sql": sqlformat::format(&sql, &sqlformat::QueryParams::default(), &sqlformat::FormatOptions::default())
      })))
    }
    "template_analyze" => {
      let sql = param_sql(params)?;
      let result = analyze_sql_template_inner(&sql).map_err(|e| anyhow::anyhow!(e))?;
      Ok(ok(serde_json::to_value(result)?))
    }
    "template_expand" => {
      let sql = param_sql(params)?;
      let overrides = parse_template_vars(params.get("vars"))?;
      let result =
        expand_sql_template_inner(&sql, overrides.as_ref()).map_err(|e| anyhow::anyhow!(e))?;
      Ok(ok(serde_json::to_value(result)?))
    }
    "test" => test_connection(flags, opts).await,
    "capabilities" => capabilities(flags).await,
    "databases" => databases(flags, opts).await,
    "schema" => schema(flags, opts).await,
    "tables" => tables(flags, opts).await,
    "columns" => columns(flags, opts, params).await,
    "all_columns" => all_columns(flags, opts).await,
    "describe" => describe(flags, opts, params).await,
    "indexes" => list_indexes(flags, opts, params).await,
    "show_create" => show_create(flags, opts, params).await,
    "related_tables" => related_tables(flags, opts, params).await,
    "search_schema" => search_schema(flags, opts, params).await,
    "query" => query(flags, opts, params).await,
    "query_read" => query_read(flags, opts, params).await,
    "execute" => execute_sql(flags, opts, params).await,
    "validate_sql" => validate_sql(params),
    "session" => session_status(flags, opts),
    "query_history" => Ok(ok(query_history(
      params
        .get("connection")
        .and_then(|v| v.as_str())
        .or(flags.connection.as_deref()),
      params
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(opts.limit as u64) as usize,
    )?)),
    "saved_queries" => Ok(ok(saved_queries(
      params
        .get("connection")
        .and_then(|v| v.as_str())
        .or(flags.connection.as_deref()),
    )?)),
    "browse" => browse(flags, opts, params).await,
    "count" => count(flags, opts, params).await,
    "sample" => sample(flags, opts, params).await,
    "profile_column" => profile_column(flags, opts, params).await,
    "find" => find(flags, opts, params).await,
    "functions" => functions(flags, opts).await,
    "files" => files(flags, opts, params).await,
    "export" => export(flags, opts, params).await,
    "drop_table" => drop_table(flags, opts, params).await,
    "explain" => explain(flags, opts, params).await,
    other => anyhow::bail!("unknown command '{other}'"),
  }
}

fn param_str<'a>(params: &'a Value, key: &str) -> anyhow::Result<&'a str> {
  params
    .get(key)
    .and_then(|v| v.as_str())
    .filter(|s| !s.is_empty())
    .ok_or_else(|| anyhow::anyhow!("missing parameter '{key}'"))
}

fn param_sql(params: &Value) -> anyhow::Result<String> {
  if let Some(sql) = params.get("sql").and_then(|v| v.as_str()) {
    return Ok(sql.to_string());
  }
  anyhow::bail!("missing parameter 'sql'")
}

fn parse_template_vars(
  value: Option<&Value>,
) -> anyhow::Result<Option<BTreeMap<String, Vec<String>>>> {
  let Some(value) = value else {
    return Ok(None);
  };
  if value.is_null() {
    return Ok(None);
  }
  if let Some(s) = value.as_str() {
    let parsed: Value = serde_json::from_str(s)?;
    return parse_template_vars(Some(&parsed));
  }
  let obj = value
    .as_object()
    .ok_or_else(|| anyhow::anyhow!("vars must be a JSON object"))?;
  let mut out = BTreeMap::new();
  for (k, v) in obj {
    let values = if let Some(arr) = v.as_array() {
      arr
        .iter()
        .map(|item| match item {
          Value::String(s) => s.clone(),
          other => other.to_string(),
        })
        .collect()
    } else if let Some(s) = v.as_str() {
      vec![s.to_string()]
    } else {
      vec![v.to_string()]
    };
    out.insert(k.clone(), values);
  }
  Ok(Some(out))
}

fn tool_catalog() -> Value {
  json!({
    "cli": [
      "version","dialects","doctor","tools","test","capabilities","databases","schema","tables",
      "columns","all-columns","describe","indexes","show-create","related-tables","search-schema",
      "query","execute","browse","count","sample","profile-column","find","functions",
      "files","export","drop-table","format","explain","validate-sql","session",
      "query-history","saved-queries","template","profile","connections","mcp"
    ],
    "mcp_tools": mcp_tool_names(),
    "mcp_resources": ["duckling://dialects", "duckling://schema", "duckling://tables", "duckling://columns"],
    "mcp_resource_templates": ["duckling://table/{table}"],
    "notes": [
      "MCP defaults to read-only SQL.",
      "duckling_query is always read-only; writes use duckling_execute with allow_write=true.",
      "Start `duckling mcp` with no database, then pass connection as a saved name or id.",
      "Pass connection flags, --url, or a named --connection profile.",
      "Use --format json|table|csv|tsv|markdown."
    ]
  })
}

pub fn mcp_tool_names() -> Vec<&'static str> {
  vec![
    "duckling_doctor",
    "duckling_list_dialects",
    "duckling_test_connection",
    "duckling_capabilities",
    "duckling_list_databases",
    "duckling_schema",
    "duckling_list_tables",
    "duckling_describe_table",
    "duckling_all_columns",
    "duckling_list_indexes",
    "duckling_show_create",
    "duckling_related_tables",
    "duckling_search_schema",
    "duckling_query",
    "duckling_execute",
    "duckling_browse_table",
    "duckling_row_count",
    "duckling_sample",
    "duckling_profile_column",
    "duckling_find",
    "duckling_list_functions",
    "duckling_list_files",
    "duckling_export",
    "duckling_drop_table",
    "duckling_format_sql",
    "duckling_explain",
    "duckling_validate_sql",
    "duckling_session",
    "duckling_query_history",
    "duckling_list_saved_queries",
    "duckling_analyze_template",
    "duckling_expand_template",
    "duckling_list_profiles",
    "duckling_list_connections",
  ]
}

async fn doctor(flags: &ConnFlags) -> anyhow::Result<Value> {
  let config_path = flags
    .config
    .clone()
    .unwrap_or_else(|| default_config_path().to_string_lossy().to_string());
  let store = load_store(std::path::Path::new(&config_path)).unwrap_or_default();
  let app_connections = list_app_connections().unwrap_or_default();
  let mut data = json!({
    "cli": crate::CLI_NAME,
    "version": crate::CLI_VERSION,
    "config_path": config_path,
    "app_data": app_data_dir(),
    "profiles": store.connections.keys().cloned().collect::<Vec<_>>(),
    "saved_connections": app_connections.iter().map(public_saved_connection).collect::<Vec<_>>(),
    "default_profile": store.default,
    "dialects": supported_dialects(),
  });
  if flags.dialect.is_some()
    || flags.url.is_some()
    || flags.path.is_some()
    || flags.connection.is_some()
  {
    match test_connection(flags, &SessionOpts::default()).await {
      Ok(v) => data["connection"] = v["data"].clone(),
      Err(e) => data["connection_error"] = json!(redact_text(&e.to_string())),
    }
  }
  Ok(ok(data))
}

fn profile_list(flags: &ConnFlags) -> anyhow::Result<Value> {
  let path = flags
    .config
    .as_ref()
    .map(std::path::PathBuf::from)
    .unwrap_or_else(default_config_path);
  let store = load_store(&path)?;
  let items: Vec<Value> = store
    .connections
    .iter()
    .map(|(name, profile)| {
      json!({
        "name": name,
        "default": store.default.as_deref() == Some(name.as_str()),
        "connection": public_conn_summary(&profile.conn),
      })
    })
    .collect();
  let saved = list_app_connections().unwrap_or_default();
  Ok(ok(json!({
    "path": path,
    "app_data": app_data_dir(),
    "profiles": items,
    "connections": saved.iter().map(public_saved_connection).collect::<Vec<_>>(),
    "available": available_connection_names(&store),
  })))
}

fn profile_show(flags: &ConnFlags, name: &str) -> anyhow::Result<Value> {
  let path = flags
    .config
    .as_ref()
    .map(std::path::PathBuf::from)
    .unwrap_or_else(default_config_path);
  let store = load_store(&path)?;
  let profile = store
    .connections
    .get(name)
    .ok_or_else(|| anyhow::anyhow!("unknown profile '{name}'"))?;
  Ok(ok(json!({
    "name": name,
    "connection": public_conn_summary(&profile.conn),
  })))
}

fn profile_add(flags: &ConnFlags, name: &str) -> anyhow::Result<Value> {
  let path = flags
    .config
    .as_ref()
    .map(std::path::PathBuf::from)
    .unwrap_or_else(default_config_path);
  let mut store = load_store(&path)?;
  let resolved = resolve_flags(flags)?;
  store.connections.insert(
    name.to_string(),
    Profile {
      conn: ConnFlags {
        connection: None,
        config: None,
        password: None,
        token: None,
        ssh_password: None,
        ssh_passphrase: None,
        ..resolved
      },
    },
  );
  if store.default.is_none() {
    store.default = Some(name.to_string());
  }
  save_store(&path, &store)?;
  Ok(ok(json!({ "saved": name, "path": path })))
}

fn profile_remove(flags: &ConnFlags, name: &str) -> anyhow::Result<Value> {
  let path = flags
    .config
    .as_ref()
    .map(std::path::PathBuf::from)
    .unwrap_or_else(default_config_path);
  let mut store = load_store(&path)?;
  store.connections.remove(name);
  if store.default.as_deref() == Some(name) {
    store.default = store.connections.keys().next().cloned();
  }
  save_store(&path, &store)?;
  Ok(ok(json!({ "removed": name })))
}

fn profile_default(flags: &ConnFlags, name: Option<&str>) -> anyhow::Result<Value> {
  let path = flags
    .config
    .as_ref()
    .map(std::path::PathBuf::from)
    .unwrap_or_else(default_config_path);
  let mut store = load_store(&path)?;
  if let Some(name) = name {
    if !store.connections.contains_key(name) {
      anyhow::bail!("unknown profile '{name}'");
    }
    store.default = Some(name.to_string());
    save_store(&path, &store)?;
  }
  Ok(ok(json!({ "default": store.default })))
}

async fn test_connection(flags: &ConnFlags, opts: &SessionOpts) -> anyhow::Result<Value> {
  let (resolved, db) = open(flags)?;
  let dialect = db.dialect().to_string();
  with_timeout(opts.timeout_ms, async {
    match dialect.as_str() {
      "folder" | "file" | "duckdb" | "sqlite" => {
        db.get_db().await?;
      }
      _ => {
        db.query("SELECT 1", 1, 0).await?;
      }
    }
    Ok(())
  })
  .await?;
  Ok(ok(json!({
    "ok": true,
    "dialect": dialect,
    "connection": public_conn_summary(&resolved),
    "capabilities": db.capabilities().names(),
  })))
}

async fn capabilities(flags: &ConnFlags) -> anyhow::Result<Value> {
  if flags.dialect.is_none()
    && flags.url.is_none()
    && flags.path.is_none()
    && flags.connection.is_none()
  {
    let mut all = serde_json::Map::new();
    for d in supported_dialects() {
      all.insert(
        d.to_string(),
        json!(connector::dialect::caps_for_dialect(d).names()),
      );
    }
    return Ok(ok(json!({ "dialects": all })));
  }
  let (_resolved, db) = open(flags)?;
  Ok(ok(json!({
    "dialect": db.dialect(),
    "capabilities": db.capabilities().names(),
  })))
}

async fn databases(flags: &ConnFlags, opts: &SessionOpts) -> anyhow::Result<Value> {
  let (_resolved, db) = open(flags)?;
  let names = with_timeout(opts.timeout_ms, db.list_databases()).await?;
  Ok(ok(json!({ "databases": names })))
}

async fn schema(flags: &ConnFlags, opts: &SessionOpts) -> anyhow::Result<Value> {
  let (_resolved, db) = open(flags)?;
  let tree = with_timeout(opts.timeout_ms, db.get_db()).await?;
  Ok(ok(serde_json::to_value(tree)?))
}

fn collect_tables(node: &connector::utils::TreeNode, out: &mut Vec<Value>) {
  let leaf = !matches!(
    node.node_type.as_str(),
    "path" | "root" | "views" | "tables" | "files"
  );
  if leaf {
    out.push(json!({
      "name": node.name,
      "path": node.path,
      "type": node.node_type,
      "schema": node.schema,
    }));
  }
  if let Some(children) = &node.children {
    for child in children {
      collect_tables(child, out);
    }
  }
}

async fn tables(flags: &ConnFlags, opts: &SessionOpts) -> anyhow::Result<Value> {
  let (_resolved, db) = open(flags)?;
  let tree = with_timeout(opts.timeout_ms, db.get_db()).await?;
  let mut tables = Vec::new();
  collect_tables(&tree, &mut tables);
  Ok(ok(json!({ "tables": tables })))
}

async fn columns(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let schema = params.get("schema").and_then(|v| v.as_str());
  let (_resolved, db) = open(flags)?;
  let raw = with_timeout(opts.timeout_ms, db.show_column(schema, table)).await?;
  let mut payload = raw_to_payload(&raw, opts.limit.max(500), opts.max_bytes)?;
  payload["table"] = json!(table);
  Ok(ok(payload))
}

async fn all_columns(flags: &ConnFlags, opts: &SessionOpts) -> anyhow::Result<Value> {
  let (_resolved, db) = open(flags)?;
  let cols = with_timeout(opts.timeout_ms, db.all_columns()).await?;
  Ok(ok(json!({ "tables": cols })))
}

async fn describe(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let schema = params.get("schema").and_then(|v| v.as_str());
  let (_resolved, db) = open(flags)?;
  let raw = with_timeout(opts.timeout_ms, db.show_column(schema, table)).await?;
  let columns = raw_to_payload(&raw, 1000, opts.max_bytes)?;
  let count = with_timeout(opts.timeout_ms, db.table_row_count(table, ""))
    .await
    .ok();
  let indexes = with_timeout(opts.timeout_ms, db.table_indexes(schema, table))
    .await
    .unwrap_or_default();
  let relations = with_timeout(opts.timeout_ms, db.table_relations(schema, table))
    .await
    .unwrap_or_default();
  let ddl = with_timeout(opts.timeout_ms, db.table_ddl(schema, table))
    .await
    .ok()
    .flatten();
  let mut payload = json!({
    "table": table,
    "schema": schema,
    "row_count": count,
    "columns": columns,
    "indexes": indexes,
    "relations": relations,
    "ddl": ddl,
  });
  if let Some(note) = metadata_unsupported(db.dialect()) {
    payload["unsupported"] = json!(note);
  }
  Ok(ok(payload))
}

async fn list_indexes(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let schema = params.get("schema").and_then(|v| v.as_str());
  let (_resolved, db) = open(flags)?;
  let indexes = with_timeout(opts.timeout_ms, db.table_indexes(schema, table)).await?;
  let mut payload = json!({ "table": table, "schema": schema, "indexes": indexes });
  if let Some(note) = metadata_unsupported(db.dialect()) {
    payload["unsupported"] = json!(note);
  }
  Ok(ok(payload))
}

async fn show_create(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let schema = params.get("schema").and_then(|v| v.as_str());
  let (_resolved, db) = open(flags)?;
  let ddl = with_timeout(opts.timeout_ms, db.table_ddl(schema, table)).await?;
  let mut payload = json!({ "table": table, "schema": schema, "ddl": ddl });
  if let Some(note) = metadata_unsupported(db.dialect()) {
    payload["unsupported"] = json!(note);
  }
  Ok(ok(payload))
}

async fn related_tables(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let schema = params.get("schema").and_then(|v| v.as_str());
  let (_resolved, db) = open(flags)?;
  let outgoing = with_timeout(opts.timeout_ms, db.table_relations(schema, table)).await?;
  let incoming = with_timeout(opts.timeout_ms, db.table_referrers(schema, table)).await?;
  let mut payload = json!({
    "table": table,
    "schema": schema,
    "outgoing": outgoing
      .into_iter()
      .filter(|rel| is_foreign_kind(&rel.kind))
      .map(|rel| json!({
        "neighbor_schema": rel.ref_schema,
        "neighbor_table": rel.ref_table,
        "local_columns": rel.columns,
        "neighbor_columns": rel.ref_columns,
        "on_update": rel.on_update,
        "on_delete": rel.on_delete,
        "name": rel.name,
      }))
      .collect::<Vec<_>>(),
    "incoming": incoming
      .into_iter()
      .map(|rel| json!({
        "neighbor_schema": rel.ref_schema,
        "neighbor_table": rel.ref_table.clone().or(rel.name.clone()),
        "local_columns": rel.ref_columns,
        "neighbor_columns": rel.columns,
        "on_update": rel.on_update,
        "on_delete": rel.on_delete,
        "name": rel.name,
      }))
      .collect::<Vec<_>>(),
  });
  if let Some(note) = metadata_unsupported(db.dialect()) {
    payload["unsupported"] = json!(note);
  }
  Ok(ok(payload))
}

async fn search_schema(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  let pattern = param_str(params, "pattern")?.to_ascii_lowercase();
  let limit = params
    .get("limit")
    .and_then(|v| v.as_u64())
    .unwrap_or(50)
    .clamp(1, 200) as usize;
  let (_resolved, db) = open(flags)?;
  let tables = with_timeout(opts.timeout_ms, db.all_columns()).await?;
  let mut hits = Vec::new();
  for table in tables {
    let schema = table
      .schema
      .clone()
      .filter(|value| !value.is_empty())
      .unwrap_or_else(|| table.database.clone());
    if table.table.to_ascii_lowercase().contains(&pattern) {
      hits.push(json!({
        "kind": "table",
        "schema": schema,
        "table": table.table,
        "column": Value::Null,
        "type": Value::Null,
      }));
    }
    for (column, ty) in &table.columns {
      if column.to_ascii_lowercase().contains(&pattern) {
        hits.push(json!({
          "kind": "column",
          "schema": schema,
          "table": table.table,
          "column": column,
          "type": ty,
        }));
      }
    }
    if hits.len() >= limit {
      hits.truncate(limit);
      break;
    }
  }
  if hits.len() < limit {
    if let Ok(tree) = with_timeout(opts.timeout_ms, db.get_db()).await {
      collect_comment_hits(&tree, &pattern, limit, &mut hits);
    }
  }
  hits.truncate(limit);
  Ok(ok(json!({ "pattern": pattern, "hits": hits })))
}

fn collect_comment_hits(
  node: &connector::utils::TreeNode,
  pattern: &str,
  limit: usize,
  hits: &mut Vec<Value>,
) {
  if hits.len() >= limit {
    return;
  }
  if let Some(comment) = node.comment.as_deref()
    && comment.to_ascii_lowercase().contains(pattern)
  {
    hits.push(json!({
      "kind": "comment",
      "schema": node.schema,
      "table": node.name,
      "column": Value::Null,
      "type": Value::Null,
      "comment": comment,
    }));
  }
  if let Some(children) = &node.children {
    for child in children {
      collect_comment_hits(child, pattern, limit, hits);
    }
  }
}

fn validate_sql(params: &Value) -> anyhow::Result<Value> {
  let sql = param_sql(params)?;
  let statements = split_statements(&sql);
  let items: Vec<Value> = statements
    .iter()
    .map(|stmt| {
      json!({
        "sql": stmt,
        "kind": match classify_sql(stmt) {
          SqlKind::Read => "read",
          SqlKind::Write => "write",
          SqlKind::Unknown => "unknown",
        }
      })
    })
    .collect();
  Ok(ok(json!({
    "statements": items,
    "single": items.len() == 1,
    "read_only": statements.iter().all(|stmt| is_read_only_sql(stmt)),
  })))
}

fn session_status(flags: &ConnFlags, opts: &SessionOpts) -> anyhow::Result<Value> {
  Ok(ok(json!({
    "connection": public_conn_summary(flags),
    "read_only": opts.read_only,
    "allow_write": opts.allow_write,
    "writes_allowed": opts.writes_allowed(),
    "limit": opts.limit,
    "offset": opts.offset,
    "timeout_ms": opts.timeout_ms,
    "max_bytes": opts.max_bytes,
    "dry_run": opts.dry_run,
  })))
}

fn prepare_sql(sql: &str, opts: &SessionOpts) -> anyhow::Result<Vec<String>> {
  prepare_sql_with_mode(sql, opts, false, false)
}

fn prepare_sql_with_mode(
  sql: &str,
  opts: &SessionOpts,
  force_read_only: bool,
  writes_only: bool,
) -> anyhow::Result<Vec<String>> {
  let expanded = expand_sql_template_inner(sql, None).map_err(|e| anyhow::anyhow!(e))?;
  let mut statements = Vec::new();
  for stmt in expanded.statements {
    for part in split_statements(&stmt.sql) {
      if force_read_only || !opts.writes_allowed() {
        ensure_read_only(&part).map_err(|e| anyhow::anyhow!(e))?;
      }
      if writes_only && is_read_only_sql(&part) {
        anyhow::bail!("execute accepts write/DDL SQL; use query for read-only statements");
      }
      statements.push(part);
    }
  }
  if statements.is_empty() {
    anyhow::bail!("SQL is empty");
  }
  Ok(statements)
}

fn bind_sql_params(sql: &str, params: &Value, dialect: &str) -> anyhow::Result<String> {
  let Some(raw) = params.get("params") else {
    return Ok(sql.to_string());
  };
  if raw.is_null() {
    return Ok(sql.to_string());
  }
  let values = parse_params(Some(raw)).map_err(|e| anyhow::anyhow!(e))?;
  bind_params(sql, &values, dialect).map_err(|e| anyhow::anyhow!(e))
}

fn metadata_unsupported(dialect: &str) -> Option<&'static str> {
  match dialect {
    "clickhouse" | "file" | "folder" | "quack" => {
      Some("indexes, relations, and DDL are not available for this dialect")
    }
    _ => None,
  }
}

fn is_foreign_kind(kind: &str) -> bool {
  let kind = kind.to_ascii_lowercase();
  kind.contains("foreign") || kind == "referenced_by"
}

async fn query_read(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  let mut read_opts = opts.clone();
  read_opts.read_only = true;
  read_opts.allow_write = false;
  query_with_mode(flags, &read_opts, params, true, false).await
}

async fn execute_sql(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  if !opts.writes_allowed() {
    anyhow::bail!("execute requires allow_write");
  }
  query_with_mode(flags, opts, params, false, true).await
}

async fn query(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  query_with_mode(flags, opts, params, false, false).await
}

async fn query_with_mode(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
  force_read_only: bool,
  writes_only: bool,
) -> anyhow::Result<Value> {
  let sql = param_sql(params)?;
  let dialect = resolve_flags(flags)
    .ok()
    .and_then(|resolved| resolved.dialect)
    .unwrap_or_else(|| "generic".into());
  let sql = bind_sql_params(&sql, params, &dialect)?;
  let statements = prepare_sql_with_mode(&sql, opts, force_read_only, writes_only)?;
  if opts.dry_run {
    return Ok(ok(json!({
      "dry_run": true,
      "read_only": !opts.writes_allowed(),
      "statements": statements,
    })));
  }
  let (_resolved, db) = open(flags)?;
  let mut results = Vec::new();
  for stmt in statements {
    let start = Instant::now();
    let limit = params
      .get("limit")
      .and_then(|v| v.as_u64())
      .map(|n| n as usize)
      .unwrap_or(opts.limit);
    let offset = params
      .get("offset")
      .and_then(|v| v.as_u64())
      .map(|n| n as usize)
      .unwrap_or(opts.offset);
    let raw = if is_read_only_sql(&stmt) {
      with_timeout(
        opts.timeout_ms,
        db.paging_query(&stmt, Some(limit), Some(offset)),
      )
      .await?
    } else {
      with_timeout(opts.timeout_ms, db.query(&stmt, 0, 0)).await?
    };
    let mut payload = raw_to_payload(&raw, limit, opts.max_bytes)?;
    payload["elapsed_ms"] = json!(start.elapsed().as_millis());
    payload["limit"] = json!(limit);
    payload["offset"] = json!(offset);
    if raw.total > offset + payload["row_count"].as_u64().unwrap_or(0) as usize {
      payload["next_offset"] = json!(offset + payload["row_count"].as_u64().unwrap_or(0) as usize);
    }
    results.push(payload);
  }
  if results.len() == 1 {
    Ok(ok(results.remove(0)))
  } else {
    Ok(ok(json!({ "results": results })))
  }
}

async fn browse(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let where_ = params.get("where").and_then(|v| v.as_str()).unwrap_or("");
  let order_by = params
    .get("order_by")
    .and_then(|v| v.as_str())
    .unwrap_or("");
  let extras = params
    .get("select_extras")
    .and_then(|v| v.as_str())
    .unwrap_or("");
  ensure_browse_sql(table, where_, order_by, extras)?;
  let (_resolved, db) = open(flags)?;
  if opts.dry_run {
    return Ok(ok(json!({
      "dry_run": true,
      "table": table,
      "where": where_,
      "order_by": order_by,
    })));
  }
  let start = Instant::now();
  let raw = with_timeout(
    opts.timeout_ms,
    db.query_table(table, opts.limit, opts.offset, where_, order_by, extras),
  )
  .await?;
  let mut payload = raw_to_payload(&raw, opts.limit, opts.max_bytes)?;
  payload["elapsed_ms"] = json!(start.elapsed().as_millis());
  payload["limit"] = json!(opts.limit);
  payload["offset"] = json!(opts.offset);
  let returned = payload["row_count"].as_u64().unwrap_or(0) as usize;
  if raw.total > opts.offset + returned {
    payload["next_offset"] = json!(opts.offset + returned);
  }
  Ok(ok(payload))
}

async fn count(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let where_ = params.get("where").and_then(|v| v.as_str()).unwrap_or("");
  ensure_count_sql(table, where_)?;
  let (_resolved, db) = open(flags)?;
  let total = with_timeout(opts.timeout_ms, db.table_row_count(table, where_)).await?;
  Ok(ok(json!({ "table": table, "row_count": total })))
}

async fn sample(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let (_resolved, db) = open(flags)?;
  let sql = build_sample_sql(db.as_ref(), table, opts.limit);
  if opts.dry_run {
    return Ok(ok(json!({ "dry_run": true, "sql": sql })));
  }
  let start = Instant::now();
  let raw = with_timeout(opts.timeout_ms, db.query(&sql, opts.limit, 0)).await?;
  let mut payload = raw_to_payload(&raw, opts.limit, opts.max_bytes)?;
  payload["elapsed_ms"] = json!(start.elapsed().as_millis());
  payload["sql"] = json!(sql);
  Ok(ok(payload))
}

async fn profile_column(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  let table = param_str(params, "table")?;
  let column = param_str(params, "column")?;
  let (_resolved, db) = open(flags)?;
  let table_sql = db.quote_table_ref(table);
  let col_sql = db.quote(column);
  let stats_sql = format!(
    "SELECT COUNT(*) AS total, COUNT({col_sql}) AS non_null, \
     COUNT(*) - COUNT({col_sql}) AS nulls, COUNT(DISTINCT {col_sql}) AS distinct_count, \
     MIN({col_sql}) AS min, MAX({col_sql}) AS max FROM {table_sql}"
  );
  let dist_sql = format!(
    "SELECT {col_sql} AS value, COUNT(*) AS count FROM {table_sql} \
     GROUP BY 1 ORDER BY 2 DESC LIMIT 20"
  );
  if opts.dry_run {
    return Ok(ok(
      json!({ "dry_run": true, "stats_sql": stats_sql, "dist_sql": dist_sql }),
    ));
  }
  let stats = with_timeout(opts.timeout_ms, db.query(&stats_sql, 0, 0)).await?;
  let dist = with_timeout(opts.timeout_ms, db.query(&dist_sql, 0, 0)).await?;
  Ok(ok(json!({
    "table": table,
    "column": column,
    "stats": raw_to_payload(&stats, 10, opts.max_bytes)?,
    "distribution": raw_to_payload(&dist, 20, opts.max_bytes)?,
  })))
}

async fn find(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let value = param_str(params, "value")?;
  let path = params.get("path").and_then(|v| v.as_str()).unwrap_or("");
  let (_resolved, db) = open(flags)?;
  if db.capabilities().contains(connector::dialect::Caps::FIND) {
    let raw = with_timeout(opts.timeout_ms, db.find(value, path)).await?;
    return Ok(ok(raw_to_payload(&raw, opts.limit, opts.max_bytes)?));
  }

  let metadata = with_timeout(opts.timeout_ms, db.all_columns()).await?;
  let needle = value.to_ascii_lowercase();
  let mut hits = Vec::new();
  for table in metadata {
    let table_ref = if table.database.is_empty() {
      table.table.clone()
    } else {
      format!("{}.{}", table.database, table.table)
    };
    for (col, _) in table.columns {
      let sql = format!(
        "SELECT * FROM {} WHERE LOWER(CAST({} AS VARCHAR)) LIKE {} LIMIT {}",
        db.quote_table_ref(&table_ref),
        db.quote(&col),
        quote_literal(&format!("%{needle}%")),
        opts.limit.min(20)
      );
      if let Ok(raw) = db.query(&sql, opts.limit.min(20), 0).await
        && raw.batch.num_rows() > 0
      {
        hits.push(json!({
          "table": table.table,
          "column": col,
          "matches": raw_to_payload(&raw, opts.limit.min(20), opts.max_bytes)?,
        }));
      }
      if hits.len() >= 50 {
        break;
      }
    }
    if hits.len() >= 50 {
      break;
    }
  }
  Ok(ok(
    json!({ "value": value, "hits": hits, "truncated": hits.len() >= 50 }),
  ))
}

async fn functions(flags: &ConnFlags, opts: &SessionOpts) -> anyhow::Result<Value> {
  let (_resolved, db) = open(flags)?;
  let fns = with_timeout(opts.timeout_ms, db.functions()).await?;
  Ok(ok(json!({ "functions": fns })))
}

async fn files(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let path = params.get("path").and_then(|v| v.as_str()).unwrap_or("");
  let (resolved, db) = open(flags)?;
  let list_path = if path.is_empty() {
    resolved.path.clone().unwrap_or_default()
  } else {
    path.to_string()
  };
  let raw = with_timeout(opts.timeout_ms, db.list_files(&list_path)).await?;
  Ok(ok(raw_to_payload(
    &raw,
    opts.limit.max(1000),
    opts.max_bytes,
  )?))
}

async fn export(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let sql = param_sql(params)?;
  let file = param_str(params, "file")?;
  let format = params
    .get("export_format")
    .or_else(|| params.get("format"))
    .and_then(|v| v.as_str())
    .map(|s| s.to_string())
    .unwrap_or_else(|| file.rsplit('.').next().unwrap_or("csv").to_string());
  let statements = prepare_sql(&sql, opts)?;
  if statements.len() != 1 {
    anyhow::bail!("export expects a single SQL statement");
  }
  if opts.dry_run {
    return Ok(ok(
      json!({ "dry_run": true, "sql": statements[0], "file": file, "format": format }),
    ));
  }
  let (_resolved, db) = open(flags)?;
  with_timeout(
    opts.timeout_ms.max(120_000),
    db.export(
      &statements[0],
      file,
      &format,
      &ExportOptions::default(),
      None,
    ),
  )
  .await?;
  Ok(ok(json!({ "file": file, "format": format })))
}

async fn drop_table(
  flags: &ConnFlags,
  opts: &SessionOpts,
  params: &Value,
) -> anyhow::Result<Value> {
  if !opts.writes_allowed() {
    anyhow::bail!("drop-table requires --allow-write");
  }
  let table = param_str(params, "table")?;
  let schema = params.get("schema").and_then(|v| v.as_str());
  if opts.dry_run {
    return Ok(ok(
      json!({ "dry_run": true, "table": table, "schema": schema }),
    ));
  }
  let (_resolved, db) = open(flags)?;
  let msg = with_timeout(opts.timeout_ms, db.drop_table(schema, table)).await?;
  Ok(ok(json!({ "dropped": table, "message": msg })))
}

async fn explain(flags: &ConnFlags, opts: &SessionOpts, params: &Value) -> anyhow::Result<Value> {
  let sql = param_sql(params)?;
  let analyze = params
    .get("analyze")
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let (_resolved, db) = open(flags)?;
  let sql = bind_sql_params(&sql, params, db.dialect())?;
  let explain_sql = build_explain_sql(&sql, db.dialect(), analyze);
  if !opts.writes_allowed() {
    ensure_read_only(&sql).map_err(|e| anyhow::anyhow!(e))?;
    if analyze {
      ensure_read_only(&explain_sql).map_err(|e| anyhow::anyhow!(e))?;
    }
  }
  if opts.dry_run {
    return Ok(ok(json!({ "dry_run": true, "sql": explain_sql })));
  }
  let start = Instant::now();
  let raw = with_timeout(opts.timeout_ms, db.query(&explain_sql, 0, 0)).await?;
  let mut payload = raw_to_payload(&raw, opts.limit.max(500), opts.max_bytes)?;
  payload["elapsed_ms"] = json!(start.elapsed().as_millis());
  payload["sql"] = json!(explain_sql);
  Ok(ok(payload))
}

pub fn merge_mcp_flags(defaults: &ConnFlags, params: &Value) -> ConnFlags {
  let mut flags = ConnFlags::from_json(params);
  flags.merge_from(defaults);
  flags
}

pub fn session_from_params(base: &SessionOpts, params: &Value) -> SessionOpts {
  let mut opts = base.clone();
  if let Some(limit) = params.get("limit").and_then(|v| v.as_u64()) {
    opts.limit = (limit as usize).clamp(1, 10_000);
  }
  if let Some(offset) = params.get("offset").and_then(|v| v.as_u64()) {
    opts.offset = offset as usize;
  }
  if let Some(timeout) = params.get("timeout_ms").and_then(|v| v.as_u64()) {
    opts.timeout_ms = timeout;
  }
  if params.get("read_only").and_then(|v| v.as_bool()) == Some(true) {
    opts.read_only = true;
  }
  if let Some(allow_write) = params.get("allow_write").and_then(|v| v.as_bool()) {
    opts.allow_write = allow_write;
  }
  if let Some(dry_run) = params.get("dry_run").and_then(|v| v.as_bool()) {
    opts.dry_run = dry_run;
  }
  opts
}

fn quote_guard_table(table: &str) -> String {
  table
    .split('.')
    .map(|part| format!("\"{}\"", part.replace('"', "\"\"")))
    .collect::<Vec<_>>()
    .join(".")
}

fn ensure_browse_sql(
  table: &str,
  where_: &str,
  order_by: &str,
  extras: &str,
) -> anyhow::Result<()> {
  let table_sql = quote_guard_table(table);
  let extras = extras.trim();
  let mut sql = if extras.is_empty() {
    format!("SELECT * FROM {table_sql}")
  } else {
    format!("SELECT *{extras} FROM {table_sql}")
  };
  if !where_.trim().is_empty() {
    sql = format!("{sql} WHERE {where_}");
  }
  if !order_by.trim().is_empty() {
    sql = format!("{sql} ORDER BY {order_by}");
  }
  ensure_single_read_sql(&sql).map_err(|e| anyhow::anyhow!(e))
}

fn ensure_count_sql(table: &str, where_: &str) -> anyhow::Result<()> {
  let table_sql = quote_guard_table(table);
  let mut sql = format!("SELECT COUNT(*) AS num FROM {table_sql}");
  if !where_.trim().is_empty() {
    sql = format!("{sql} WHERE {where_}");
  }
  ensure_single_read_sql(&sql).map_err(|e| anyhow::anyhow!(e))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn read_only_session_ignores_read_only_false() {
    let base = SessionOpts {
      read_only: true,
      allow_write: false,
      ..SessionOpts::default()
    };
    let loosened = session_from_params(&base, &json!({ "read_only": false }));
    assert!(loosened.read_only);
    assert!(!loosened.writes_allowed());

    let writable = session_from_params(&base, &json!({ "allow_write": true }));
    assert!(writable.writes_allowed());

    let tightened = session_from_params(
      &SessionOpts {
        read_only: false,
        ..SessionOpts::default()
      },
      &json!({ "read_only": true }),
    );
    assert!(tightened.read_only);
    assert!(!tightened.writes_allowed());
  }

  #[test]
  fn browse_and_count_reject_stacked_filters() {
    assert!(ensure_browse_sql("items", "1=1; DELETE FROM items", "", "").is_err());
    assert!(ensure_browse_sql("items", "id = 1", "id; DELETE FROM items", "").is_err());
    assert!(ensure_count_sql("items", "1=1; DELETE FROM items").is_err());
    assert!(ensure_browse_sql("items", "id = 1", "id", "").is_ok());
    assert!(ensure_count_sql("items", "id = 1").is_ok());
  }
}
