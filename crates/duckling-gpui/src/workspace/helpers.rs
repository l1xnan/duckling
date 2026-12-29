
use duckling_core::payload::DialectPayload;
use gpui_kit::component::dock::PanelInfo;
use gpui_kit::component::input::InputState;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::SelectState;
use gpui_kit::component::tree::{TreeEntry, TreeItem, TreeState};
use gpui_kit::component::{
  h_flex, ActiveTheme as _, Icon, IconName, IndexPath,
};
use gpui_kit::component::list::ListItem;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{json, Value};

use crate::dialect_select::DialectSelectDelegate;
use crate::persist::SavedConnection;
use crate::runtime::Runtime;
use super::{
  window_tables, AppRuntime, ResultPanel, Workspace,
};

pub(in crate::workspace) use crate::dialect_icons::DIALECTS;

pub(in crate::workspace) fn default_port(dialect: &str) -> &'static str {
  match dialect {
    "mysql" | "mariadb" => "3306",
    "tidb" => "4000",
    "postgres" => "5432",
    "cockroachdb" => "26257",
    "clickhouse" => "8123",
    _ => "",
  }
}

pub(in crate::workspace) fn ssl_mode_dialect(dialect: &str) -> bool {
  matches!(dialect, "postgres" | "cockroachdb")
}

pub(in crate::workspace) fn total_pages(total: usize, page_size: usize, loaded: usize, page: usize) -> usize {
  let size = page_size.max(1);
  if total > 0 {
    total.div_ceil(size).max(1)
  } else if loaded >= size {
    page + 2
  } else {
    (page + 1).max(1)
  }
}

pub(in crate::workspace) fn dialect_select_for(
  window: &mut Window,
  cx: &mut App,
  dialect: &str,
) -> Entity<SelectState<DialectSelectDelegate>> {
  let ix = DIALECTS.iter().position(|item| *item == dialect).unwrap_or(0);
  cx.new(|cx| {
    SelectState::new(
      DialectSelectDelegate::new(),
      Some(IndexPath::new(ix)),
      window,
      cx,
    )
  })
}

pub(in crate::workspace) fn filled_input(
  window: &mut Window,
  cx: &mut App,
  value: impl Into<SharedString>,
) -> Entity<InputState> {
  let value = value.into();
  cx.new(|cx| {
    if value.is_empty() {
      InputState::new(window, cx)
    } else {
      InputState::new(window, cx).default_value(value)
    }
  })
}

pub(in crate::workspace) fn selected_dialect(
  state: &Entity<SelectState<DialectSelectDelegate>>,
  cx: &App,
) -> String {
  state
    .read(cx)
    .selected_value()
    .copied()
    .unwrap_or("duckdb")
    .to_string()
}

pub(in crate::workspace) fn masked_input(
  window: &mut Window,
  cx: &mut App,
  placeholder: impl Into<SharedString>,
) -> Entity<InputState> {
  cx.new(|cx| {
    let mut state = InputState::new(window, cx).placeholder(placeholder);
    state.set_masked(true, window, cx);
    state
  })
}

pub(in crate::workspace) fn with_workspace_window(
  window: &mut Window,
  cx: &mut App,
  f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>),
) {
  if let Some(ws) = super::workspace_for_window(window, cx) {
    ws.update(cx, |this, cx| f(this, window, cx));
  }
}

pub(in crate::workspace) fn looks_like_path(value: &str) -> bool {
  value.contains('\\') || value.contains('/')
}

pub(in crate::workspace) fn short_label(value: &str) -> String {
  if looks_like_path(value) {
    std::path::Path::new(value)
      .file_name()
      .and_then(|s| s.to_str())
      .unwrap_or(value)
      .to_string()
  } else {
    value.to_string()
  }
}

pub(in crate::workspace) use crate::sql::{flatten_sql, sql_preview};

