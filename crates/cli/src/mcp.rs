use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
  CallToolResult, ContentBlock, GetPromptRequestParams, GetPromptResponse, GetPromptResult,
  Implementation, ListPromptsResult, ListResourceTemplatesResult, ListResourcesResult,
  PaginatedRequestParams, Prompt, PromptMessage, ReadResourceRequestParams, ReadResourceResponse,
  ReadResourceResult, Resource, ResourceContents, ResourceTemplate, Role, ServerCapabilities,
  ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{
  ErrorData as McpError, RoleServer, ServerHandler, ServiceExt, tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::conn::ConnFlags;
use crate::ops::{self, SessionOpts};
use crate::output::{OutputFormat, render_value};

#[derive(Clone)]
pub struct McpServer {
  pub defaults: ConnFlags,
  pub session: SessionOpts,
  tool_router: ToolRouter<Self>,
}

impl McpServer {
  pub fn new(defaults: ConnFlags, session: SessionOpts) -> Self {
    Self {
      defaults,
      session,
      tool_router: Self::tool_router(),
    }
  }

  pub async fn serve_stdio(self) -> anyhow::Result<()> {
    let running = self
      .serve(rmcp::transport::stdio())
      .await
      .map_err(|err| anyhow::anyhow!("MCP initialize failed: {err}"))?;
    running.waiting().await?;
    Ok(())
  }

  async fn run_tool<T: Serialize>(&self, command: &str, args: T) -> CallToolResult {
    let args = serde_json::to_value(args).unwrap_or_else(|_| json!({}));
    let flags = ops::merge_mcp_flags(&self.defaults, &args);
    let session = ops::session_from_params(&self.session, &args);
    let result = ops::dispatch(command, &flags, &session, &args).await;
    let is_error = result.get("ok").and_then(|v| v.as_bool()) == Some(false);
    let format = args
      .get("format")
      .and_then(|v| v.as_str())
      .and_then(|s| OutputFormat::parse(s).ok())
      .unwrap_or(OutputFormat::Json);
    let text = render_value(&result, format).unwrap_or_else(|_| result.to_string());
    let mut tool_result = if is_error {
      CallToolResult::error(vec![ContentBlock::text(text)])
    } else {
      CallToolResult::success(vec![ContentBlock::text(text)])
    };
    tool_result.structured_content = Some(result);
    tool_result
  }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
struct SessionArgs {
  /// Saved desktop connection id/name or CLI profile
  connection: Option<String>,
  /// Connection URL
  url: Option<String>,
  dialect: Option<String>,
  path: Option<String>,
  host: Option<String>,
  port: Option<String>,
  database: Option<String>,
  username: Option<String>,
  password: Option<String>,
  limit: Option<u64>,
  offset: Option<u64>,
  timeout_ms: Option<u64>,
  read_only: Option<bool>,
  allow_write: Option<bool>,
  dry_run: Option<bool>,
  format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct SqlArgs {
  #[serde(flatten)]
  session: SessionArgs,
  sql: String,
  params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct TableArgs {
  #[serde(flatten)]
  session: SessionArgs,
  table: String,
  schema: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct BrowseArgs {
  #[serde(flatten)]
  session: SessionArgs,
  table: String,
  r#where: Option<String>,
  order_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct CountArgs {
  #[serde(flatten)]
  session: SessionArgs,
  table: String,
  r#where: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct SampleArgs {
  #[serde(flatten)]
  session: SessionArgs,
  table: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct ProfileColumnArgs {
  #[serde(flatten)]
  session: SessionArgs,
  table: String,
  column: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct FindArgs {
  #[serde(flatten)]
  session: SessionArgs,
  value: String,
  path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct FilesArgs {
  #[serde(flatten)]
  session: SessionArgs,
  path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct ExportArgs {
  #[serde(flatten)]
  session: SessionArgs,
  sql: String,
  file: String,
  export_format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct DropTableArgs {
  #[serde(flatten)]
  session: SessionArgs,
  table: String,
  schema: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct ExplainArgs {
  #[serde(flatten)]
  session: SessionArgs,
  sql: String,
  analyze: Option<bool>,
  params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct SearchSchemaArgs {
  #[serde(flatten)]
  session: SessionArgs,
  pattern: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct ExpandTemplateArgs {
  #[serde(flatten)]
  session: SessionArgs,
  sql: String,
  vars: Option<Value>,
}

#[tool_router]
impl McpServer {
  #[tool(
    name = "duckling_doctor",
    description = "Check CLI config, profiles, and optional connection health.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_doctor(&self, Parameters(args): Parameters<SessionArgs>) -> CallToolResult {
    self.run_tool("doctor", args).await
  }

  #[tool(
    name = "duckling_list_dialects",
    description = "List supported Duckling dialects.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_dialects(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("dialects", args).await
  }

  #[tool(
    name = "duckling_test_connection",
    description = "Open a connection and run a lightweight health check.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_test_connection(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("test", args).await
  }

  #[tool(
    name = "duckling_capabilities",
    description = "Show dialect capability flags.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_capabilities(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("capabilities", args).await
  }

  #[tool(
    name = "duckling_list_databases",
    description = "List databases or schemas.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_databases(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("databases", args).await
  }

  #[tool(
    name = "duckling_schema",
    description = "Return the full schema tree.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_schema(&self, Parameters(args): Parameters<SessionArgs>) -> CallToolResult {
    self.run_tool("schema", args).await
  }

  #[tool(
    name = "duckling_list_tables",
    description = "List tables, views, and files.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_tables(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("tables", args).await
  }

  #[tool(
    name = "duckling_describe_table",
    description = "Describe a table: columns, row count, indexes, relations, and DDL.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_describe_table(
    &self,
    Parameters(args): Parameters<TableArgs>,
  ) -> CallToolResult {
    self.run_tool("describe", args).await
  }

  #[tool(
    name = "duckling_all_columns",
    description = "Return schema metadata useful for column discovery.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_all_columns(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("all_columns", args).await
  }

  #[tool(
    name = "duckling_list_indexes",
    description = "List indexes for a table.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_indexes(&self, Parameters(args): Parameters<TableArgs>) -> CallToolResult {
    self.run_tool("indexes", args).await
  }

  #[tool(
    name = "duckling_show_create",
    description = "Show CREATE TABLE or view DDL.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_show_create(&self, Parameters(args): Parameters<TableArgs>) -> CallToolResult {
    self.run_tool("show_create", args).await
  }

  #[tool(
    name = "duckling_related_tables",
    description = "List foreign-key neighbors and join columns for a table.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_related_tables(
    &self,
    Parameters(args): Parameters<TableArgs>,
  ) -> CallToolResult {
    self.run_tool("related_tables", args).await
  }

  #[tool(
    name = "duckling_search_schema",
    description = "Search table names, column names, and comments.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_search_schema(
    &self,
    Parameters(args): Parameters<SearchSchemaArgs>,
  ) -> CallToolResult {
    self.run_tool("search_schema", args).await
  }

  #[tool(
    name = "duckling_query",
    description = "Run read-only SQL. Writes are rejected even if allow_write is true; use duckling_execute for writes. Optional params bind ? placeholders.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_query(&self, Parameters(args): Parameters<SqlArgs>) -> CallToolResult {
    self.run_tool("query_read", args).await
  }

  #[tool(
    name = "duckling_execute",
    description = "Run write or DDL SQL. Requires allow_write=true. Optional params bind ? placeholders.",
    annotations(destructive_hint = true)
  )]
  async fn duckling_execute(&self, Parameters(args): Parameters<SqlArgs>) -> CallToolResult {
    self.run_tool("execute", args).await
  }

  #[tool(
    name = "duckling_browse_table",
    description = "Browse a table with optional where/order_by and pagination.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_browse_table(
    &self,
    Parameters(args): Parameters<BrowseArgs>,
  ) -> CallToolResult {
    self.run_tool("browse", args).await
  }

  #[tool(
    name = "duckling_row_count",
    description = "Count rows in a table.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_row_count(&self, Parameters(args): Parameters<CountArgs>) -> CallToolResult {
    self.run_tool("count", args).await
  }

  #[tool(
    name = "duckling_sample",
    description = "Return a dialect-aware sample of table rows.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_sample(&self, Parameters(args): Parameters<SampleArgs>) -> CallToolResult {
    self.run_tool("sample", args).await
  }

  #[tool(
    name = "duckling_profile_column",
    description = "Compute column stats and top values.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_profile_column(
    &self,
    Parameters(args): Parameters<ProfileColumnArgs>,
  ) -> CallToolResult {
    self.run_tool("profile_column", args).await
  }

  #[tool(
    name = "duckling_find",
    description = "Search for a value across tables or files.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_find(&self, Parameters(args): Parameters<FindArgs>) -> CallToolResult {
    self.run_tool("find", args).await
  }

  #[tool(
    name = "duckling_list_functions",
    description = "List SQL functions for the connection.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_functions(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("functions", args).await
  }

  #[tool(
    name = "duckling_list_files",
    description = "List files for folder/quack connections.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_files(&self, Parameters(args): Parameters<FilesArgs>) -> CallToolResult {
    self.run_tool("files", args).await
  }

  #[tool(
    name = "duckling_export",
    description = "Export a query to csv/tsv/json/parquet/xlsx."
  )]
  async fn duckling_export(&self, Parameters(args): Parameters<ExportArgs>) -> CallToolResult {
    self.run_tool("export", args).await
  }

  #[tool(
    name = "duckling_drop_table",
    description = "Drop a table. Requires allow_write=true.",
    annotations(destructive_hint = true)
  )]
  async fn duckling_drop_table(
    &self,
    Parameters(args): Parameters<DropTableArgs>,
  ) -> CallToolResult {
    self.run_tool("drop_table", args).await
  }

  #[tool(
    name = "duckling_format_sql",
    description = "Format SQL text.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_format_sql(&self, Parameters(args): Parameters<SqlArgs>) -> CallToolResult {
    self.run_tool("format", args).await
  }

  #[tool(
    name = "duckling_explain",
    description = "Run EXPLAIN for a statement. Optional params bind ? placeholders.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_explain(&self, Parameters(args): Parameters<ExplainArgs>) -> CallToolResult {
    self.run_tool("explain", args).await
  }

  #[tool(
    name = "duckling_validate_sql",
    description = "Split and classify SQL as read, write, or unknown without connecting.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_validate_sql(&self, Parameters(args): Parameters<SqlArgs>) -> CallToolResult {
    self.run_tool("validate_sql", args).await
  }

  #[tool(
    name = "duckling_session",
    description = "Show the current connection summary and session limits. Secrets are omitted.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_session(&self, Parameters(args): Parameters<SessionArgs>) -> CallToolResult {
    self.run_tool("session", args).await
  }

  #[tool(
    name = "duckling_query_history",
    description = "Read recent desktop query history from workspace.json.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_query_history(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("query_history", args).await
  }

  #[tool(
    name = "duckling_list_saved_queries",
    description = "Read saved desktop SQL bookmarks from workspace.json.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_saved_queries(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("saved_queries", args).await
  }

  #[tool(
    name = "duckling_analyze_template",
    description = "Analyze SQL template placeholders and @vars.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_analyze_template(
    &self,
    Parameters(args): Parameters<SqlArgs>,
  ) -> CallToolResult {
    self.run_tool("template_analyze", args).await
  }

  #[tool(
    name = "duckling_expand_template",
    description = "Expand a SQL template into statements.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_expand_template(
    &self,
    Parameters(args): Parameters<ExpandTemplateArgs>,
  ) -> CallToolResult {
    self.run_tool("template_expand", args).await
  }

  #[tool(
    name = "duckling_list_profiles",
    description = "List named CLI connection profiles and saved desktop connections (secrets omitted).",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_profiles(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("profile_list", args).await
  }

  #[tool(
    name = "duckling_list_connections",
    description = "List saved desktop connections and CLI profiles. Pass connection on later tools.",
    annotations(read_only_hint = true)
  )]
  async fn duckling_list_connections(
    &self,
    Parameters(args): Parameters<SessionArgs>,
  ) -> CallToolResult {
    self.run_tool("connection_list", args).await
  }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for McpServer {
  fn get_info(&self) -> ServerConfig {
    ServerConfig::new(
      ServerCapabilities::builder()
        .enable_tools()
        .enable_resources()
        .enable_prompts()
        .build(),
    )
    .with_server_info(Implementation::new(crate::CLI_NAME, crate::CLI_VERSION))
    .with_instructions(
      "Duckling MCP server. Start with duckling_list_connections, then pass connection on later tools. Search with duckling_search_schema, inspect duckling_describe_table / duckling_related_tables, then run read-only SQL with duckling_query. Writes and DDL use duckling_execute with allow_write=true. duckling_query never writes. Logs go to stderr.",
    )
  }

  async fn list_resources(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
  ) -> Result<ListResourcesResult, McpError> {
    Ok(ListResourcesResult::with_all_items(resource_defs()))
  }

  async fn list_resource_templates(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
  ) -> Result<ListResourceTemplatesResult, McpError> {
    Ok(ListResourceTemplatesResult::with_all_items(vec![
      ResourceTemplate::new("duckling://table/{table}", "table")
        .with_mime_type("application/json")
        .with_description(
          "Describe one table. Optional query: connection, schema. Example: duckling://table/items?connection=Demo",
        ),
    ]))
  }

  async fn read_resource(
    &self,
    request: ReadResourceRequestParams,
    _context: RequestContext<RoleServer>,
  ) -> Result<ReadResourceResponse, McpError> {
    let uri = request.uri;
    let (path, query) = split_resource_uri(&uri);
    let mut flags = self.defaults.clone();
    if let Some(connection) = query.get("connection") {
      flags.connection = Some(connection.clone());
    }
    let (command, params) = if path == "duckling://dialects" {
      ("dialects", json!({}))
    } else if path == "duckling://schema" || path == "duckling://columns" {
      ("schema", json!({}))
    } else if path == "duckling://tables" {
      ("tables", json!({}))
    } else if let Some(table) = path.strip_prefix("duckling://table/") {
      let table = percent_decode(table);
      if table.is_empty() {
        return Err(McpError::resource_not_found(
          format!("unknown resource '{uri}'"),
          None,
        ));
      }
      (
        "describe",
        json!({
          "table": table,
          "schema": query.get("schema"),
        }),
      )
    } else {
      return Err(McpError::resource_not_found(
        format!("unknown resource '{uri}'"),
        None,
      ));
    };
    let result = ops::dispatch(command, &flags, &self.session, &params).await;
    let text = serde_json::to_string_pretty(&result).unwrap_or_else(|_| result.to_string());
    Ok(
      ReadResourceResult::new(vec![
        ResourceContents::text(text, uri).with_mime_type("application/json"),
      ])
      .into(),
    )
  }

  async fn list_prompts(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
  ) -> Result<ListPromptsResult, McpError> {
    Ok(ListPromptsResult::with_all_items(prompt_defs()))
  }

  async fn get_prompt(
    &self,
    request: GetPromptRequestParams,
    _context: RequestContext<RoleServer>,
  ) -> Result<GetPromptResponse, McpError> {
    let text = match request.name.as_str() {
      "explore_database" => {
        "Explore the connected database: call duckling_search_schema or duckling_list_tables, then duckling_describe_table for relevant tables, then duckling_query with a bounded SELECT. duckling_query is always read-only."
      }
      "profile_table" => {
        "Profile a table: duckling_describe_table, duckling_list_indexes, duckling_related_tables, duckling_row_count, duckling_sample, then duckling_profile_column for interesting columns."
      }
      "write_safe_query" => {
        "Write a read-only SQL query for the user's question. Use duckling_validate_sql, duckling_format_sql, then duckling_explain, then duckling_query with a limit. Writes use duckling_execute with allow_write=true only when the user explicitly asks."
      }
      "inspect_relations" => {
        "Inspect table relationships: duckling_describe_table, duckling_related_tables, and duckling_show_create. Use the returned join columns before writing a JOIN query with duckling_query."
      }
      other => {
        return Err(McpError::invalid_params(
          format!("unknown prompt '{other}'"),
          None,
        ));
      }
    };
    Ok(
      GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
        .with_description(request.name)
        .into(),
    )
  }
}