pub(in crate::workspace) fn scratch_label(data_dir: &std::path::Path, id: &str) -> String {
  if let Ok(sql) = duckling_core::files::read_scratch_sql(data_dir, id) {
    let preview = sql_preview(&sql, 40);
    if !preview.is_empty() {
      return preview;
    }
  }
  rust_i18n::t!("app.scratch").to_string()
}

pub(in crate::workspace) fn table_panel_key(payload: &DialectPayload, table: &str) -> String {
  format!("{}:{table}", payload.connection_id.clone().unwrap_or_default())
}

pub(in crate::workspace) fn remember_open_table(
  payload: &DialectPayload,
  table: &str,
  panel: WeakEntity<ResultPanel>,
  window: &Window,
  cx: &mut App,
) {
  if let Some(store) = window_tables(window.window_handle().window_id(), cx) {
    if let Ok(mut map) = store.lock() {
      map.insert(table_panel_key(payload, table), panel);
    }
  }
}

pub(in crate::workspace) fn existing_table_panel(
  payload: &DialectPayload,
  table: &str,
  window: &Window,
  cx: &App,
) -> Option<Entity<ResultPanel>> {
  let store = window_tables(window.window_handle().window_id(), cx)?;
  let map = store.lock().ok()?;
  map.get(&table_panel_key(payload, table))?.upgrade()
}

pub(in crate::workspace) fn connection_label(conn: &SavedConnection) -> String {
  short_label(&conn.display_name)
}

pub(in crate::workspace) fn tab_label(panel_name: &str, info: &PanelInfo) -> String {
  if let Some(title) = info_string(info, "title") {
    if !title.trim().is_empty() {
      if panel_name == "ResultPanel" && info_string(info, "table").is_some() {
        return crate::tab_title::table_tab_title(&title);
      }
      return title;
    }
  }
  if let Some(path) = info_string(info, "file_path") {
    if let Some(name) = std::path::Path::new(&path).file_name().and_then(|s| s.to_str()) {
      return name.to_string();
    }
  }
  if let Some(sql) = info_string(info, "sql") {
    let preview = sql_preview(&sql, 40);
    if !preview.is_empty() {
      return preview;
    }
  }
  match panel_name {
    "WelcomePanel" => rust_i18n::t!("app.welcome").to_string(),
    "SqlPanel" => rust_i18n::t!("app.new_sql").to_string(),
    "ResultPanel" => rust_i18n::t!("app.query").to_string(),
    other => other.to_string(),
  }
}

pub(in crate::workspace) fn tab_icon(panel_name: &str) -> IconName {
  match panel_name {
    "SqlPanel" => IconName::FileText,
    "ResultPanel" => IconName::Inbox,
    _ => IconName::LayoutDashboard,
  }
}

pub(in crate::workspace) fn explorer_icon_element(
  id: &str,
  folder: bool,
  folder_expanded: bool,
  connections: &[SavedConnection],
) -> impl IntoElement {
  if let Some(conn_id) = id.strip_prefix("conn:") {
    if let Some(conn) = connections.iter().find(|conn| conn.id == conn_id) {
      return crate::dialect_icons::connection_icon(&conn.dialect).into_any_element();
    }
    return Icon::new(IconName::HardDrive).into_any_element();
  }
  let path = explorer_path_str(id).unwrap_or_default();
  let path_ref = path.as_str();
  if let Some(kind) = crate::reveal::explorer_id_node_type(id) {
    return crate::dialect_icons::tree_type_icon(kind, path_ref, folder && folder_expanded).into_any_element();
  }
  if let Some(kind) = legacy_explorer_node_kind(id, path_ref, folder) {
    return crate::dialect_icons::tree_type_icon(kind, path_ref, folder && folder_expanded).into_any_element();
  }
  Icon::new(explorer_icon(id, folder)).into_any_element()
}

fn legacy_explorer_node_kind(id: &str, path: &str, folder: bool) -> Option<&'static str> {
  if id.starts_with("table:") {
    if crate::reveal::is_browsable_data_file(path) {
      return std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|ext| match ext.to_ascii_lowercase().as_str() {
          "csv" | "tsv" => "csv",
          "parquet" => "parquet",
          "xlsx" => "xlsx",
          "json" | "jsonl" | "ndjson" => "json",
          _ => "file",
        });
    }
    return Some("table");
  }
  if id.starts_with("node:") {
    return Some(if folder { "path" } else { "schema" });
  }
  None
}