fn resource_defs() -> Vec<Resource> {
  vec![
    Resource::new("duckling://dialects", "dialects")
      .with_mime_type("application/json")
      .with_description("Supported dialects"),
    Resource::new("duckling://schema", "schema")
      .with_mime_type("application/json")
      .with_description("Schema tree for the default connection"),
    Resource::new("duckling://tables", "tables")
      .with_mime_type("application/json")
      .with_description("Tables for the default connection"),
    Resource::new("duckling://columns", "columns")
      .with_mime_type("application/json")
      .with_description("Schema tree including columns when available"),
  ]
}

fn prompt_defs() -> Vec<Prompt> {
  vec![
    Prompt::new(
      "explore_database",
      Some("Explore tables and write a first read-only query"),
      None,
    ),
    Prompt::new(
      "profile_table",
      Some("Profile a table with sample, counts, and column stats"),
      None,
    ),
    Prompt::new(
      "write_safe_query",
      Some("Draft, explain, and run a bounded read-only query"),
      None,
    ),
    Prompt::new(
      "inspect_relations",
      Some("Inspect foreign keys, indexes, and join columns"),
      None,
    ),
  ]
}

fn split_resource_uri(uri: &str) -> (String, std::collections::BTreeMap<String, String>) {
  let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
  let mut params = std::collections::BTreeMap::new();
  for pair in query.split('&').filter(|part| !part.is_empty()) {
    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
    params.insert(percent_decode(key), percent_decode(value));
  }
  (path.to_string(), params)
}

fn percent_decode(value: &str) -> String {
  let bytes = value.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      if let Ok(hex) = u8::from_str_radix(&value[i + 1..i + 3], 16) {
        out.push(hex);
        i += 3;
        continue;
      }
    }
    if bytes[i] == b'+' {
      out.push(b' ');
    } else {
      out.push(bytes[i]);
    }
    i += 1;
  }
  String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn registers_mcp_tools() {
    let names: Vec<_> = McpServer::tool_router()
      .list_all()
      .into_iter()
      .map(|tool| tool.name.to_string())
      .collect();
    assert!(names.len() >= 20);
    assert!(names.iter().any(|name| name == "duckling_query"));
    assert!(names.iter().any(|name| name == "duckling_execute"));
    assert!(names.iter().any(|name| name == "duckling_list_connections"));
    let query = McpServer::tool_router()
      .list_all()
      .into_iter()
      .find(|tool| tool.name == "duckling_query")
      .unwrap();
    assert_eq!(
      query
        .annotations
        .as_ref()
        .and_then(|item| item.read_only_hint),
      Some(true)
    );
  }

  #[test]
  fn parses_table_resource_query() {
    let (path, query) =
      split_resource_uri("duckling://table/items?connection=Demo%20DB&schema=main");
    assert_eq!(path, "duckling://table/items");
    assert_eq!(query.get("connection").map(String::as_str), Some("Demo DB"));
    assert_eq!(query.get("schema").map(String::as_str), Some("main"));
  }

  #[test]
  fn find_and_files_keep_path_after_roundtrip() {
    let find: FindArgs = serde_json::from_value(json!({
      "value": "alpha",
      "path": "/tmp/search",
      "connection": "Demo DB"
    }))
    .unwrap();
    let find_json = serde_json::to_value(&find).unwrap();
    assert_eq!(find_json["value"], "alpha");
    assert_eq!(find_json["path"], "/tmp/search");
    assert_eq!(find_json["connection"], "Demo DB");

    let files: FilesArgs = serde_json::from_value(json!({
      "path": "/tmp/data",
      "dialect": "folder"
    }))
    .unwrap();
    let files_json = serde_json::to_value(&files).unwrap();
    assert_eq!(files_json["path"], "/tmp/data");
    assert_eq!(files_json["dialect"], "folder");
  }
}