pub(in crate::workspace) fn explorer_icon(id: &str, folder: bool) -> IconName {
  if id.starts_with("conn:") {
    IconName::HardDrive
  } else if id.starts_with("fav:") || id.starts_with("section:favorites") {
    IconName::Star
  } else if id.starts_with("bookmark:") || id.starts_with("section:bookmarks") {
    IconName::BookOpen
  } else if id.starts_with("run:") || id.starts_with("section:history") {
    IconName::RotateCw
  } else if id.starts_with("scratch:") || id.starts_with("sql:") || id.starts_with("section:scratch") {
    IconName::FileText
  } else if folder || id.starts_with("folder:") {
    IconName::Folder
  } else if id.starts_with("node:") {
    IconName::Folder
  } else if id.starts_with("table:") {
    IconName::Inbox
  } else {
    IconName::File
  }
}

pub(in crate::workspace) fn explorer_path_str(id: &str) -> Option<String> {
  crate::reveal::parse_table_explorer_id(id)
    .or_else(|| crate::reveal::parse_node_explorer_id(id))
    .map(|(_, path)| path)
}

pub(in crate::workspace) fn panel_payload_dialect(info: &PanelInfo) -> Option<String> {
  let payload = info_panel_object(info)?.get("payload")?;
  payload.get("dialect")?.as_str().map(str::to_string)
}

pub(in crate::workspace) fn panel_connection_id(info: &PanelInfo) -> Option<String> {
  let payload = info_panel_object(info)?.get("payload")?;
  payload
    .get("connection_id")
    .and_then(|v| v.as_str())
    .map(str::to_string)
}

fn info_panel_object(info: &PanelInfo) -> Option<&serde_json::Map<String, Value>> {
  match info {
    PanelInfo::Panel(value) => value.as_object(),
    _ => None,
  }
}

pub(in crate::workspace) fn explorer_tree_item(
  ix: usize,
  entry: &TreeEntry,
  selected: bool,
  connections: &[SavedConnection],
  cx: &App,
) -> ListItem {
  let folder = entry.is_folder();
  ListItem::new(ix)
    .selected(selected)
    .overflow_hidden()
    .pl(px(8.) + px(14.) * entry.depth() as f32)
    .pr(px(8.))
    .child(
      h_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .items_center()
        .child(
          div()
            .w(px(14.))
            .h(px(14.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .when(folder, |this| {
              this.child(if entry.is_expanded() {
                IconName::ChevronDown
              } else {
                IconName::ChevronRight
              })
            }),
        )
        .child(
          div()
            .text_color(cx.theme().muted_foreground)
            .child(explorer_icon_element(
              entry.item().id.as_ref(),
              folder,
              entry.is_expanded(),
              connections,
            )),
        )
        .child(
          div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(entry.item().label.clone()),
        ),
    )
}

pub(in crate::workspace) fn file_dialect(dialect: &str) -> bool {
  matches!(dialect, "duckdb" | "sqlite" | "file" | "folder")
}

pub(in crate::workspace) fn payload_public(payload: &DialectPayload) -> Value {
  json!({
    "connection_id": payload.connection_id,
    "dialect": payload.dialect,
    "path": payload.path,
    "username": payload.username,
    "host": payload.host,
    "port": payload.port,
    "database": payload.database,
    "cwd": payload.cwd,
    "uri": payload.uri,
    "glob": payload.glob,
    "ssl_mode": payload.ssl_mode,
    "ssh_enabled": payload.ssh_enabled,
    "ssh_host": payload.ssh_host,
    "ssh_port": payload.ssh_port,
    "ssh_username": payload.ssh_username,
    "ssh_private_key_path": payload.ssh_private_key_path,
  })
}

pub(in crate::workspace) fn payload_from_info(info: &PanelInfo) -> Option<DialectPayload> {
  let PanelInfo::Panel(value) = info else {
    return None;
  };
  value
    .get("payload")
    .cloned()
    .and_then(|payload| serde_json::from_value(payload).ok())
}

pub(in crate::workspace) fn info_string(info: &PanelInfo, key: &str) -> Option<String> {
  let PanelInfo::Panel(value) = info else {
    return None;
  };
  value.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

pub(in crate::workspace) fn app_runtime(cx: &App) -> Runtime {
  cx.try_global::<AppRuntime>()
    .map(|runtime| runtime.0.clone())
    .unwrap_or_else(|| {
      crate::identity::init();
      Runtime::new(duckling_core::Engine::new(crate::identity::data_dir()))
    })
}

pub(in crate::workspace) fn normalize_connections(connections: &mut Vec<SavedConnection>) -> bool {
  let mut changed = false;
  let mut seen = std::collections::HashSet::new();
  connections.retain(|conn| {
    if let Some(path) = conn.payload().path {
      if !seen.insert(path) {
        changed = true;
        return false;
      }
    }
    true
  });
  for conn in connections.iter_mut() {
    if looks_like_path(&conn.display_name) {
      conn.display_name = short_label(&conn.display_name);
      changed = true;
    }
  }
  changed
}

pub(in crate::workspace) fn defer_workspace(
  window_id: WindowId,
  cx: &mut App,
  update: impl FnOnce(&mut Workspace, &mut Context<Workspace>) + 'static,
) {
  cx.defer(move |cx| {
    if let Some(ws) = super::workspace_for_id(window_id, cx) {
      ws.update(cx, update);
    }
  });
}

pub(in crate::workspace) fn form_payload(
  id: &str,
  dialect: &str,
  path: &str,
  host: &str,
  port: &str,
  database: &str,
  username: &str,
  password: &str,
  token: &str,
) -> DialectPayload {
  DialectPayload {
    connection_id: if id.is_empty() { None } else { Some(id.to_string()) },
    dialect: if dialect.is_empty() { "duckdb".into() } else { dialect.to_string() },
    path: nonempty(path),
    host: nonempty(host),
    port: nonempty(port),
    database: nonempty(database),
    username: nonempty(username),
    password: nonempty(password),
    token: nonempty(token),
    uri: nonempty(path).filter(|_| dialect == "quack"),
    ..Default::default()
  }
}

pub(in crate::workspace) fn nonempty(s: &str) -> Option<String> {
  let t = s.trim();
  if t.is_empty() { None } else { Some(t.to_string()) }
}

pub(in crate::workspace) fn item_matches(item: &TreeItem, query: &str) -> bool {
  item.label.to_lowercase().contains(query) || item.children.iter().any(|child| item_matches(child, query))
}

pub(in crate::workspace) fn sql_tree_items(node: &connector::utils::TreeNode) -> Vec<TreeItem> {
  fn convert(node: &connector::utils::TreeNode) -> TreeItem {
    let id = if node.path.ends_with(".sql") {
      format!("sql:{}", node.path)
    } else {
      format!("folder:{}", node.path)
    };
    let mut item = TreeItem::new(id, node.name.clone());
    if let Some(children) = &node.children {
      item = item.children(children.iter().map(convert).collect::<Vec<_>>());
    }
    item
  }
  if let Some(children) = &node.children {
    children.iter().map(convert).collect()
  } else {
    vec![convert(node)]
  }
}

pub(in crate::workspace) fn collect_sql_paths(folder: &str) -> Vec<String> {
  fn walk(node: &connector::utils::TreeNode, out: &mut Vec<String>) {
    if node.path.ends_with(".sql") {
      out.push(node.path.clone());
    }
    if let Some(children) = &node.children {
      for child in children {
        walk(child, out);
      }
    }
  }
  let mut out = Vec::new();
  if let Ok(node) = duckling_core::files::list_sql_dir(folder) {
    walk(&node, &mut out);
  }
  out
}

pub(in crate::workspace) fn apply_reveal_expansion(items: &mut [TreeItem], reveal_ids: &std::collections::HashSet<String>) {
  if reveal_ids.is_empty() {
    return;
  }
  for item in items {
    if reveal_ids.contains(item.id.as_ref()) {
      *item = item.clone().expanded(true);
    }
    apply_reveal_expansion(&mut item.children, reveal_ids);
  }
}

pub(in crate::workspace) fn collect_tree_expansion(state: &TreeState) -> std::collections::HashMap<String, bool> {
  let mut saved = std::collections::HashMap::new();
  let mut ix = 0;
  while let Some(entry) = state.entry(ix) {
    if entry.is_root() {
      collect_item_expansion(entry.item(), &mut saved);
    }
    ix += 1;
  }
  saved
}

fn collect_item_expansion(item: &TreeItem, saved: &mut std::collections::HashMap<String, bool>) {
  if item.is_folder() {
    saved.insert(item.id.to_string(), item.is_expanded());
  }
  for child in &item.children {
    collect_item_expansion(child, saved);
  }
}

pub(in crate::workspace) fn apply_saved_expansion(
  items: &mut [TreeItem],
  saved: &std::collections::HashMap<String, bool>,
) {
  if saved.is_empty() {
    return;
  }
  for item in items {
    if let Some(expanded) = saved.get(item.id.as_ref()) {
      if item.is_folder() {
        *item = item.clone().expanded(*expanded);
      }
    }
    apply_saved_expansion(&mut item.children, saved);
  }
}

pub(in crate::workspace) fn tree_from_node(node: &connector::utils::TreeNode, conn_id: String, expanded: bool) -> Vec<TreeItem> {
  fn convert(node: &connector::utils::TreeNode, conn_id: &str, expanded: bool) -> TreeItem {
    let id = crate::reveal::explorer_node_id(conn_id, node);
    let mut item = TreeItem::new(id, node.name.clone());
    if let Some(children) = &node.children {
      item = item
        .expanded(expanded)
        .children(children.iter().map(|c| convert(c, conn_id, expanded)).collect::<Vec<_>>());
    }
    item
  }
  if let Some(children) = &node.children {
    children.iter().map(|c| convert(c, &conn_id, expanded)).collect()
  } else {
    vec![convert(node, &conn_id, expanded)]
  }
}

pub(in crate::workspace) fn sidebar_row(
  id: impl Into<SharedString>,
  icon: impl IntoElement,
  label: String,
  cx: &App,
  on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + Send + Sync + 'static,
) -> AnyElement {
  ListItem::new(id.into())
    .overflow_hidden()
    .child(
      h_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .items_center()
        .child(div().text_color(cx.theme().muted_foreground).child(icon))
        .child(
          div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(label),
        ),
    )
    .on_click(on_click)
    .into_any_element()
}

#[cfg(test)]
mod tests {
  use super::{apply_saved_expansion, TreeItem};
  use std::collections::HashMap;

  #[test]
  fn saved_collapse_survives_a_default_expanded_rebuild() {
    let mut items = vec![
      TreeItem::new("conn:1", "files")
        .expanded(true)
        .child(TreeItem::new("node:1:/data", "data").expanded(true).child(TreeItem::new("table:1:/data/a.csv", "a.csv"))),
    ];
    let mut saved = HashMap::new();
    saved.insert("conn:1".into(), false);
    saved.insert("node:1:/data".into(), true);
    apply_saved_expansion(&mut items, &saved);
    assert!(!items[0].is_expanded());
    assert!(items[0].children[0].is_expanded());
  }

  #[test]
  fn unknown_nodes_keep_the_rebuild_default() {
    let mut items = vec![TreeItem::new("conn:2", "other").expanded(true).child(TreeItem::new("node:2:/x", "x"))];
    let saved = HashMap::new();
    apply_saved_expansion(&mut items, &saved);
    assert!(items[0].is_expanded());
  }
}
