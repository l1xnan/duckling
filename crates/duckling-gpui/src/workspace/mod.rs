use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use duckling_core::connection_registry::RegisterConnectionRequest;
use duckling_core::payload::DialectPayload;
use duckling_core::secret_store::ConnectionSecrets;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::dock::{
  panel_handle, register_panel, DockArea, DockEvent, DockLayout, DockPlacement, DockSkin,
  Panel, PanelId,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::AppMenuBar;
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tree::{TreeItem, TreeState};
use gpui_kit::component::{
  h_flex, h_resizable, resizable_panel, v_flex, ActiveTheme as _, IconName,
  Selectable as _, Sizable as _, TitleBar, WindowExt as _,
};
use gpui_kit::*;

use crate::actions::*;
use crate::model::SchemaCache;
use crate::persist::{
  load_durable, load_layout, load_settings, new_id, persist_merged, save_layout, AppSettings,
  DurableState, EditorViewState, SavedConnection, SshProfile, WorkspaceData,
};
use crate::runtime::Runtime;

mod connections;
mod helpers;
mod menus;
mod tab_menu;
mod metadata_panel;
mod result_panel;
mod sidebar;
mod sql_panel;
mod welcome;

pub use metadata_panel::MetadataPanel;
pub use result_panel::ResultPanel;
pub use sql_panel::SqlPanel;
pub(crate) use menus::{bind_keys, install_menus, open_hotkeys_dialog};
use helpers::*;
use welcome::WelcomePanel;

pub struct AppRuntime(pub Runtime);
impl Global for AppRuntime {}

pub struct SettingsWindowHandle(pub AnyWindowHandle);
impl Global for SettingsWindowHandle {}

#[derive(Clone)]
pub(crate) struct WorkspaceSnapshot {
  pub(crate) settings: AppSettings,
  pub(crate) connections: Vec<SavedConnection>,
  pub(crate) ssh_profiles: Vec<SshProfile>,
  pub(crate) active_id: Option<String>,
  pub(crate) schema_tree: Option<connector::utils::TreeNode>,
  pub(crate) where_history: Vec<String>,
  pub(crate) order_by_history: Vec<String>,
  pub(crate) data_dir: std::path::PathBuf,
}

struct WindowSlot {
  workspace: WeakEntity<Workspace>,
  snapshot: Mutex<Option<WorkspaceSnapshot>>,
  tables: Mutex<HashMap<String, WeakEntity<ResultPanel>>>,
  request_ids: Mutex<HashSet<String>>,
}

pub struct WorkspaceWindows {
  slots: HashMap<WindowId, WindowSlot>,
  settings_owner: Option<WindowId>,
  settings_window: Option<WindowId>,
}
impl Global for WorkspaceWindows {}

fn ensure_workspace_windows(cx: &mut App) {
  if cx.try_global::<WorkspaceWindows>().is_none() {
    cx.set_global(WorkspaceWindows {
      slots: HashMap::new(),
      settings_owner: None,
      settings_window: None,
    });
    cx.on_window_closed(|cx, id| {
      if cx.try_global::<WorkspaceWindows>().is_none() {
        return;
      }
      cx.update_global::<WorkspaceWindows, _>(|registry, _| {
        registry.slots.remove(&id);
        if registry.settings_window == Some(id) {
          registry.settings_window = None;
          registry.settings_owner = None;
        }
        if registry.settings_owner == Some(id) {
          registry.settings_owner = None;
        }
      });
    })
    .detach();
  }
}

pub(crate) fn register_workspace_window(
  window: &Window,
  workspace: WeakEntity<Workspace>,
  cx: &mut App,
) {
  ensure_workspace_windows(cx);
  let id = window.window_handle().window_id();
  cx.update_global::<WorkspaceWindows, _>(|registry, _| {
    registry.slots.insert(
      id,
      WindowSlot {
        workspace,
        snapshot: Mutex::new(None),
        tables: Mutex::new(HashMap::new()),
        request_ids: Mutex::new(HashSet::new()),
      },
    );
  });
}

pub(crate) fn remember_settings_owner(owner: WindowId, settings: WindowId, cx: &mut App) {
  ensure_workspace_windows(cx);
  cx.update_global::<WorkspaceWindows, _>(|registry, _| {
    registry.settings_owner = Some(owner);
    registry.settings_window = Some(settings);
  });
}

pub(crate) fn workspace_entities(cx: &App) -> Vec<Entity<Workspace>> {
  cx.try_global::<WorkspaceWindows>()
    .map(|registry| {
      registry
        .slots
        .values()
        .filter_map(|slot| slot.workspace.upgrade())
        .collect()
    })
    .unwrap_or_default()
}

pub(crate) fn workspace_for_id(id: WindowId, cx: &App) -> Option<Entity<Workspace>> {
  cx.try_global::<WorkspaceWindows>()?
    .slots
    .get(&id)?
    .workspace
    .upgrade()
}

pub(crate) fn current_workspace(cx: &App) -> Option<Entity<Workspace>> {
  let registry = cx.try_global::<WorkspaceWindows>()?;
  if let Some(active) = cx.active_window() {
    let id = active.window_id();
    if registry.settings_window == Some(id) {
      if let Some(owner) = registry.settings_owner {
        if let Some(ws) = workspace_for_id(owner, cx) {
          return Some(ws);
        }
      }
    }
    if let Some(ws) = workspace_for_id(id, cx) {
      return Some(ws);
    }
  }
  registry
    .slots
    .values()
    .find_map(|slot| slot.workspace.upgrade())
}

pub(crate) fn workspace_for_window(window: &Window, cx: &App) -> Option<Entity<Workspace>> {
  workspace_for_id(window.window_handle().window_id(), cx).or_else(|| current_workspace(cx))
}

fn slot_snapshot(slot: &WindowSlot) -> Option<WorkspaceSnapshot> {
  slot
    .snapshot
    .lock()
    .unwrap_or_else(|err| err.into_inner())
    .clone()
}

pub(crate) fn workspace_snapshot_for_id(id: WindowId, cx: &App) -> Option<WorkspaceSnapshot> {
  cx.try_global::<WorkspaceWindows>()?
    .slots
    .get(&id)
    .and_then(slot_snapshot)
}

pub(crate) fn current_workspace_snapshot(cx: &App) -> Option<WorkspaceSnapshot> {
  let registry = cx.try_global::<WorkspaceWindows>()?;
  if let Some(active) = cx.active_window() {
    let id = active.window_id();
    if registry.settings_window == Some(id) {
      if let Some(owner) = registry.settings_owner {
        if let Some(snapshot) = registry.slots.get(&owner).and_then(slot_snapshot) {
          return Some(snapshot);
        }
      }
    }
    if let Some(snapshot) = registry.slots.get(&id).and_then(slot_snapshot) {
      return Some(snapshot);
    }
  }
  registry.slots.values().find_map(slot_snapshot)
}

pub(crate) fn workspace_snapshot_for_window(window: &Window, cx: &App) -> Option<WorkspaceSnapshot> {
  workspace_snapshot_for_id(window.window_handle().window_id(), cx)
    .or_else(|| current_workspace_snapshot(cx))
}

pub(crate) fn read_workspace_snapshot(window_id: WindowId, cx: &App) -> Option<WorkspaceSnapshot> {
  workspace_snapshot_for_id(window_id, cx).or_else(|| current_workspace_snapshot(cx))
}

pub(in crate::workspace) fn window_tables(
  window_id: WindowId,
  cx: &App,
) -> Option<&Mutex<HashMap<String, WeakEntity<ResultPanel>>>> {
  cx.try_global::<WorkspaceWindows>()?
    .slots
    .get(&window_id)
    .map(|slot| &slot.tables)
}

pub(crate) fn register_window_request_id(window_id: WindowId, request_id: String, cx: &mut App) {
  if cx.try_global::<WorkspaceWindows>().is_some() {
    cx.update_global::<WorkspaceWindows, _>(|registry, _| {
      if let Some(slot) = registry.slots.get_mut(&window_id) {
        slot
          .request_ids
          .lock()
          .unwrap_or_else(|err| err.into_inner())
          .insert(request_id);
      }
    });
  }
}

pub(crate) fn unregister_window_request_id(window_id: WindowId, request_id: &str, cx: &mut App) {
  if cx.try_global::<WorkspaceWindows>().is_some() {
    cx.update_global::<WorkspaceWindows, _>(|registry, _| {
      if let Some(slot) = registry.slots.get_mut(&window_id) {
        slot
          .request_ids
          .lock()
          .unwrap_or_else(|err| err.into_inner())
          .remove(request_id);
      }
    });
  }
}

pub(crate) fn window_request_ids(window_id: WindowId, cx: &App) -> Vec<String> {
  cx.try_global::<WorkspaceWindows>()
    .and_then(|registry| registry.slots.get(&window_id))
    .map(|slot| {
      slot
        .request_ids
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .iter()
        .cloned()
        .collect()
    })
    .unwrap_or_default()
}

pub(crate) fn cancel_window_requests(window_id: WindowId, runtime: &Runtime, cx: &mut App) {
  let ids = crate::query_request::cancel_ids(window_request_ids(window_id, cx));
  for id in ids {
    unregister_window_request_id(window_id, &id, cx);
    let _ = runtime.engine.cancel(id);
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarPanel {
  Explorer,
  Favorites,
  Code,
  History,
  Tabs,
}

#[derive(Clone, Copy)]
pub(in crate::workspace) enum TreeHotkey {
  Rename,
  Properties,
  Editor,
  Refresh,
  Delete,
}

fn connection_id_from_explorer_id(id: &str) -> Option<String> {
  if let Some(conn_id) = id.strip_prefix("conn:") {
    return Some(conn_id.to_string());
  }
  if let Some(rest) = id.strip_prefix("table:").or_else(|| id.strip_prefix("node:")) {
    return rest.split_once(':').map(|(conn_id, _)| conn_id.to_string());
  }
  None
}

#[derive(Clone)]
enum CommandTarget {
  NewSql,
  AddConnection,
  Settings,
  Connection(String),
  Favorite(String),
  Bookmark(String),
  Run(String),
  SqlFile(String),
  Scratch(String),
  SchemaObject {
    conn_id: String,
    path: String,
    open_table: bool,
  },
}

pub struct Workspace {
  window_id: WindowId,
  pub(crate) runtime: Runtime,
  pub(crate) settings: AppSettings,
  connections: Vec<SavedConnection>,
  workspace: WorkspaceData,
  ssh_profiles: Vec<SshProfile>,
  editor_views: EditorViewState,
  persist_base: DurableState,
  active_id: Option<String>,
  schema: Arc<Mutex<SchemaCache>>,
  schema_tree: Option<connector::utils::TreeNode>,
  schema_trees: HashMap<String, connector::utils::TreeNode>,
  schema_cache: crate::schema_cache::SchemaCacheFile,
  explorer_tree: Entity<TreeState>,
  sql_tree: Entity<TreeState>,
  explorer_query: Entity<InputState>,
  explorer_focus: FocusHandle,
  sidebar_panel: SidebarPanel,
  sidebar_visible: bool,
  explorer_expanded: bool,
  has_scratch_sql: bool,
  reveal_ids: HashSet<String>,
  dock_area: Entity<DockArea>,
  _dock_skin: Rc<DockSkin>,
  app_menu_bar: Entity<AppMenuBar>,
  command_state: Entity<CommandState>,
  command_open: bool,
  command_targets: Vec<CommandTarget>,
  status: SharedString,
  last_sql: SharedString,
  last_rows: usize,
  last_elapsed: Option<u128>,
  last_request_id: Option<String>,
  selection_stats: SharedString,
  focus: FocusHandle,
  pending_open: Vec<String>,
  schema_refresh_gen: u64,
  _subscriptions: Vec<Subscription>,
}

impl Workspace {
  pub fn new(
    runtime: Runtime,
    pending_open: Vec<String>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    let persist_base = load_durable(&runtime.engine.data_dir);
    let settings = persist_base.settings.clone();
    runtime.engine.set_session_idle_ttl(settings.session_idle_secs);
    let mut connections = persist_base.connections.clone();
    let connections_changed = normalize_connections(&mut connections);
    let workspace = persist_base.workspace.clone();
    let ssh_profiles = persist_base.ssh_profiles.clone();
    let editor_views = persist_base.editor_views.clone();
    let explorer_tree = cx.new(|cx| TreeState::new(cx));
    let sql_tree = cx.new(|cx| TreeState::new(cx));
    let explorer_query = cx.new(|cx| InputState::new(window, cx).placeholder(rust_i18n::t!("app.search")));
    let explorer_focus = cx.focus_handle().tab_stop(true);
    let schema_cache = crate::schema_cache::load_schema_cache(&runtime.engine.data_dir);
    let schema_trees = crate::schema_cache::trees_for_connections(&schema_cache, &connections);
    let active_id = connections.first().map(|conn| conn.id.clone());
    let schema_tree = active_id.as_ref().and_then(|id| schema_trees.get(id).cloned());
    let workspace_view = cx.entity().downgrade();
    let mut dock_skin_slot = None;
    let dock_area = cx.new(|dock_cx| {
      let skin = DockSkin::new(dock_cx);
      dock_skin_slot = Some(skin.clone());
      let renderer = tab_menu::TabMenuSkin::new(skin, workspace_view);
      DockArea::new("main-dock", Some(1), window, dock_cx).with_renderer(renderer)
    });
    let dock_skin = dock_skin_slot.expect("dock skin");
    dock_skin.set_close_button_visible(true, cx);
    dock_skin.set_panel_style(gpui_kit::component::dock::PanelStyle::TabBar, cx);
    let app_menu_bar = AppMenuBar::new(cx);
    let command_state = cx.new(|cx| CommandState::new(window, cx));
    let focus = cx.focus_handle().tab_stop(true);

    let mut this = Self {
      window_id: window.window_handle().window_id(),
      runtime,
      settings,
      connections,
      workspace,
      ssh_profiles,
      editor_views,
      persist_base,
      active_id,
      schema: Arc::new(Mutex::new(SchemaCache::default())),
      schema_tree,
      schema_trees,
      schema_cache,
      explorer_tree,
      sql_tree,
      explorer_query,
      explorer_focus,
      sidebar_panel: SidebarPanel::Explorer,
      sidebar_visible: true,
      explorer_expanded: true,
      has_scratch_sql: false,
      reveal_ids: HashSet::new(),
      dock_area,
      _dock_skin: dock_skin,
      app_menu_bar,
      command_state,
      command_open: false,
      command_targets: Vec::new(),
      status: rust_i18n::t!("app.ready").to_string().into(),
      last_sql: "".into(),
      last_rows: 0,
      last_elapsed: None,
      last_request_id: None,
      selection_stats: "".into(),
      focus,
      pending_open,
      schema_refresh_gen: 0,
      _subscriptions: Vec::new(),
    };
    this._subscriptions.push(cx.subscribe(&this.explorer_query, |this, _, event, cx| {
      if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
        this.remember_search(cx);
        this.rebuild_explorer(cx);
        this.rebuild_sql_tree(cx);
      }
    }));
    this._subscriptions.push(cx.subscribe(&this.dock_area, |this, _, event: &DockEvent, cx| {
      if matches!(event, DockEvent::LayoutChanged) {
        this.save_layout_now(cx);
      }
    }));
    if connections_changed {
      this.persist_all();
    }
    crate::schema_cache::retain_connections(&mut this.schema_cache, &this.connections);
    this.register_saved_connections(cx);
    this.rebuild_explorer(cx);
    this.rebuild_sql_tree(cx);
    this.install_center(window, cx);
    this
  }

  fn snapshot(&self) -> WorkspaceSnapshot {
    WorkspaceSnapshot {
      settings: self.settings.clone(),
      connections: self.connections().to_vec(),
      ssh_profiles: self.ssh_profiles().to_vec(),
      active_id: self.active_id().map(str::to_string),
      schema_tree: self.schema_tree().cloned(),
      where_history: self.workspace.where_history.clone(),
      order_by_history: self.workspace.order_by_history.clone(),
      data_dir: self.data_dir(),
    }
  }

  pub(crate) fn publish_snapshot(&self, cx: &mut App) {
    if cx.try_global::<WorkspaceWindows>().is_none() {
      return;
    }
    let snapshot = self.snapshot();
    cx.update_global::<WorkspaceWindows, _>(|registry, _| {
      if let Some(slot) = registry.slots.get_mut(&self.window_id) {
        *slot.snapshot.lock().unwrap_or_else(|err| err.into_inner()) = Some(snapshot);
      }
    });
  }

  fn finish_startup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.publish_snapshot(cx);
    let restored = self.restore_layout(window, cx);
    if !restored {
      self.restore_scratch(window, cx);
    }
    self.schedule_schema_refresh(cx);
    self.publish_snapshot(cx);
  }

  pub(crate) fn data_dir(&self) -> std::path::PathBuf {
    self.runtime.engine.data_dir.clone()
  }

  pub(crate) fn connections(&self) -> &[SavedConnection] {
    &self.connections
  }

  pub(crate) fn active_id(&self) -> Option<&str> {
    self.active_id.as_deref()
  }

  pub(crate) fn schema_tree(&self) -> Option<&connector::utils::TreeNode> {
    self.schema_tree.as_ref()
  }

  pub(crate) fn ssh_profiles(&self) -> &[SshProfile] {
    &self.ssh_profiles
  }

  pub(crate) fn set_active_connection(&mut self, id: String, cx: &mut Context<Self>) {
    self.active_id = Some(id.clone());
    if let Some(tree) = self.schema_trees.get(&id).cloned() {
      self.schema_tree = Some(tree);
      self.rebuild_explorer(cx);
    }
    self.refresh_schema(cx);
    self.schedule_schema_refresh(cx);
    self.publish_snapshot(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn schedule_schema_refresh(&mut self, cx: &mut Context<Self>) {
    self.schema_refresh_gen = self.schema_refresh_gen.wrapping_add(1);
    let token = self.schema_refresh_gen;
    let minutes = self
      .active_connection()
      .map(|conn| conn.schema_refresh_minutes())
      .unwrap_or(0);
    if minutes == 0 {
      return;
    }
    cx.spawn(async move |this, cx| {
      loop {
        cx.background_executor()
          .timer(Duration::from_secs(minutes.saturating_mul(60)))
          .await;
        let keep = this
          .update(cx, |this, cx| {
            if this.schema_refresh_gen != token {
              return false;
            }
            this.refresh_schema(cx);
            true
          })
          .unwrap_or(false);
        if !keep {
          break;
        }
      }
    })
    .detach();
  }

  pub(crate) fn persist_all(&mut self) {
    self.persist_disk();
  }

  pub(crate) fn persist_all_and_sync(&mut self, cx: &mut App) {
    self.persist_disk();
    self.publish_snapshot(cx);
  }

  fn persist_disk(&mut self) {
    let local = DurableState {
      settings: self.settings.clone(),
      connections: self.connections.clone(),
      workspace: self.workspace.clone(),
      ssh_profiles: self.ssh_profiles.clone(),
      editor_views: self.editor_views.clone(),
    };
    if let Ok(merged) = persist_merged(&self.data_dir(), &local, &self.persist_base) {
      self.settings = merged.settings.clone();
      self.connections = merged.connections.clone();
      self.workspace = merged.workspace.clone();
      self.ssh_profiles = merged.ssh_profiles.clone();
      self.editor_views = merged.editor_views.clone();
      self.persist_base = merged;
    }
  }

  fn remember_search(&mut self, cx: &App) {
    let query = self.explorer_query.read(cx).value().trim().to_string();
    if query.is_empty() {
      return;
    }
    self.workspace.search_history.retain(|item| item != &query);
    self.workspace.search_history.insert(0, query);
    self.workspace.search_history.truncate(20);
    self.persist_all();
  }

  fn notify_err(&self, window: &mut Window, cx: &mut App, msg: impl Into<SharedString>) {
    window.push_notification((NotificationType::Error, msg.into()), cx);
  }

  fn active_connection(&self) -> Option<&SavedConnection> {
    let id = self.active_id.as_ref()?;
    self.connections.iter().find(|c| &c.id == id)
  }

  fn active_payload(&self) -> Option<DialectPayload> {
    self.active_connection().map(|c| c.payload())
  }

  fn register_saved_connections(&mut self, cx: &mut Context<Self>) {
    let runtime = self.runtime.clone();
    let connections = self.connections.clone();
    cx.spawn(async move |this, cx| {
      for conn in connections {
        let req = RegisterConnectionRequest {
          id: conn.id.clone(),
          payload: conn.payload(),
          secrets: runtime.engine.load_secrets(&conn.id).ok().flatten(),
        };
        let runtime = runtime.clone();
        let _ = cx
          .background_spawn(async move { runtime.block_on(runtime.engine.register(req)) })
          .await;
      }
      _ = this.update(cx, |this, cx| {
        if this.active_id.is_none() {
          this.active_id = this.connections.first().map(|c| c.id.clone());
        }
        if let Some(id) = this.active_id.clone() {
          if this.schema_tree.is_none() {
            this.schema_tree = this.schema_trees.get(&id).cloned();
          }
          this.refresh_schema(cx);
        }
        cx.notify();
      });
    })
    .detach();
  }

  fn rebuild_explorer(&mut self, cx: &mut Context<Self>) {
    self.rebuild_explorer_with(true, cx);
  }

  fn rebuild_explorer_with(&mut self, preserve_expansion: bool, cx: &mut Context<Self>) {
    let query = self.explorer_query.read(cx).value().to_lowercase();
    let expanded = self.explorer_expanded;
    let saved = if preserve_expansion {
      helpers::collect_tree_expansion(self.explorer_tree.read(cx))
    } else {
      HashMap::new()
    };
    let mut items = Vec::new();
    for conn in &self.connections {
      let mut children = Vec::new();
      let tree = if self.active_id.as_deref() == Some(conn.id.as_str()) {
        self.schema_tree.as_ref().or_else(|| self.schema_trees.get(&conn.id))
      } else {
        self.schema_trees.get(&conn.id)
      };
      if let Some(tree) = tree {
        let payload = conn.payload();
        let fallback = payload
          .path
          .as_deref()
          .and_then(|path| std::path::Path::new(path).file_stem())
          .and_then(|stem| stem.to_str())
          .unwrap_or("")
          .to_string();
        let visible = conn.visible_databases();
        let filtered = crate::persist::filter_visible_databases(tree, visible.as_deref(), &fallback);
        children = tree_from_node(&filtered, conn.id.clone(), expanded || self.reveal_ids.contains(&format!("conn:{}", conn.id)));
        apply_saved_expansion(&mut children, &saved);
        apply_reveal_expansion(&mut children, &self.reveal_ids);
        if !query.is_empty() {
          children.retain(|item| item_matches(item, &query));
        }
      } else if self.active_id.as_deref() == Some(conn.id.as_str()) {
        if let Ok(cache) = self.schema.lock() {
          for (table, _) in &cache.tables {
            if table.contains('.') {
              continue;
            }
            if query.is_empty() || table.to_lowercase().contains(&query) {
              children.push(TreeItem::new(
                format!("table:{}:{}", conn.id, table),
                table.clone(),
              ));
            }
          }
        }
      }
      if query.is_empty()
        || conn.display_name.to_lowercase().contains(&query)
        || !children.is_empty()
      {
        items.push(
          TreeItem::new(format!("conn:{}", conn.id), connection_label(conn))
            .expanded(expanded || self.reveal_ids.contains(&format!("conn:{}", conn.id)))
            .children(children),
        );
      }
    }
    apply_saved_expansion(&mut items, &saved);
    apply_reveal_expansion(&mut items, &self.reveal_ids);
    self.explorer_tree.update(cx, |state, cx| {
      state.set_items(items, cx);
    });
  }

  pub(in crate::workspace) fn rebuild_sql_tree(&mut self, cx: &mut Context<Self>) {
    let query = self.explorer_query.read(cx).value().to_lowercase();
    let saved = helpers::collect_tree_expansion(self.sql_tree.read(cx));
    let mut items = Vec::new();
    self.has_scratch_sql = false;
    if let Ok(entries) = duckling_core::files::list_scratch_sql(&self.data_dir()) {
      self.has_scratch_sql = !entries.is_empty();
      let mut scratch_children = Vec::new();
      for entry in entries {
        let label = scratch_label(&self.data_dir(), &entry.id);
        if query.is_empty() || label.to_lowercase().contains(&query) {
          scratch_children.push(TreeItem::new(format!("scratch:{}", entry.id), label));
        }
      }
      if !scratch_children.is_empty() {
        items.push(
          TreeItem::new("section:scratch", rust_i18n::t!("app.scratch").to_string())
            .expanded(true)
            .children(scratch_children),
        );
      }
    }
    for folder in &self.workspace.sql_folders {
      let mut children = Vec::new();
      if let Ok(node) = duckling_core::files::list_sql_dir(folder) {
        children = sql_tree_items(&node);
      }
      if !query.is_empty() {
        let paths = collect_sql_paths(folder);
        let hits = duckling_core::files::search_sql_contents(paths, query.clone());
        children.retain(|item| {
          item.label.to_lowercase().contains(&query)
            || hits.iter().any(|path| item.id.as_ref() == format!("sql:{path}").as_str())
        });
      }
      let label = std::path::Path::new(folder)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(folder)
        .to_string();
      items.push(
        TreeItem::new(format!("folder:{folder}"), label)
          .expanded(true)
          .children(children),
      );
    }
    apply_saved_expansion(&mut items, &saved);
    self.sql_tree.update(cx, |state, cx| {
      state.set_items(items, cx);
    });
  }

  fn add_data_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
      files: false,
      directories: true,
      multiple: false,
      prompt: Some(rust_i18n::t!("app.add_folder").to_string().into()),
    });
    cx.spawn_in(window, async move |this, cx| {
      if let Ok(Ok(Some(paths))) = rx.await {
        if let Some(path) = paths.into_iter().next() {
          let path = path.to_string_lossy().to_string();
          _ = this.update_in(cx, |this, window, cx| {
            if this
              .connections
              .iter()
              .any(|conn| conn.payload().path.as_deref() == Some(path.as_str()))
            {
              return;
            }
            let id = new_id();
            let payload = DialectPayload {
              connection_id: Some(id.clone()),
              dialect: "folder".into(),
              path: Some(path.clone()),
              ..Default::default()
            };
            this.save_connection(
              id,
              short_label(&path),
              "folder".into(),
              payload,
              ConnectionSecrets::default(),
              None,
              0,
              window,
              cx,
            );
          });
        }
      }
    })
    .detach();
  }

  fn install_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let welcome = cx.new(|cx| WelcomePanel {
      focus: cx.focus_handle(),
    });
    let layout = DockLayout::tabs().panel_view(panel_handle(welcome), cx);
    self.dock_area.update(cx, |area, cx| {
      area.set_center(layout, window, cx);
    });
  }

  fn restore_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
    if let Some(value) = load_layout(&self.data_dir()) {
      if let Ok(state) = serde_json::from_value(value) {
        let _ = self.dock_area.update(cx, |area, cx| area.load(state, window, cx));
        return true;
      }
    }
    false
  }

  fn save_layout_now(&self, cx: &App) {
    let state = self.dock_area.read(cx).dump(cx);
    if let Ok(value) = serde_json::to_value(&state) {
      let _ = save_layout(&self.data_dir(), &value);
    }
  }

  fn add_center_panel<P: Panel + 'static>(
    &mut self,
    panel: Entity<P>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.dock_area.update(cx, |area, cx| {
      area.add_panel_view(panel_handle(panel), DockPlacement::Center, None, window, cx);
    });
  }

  pub(in crate::workspace) fn refresh_schema(&mut self, cx: &mut Context<Self>) {
    let Some(payload) = self.active_payload() else {
      return;
    };
    let runtime = self.runtime.clone();
    self.status = rust_i18n::t!("app.loading").to_string().into();
    cx.notify();
    cx.spawn(async move |this, cx| {
      let runtime2 = runtime.clone();
      let payload2 = payload.clone();
      let tree = cx
        .background_spawn({
          let runtime = runtime.clone();
          let payload = payload.clone();
          async move { runtime.block_on(runtime.engine.get_db(payload)) }
        })
        .await;
      let cols = cx
        .background_spawn({
          let runtime = runtime2.clone();
          let payload = payload2.clone();
          async move { runtime.block_on(runtime.engine.all_columns(payload)) }
        })
        .await;
      let funs = cx
        .background_spawn(async move { runtime2.block_on(runtime2.engine.list_functions(payload2)) })
        .await;
      _ = this.update(cx, |this, cx| {
        match tree {
          Ok(node) => {
            if let Some(id) = this.active_id.clone() {
              this.schema_trees.insert(id.clone(), node.clone());
              if let Some(conn) = this.connections.iter().find(|conn| conn.id == id) {
                crate::schema_cache::upsert_tree(&mut this.schema_cache, conn, &node);
                let _ = crate::schema_cache::save_schema_cache(&this.data_dir(), &this.schema_cache);
              }
            }
            this.schema_tree = Some(node);
          }
          Err(err) => {
            this.status = err.into();
          }
        }
        let metadata = cols.unwrap_or_default();
        let functions = funs
          .unwrap_or_default()
          .into_iter()
          .map(|f| f.name)
          .collect();
        if let Ok(mut cache) = this.schema.lock() {
          *cache = SchemaCache::from_metadata(metadata, functions);
        }
        this.status = rust_i18n::t!("app.ready").to_string().into();
        this.rebuild_explorer(cx);
        this.publish_snapshot(cx);
        cx.notify();
      });
    })
    .detach();
  }

  pub(in crate::workspace) fn payload_for(&self, conn_id: &str) -> Option<DialectPayload> {
    self.connections.iter().find(|conn| conn.id == conn_id).map(|conn| conn.payload())
  }

  pub(in crate::workspace) fn open_metadata(
    &mut self,
    kind: metadata_panel::MetadataKind,
    title: String,
    target: String,
    find_value: String,
    conn_id: &str,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.activate_explorer_connection(conn_id, cx);
    let Some(payload) = self.payload_for(conn_id) else {
      return;
    };
    let panel = cx.new(|cx| {
      MetadataPanel::new(
        kind,
        title,
        target,
        find_value,
        payload,
        self.runtime.clone(),
        window,
        cx,
      )
    });
    self.add_center_panel(panel, window, cx);
  }

  pub(in crate::workspace) fn open_folder_search(
    &mut self,
    conn_id: String,
    path: String,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    if !crate::capabilities::can_find(&self.explorer_dialect(&conn_id)) {
      return;
    }
    let value = cx.new(|cx| InputState::new(window, cx).placeholder(rust_i18n::t!("app.search")));
    let view = cx.entity().downgrade();
    window.open_dialog(cx, move |dialog, _, _| {
      let value = value.clone();
      let view = view.clone();
      let conn_id = conn_id.clone();
      let path = path.clone();
      dialog
        .title(format!("{}: {path}", rust_i18n::t!("app.search")))
        .w(px(420.))
        .child(Input::new(&value))
        .footer(
          gpui_kit::component::dialog::DialogFooter::new()
            .child(
              Button::new("folder-search-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("folder-search-ok")
                .primary()
                .label(rust_i18n::t!("app.search").to_string())
                .on_click({
                  let value = value.clone();
                  let view = view.clone();
                  let conn_id = conn_id.clone();
                  let path = path.clone();
                  move |_, window, cx| {
                    let query = value.read(cx).value().to_string();
                    if let Some(ws) = view.upgrade() {
                      ws.update(cx, |this, cx| {
                        this.open_metadata(
                          metadata_panel::MetadataKind::Find,
                          format!("{}: {query}", rust_i18n::t!("app.search")),
                          path.clone(),
                          query,
                          &conn_id,
                          window,
                          cx,
                        );
                      });
                    }
                    window.close_dialog(cx);
                  }
                }),
            ),
        )
    });
  }

  pub(in crate::workspace) fn count_table_rows(
    &mut self,
    conn_id: &str,
    table: &str,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.activate_explorer_connection(conn_id, cx);
    let Some(payload) = self.payload_for(conn_id) else {
      return;
    };
    let table_expr = self.browse_table_expr(conn_id, table);
    let runtime = self.runtime.clone();
    cx.spawn_in(window, async move |this, cx| {
      let result = cx
        .background_spawn(async move { runtime.block_on(runtime.engine.table_row_count(&table_expr, "", payload)) })
        .await;
      _ = this.update_in(cx, |this, window, cx| {
        match result {
          Ok(count) => {
            this.status = format!("{}: {count}", rust_i18n::t!("app.row_count")).into();
            window.push_notification(
              (
                gpui_kit::component::notification::NotificationType::Info,
                SharedString::from(format!("{}: {count}", rust_i18n::t!("app.row_count"))),
              ),
              cx,
            );
          }
          Err(err) => this.notify_err(window, cx, err),
        }
        cx.notify();
      });
    })
    .detach();
  }

  pub(in crate::workspace) fn open_path_in_file_manager(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
    if let Err(err) = crate::folder_ops::open_in_file_manager(path) {
      self.notify_err(window, cx, err);
    }
  }

  pub(in crate::workspace) fn reveal_current_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let Some((conn_id, table)) = self.active_table_target(cx) else {
      self.status = rust_i18n::t!("app.reveal_unavailable").to_string().into();
      cx.notify();
      return;
    };
    let trees: Vec<(String, connector::utils::TreeNode)> = self
      .schema_trees
      .iter()
      .map(|(id, tree)| (id.clone(), tree.clone()))
      .collect();
    let target = crate::reveal::resolve_table_reveal(&conn_id, &table, &trees)
      .or_else(|| crate::reveal::resolve_file_reveal(&table, &trees));
    let Some(target) = target else {
      self.status = rust_i18n::t!("app.reveal_failed").to_string().into();
      cx.notify();
      return;
    };
    self.sidebar_visible = true;
    self.sidebar_panel = SidebarPanel::Explorer;
    self.activate_explorer_connection(&target.conn_id, cx);
    self.reveal_ids.clear();
    self.reveal_ids.insert(format!("conn:{}", target.conn_id));
    if let Some(tree) = self.schema_trees.get(&target.conn_id) {
      for id in crate::reveal::ancestor_node_ids(&target.conn_id, tree, &target.node_id) {
        self.reveal_ids.insert(id);
      }
    }
    self.explorer_query.update(cx, |state, cx| state.set_value("", window, cx));
    self.rebuild_explorer(cx);
    let node_id = SharedString::from(target.node_id.clone());
    self.explorer_tree.update(cx, |state, cx| {
      state.reveal_item(&node_id, gpui_kit::ScrollStrategy::Center, cx);
      if let Some(ix) = state.index_of(&node_id) {
        state.set_selected_index(Some(ix), cx);
      }
    });
    self.reveal_ids.clear();
    cx.notify();
  }

  fn active_table_target(&self, cx: &App) -> Option<(String, String)> {
    let area = self.dock_area.read(cx);
    let tree = area.layout(DockPlacement::Center)?;
    let mut found = None;
    tree.root().walk(&mut |node| {
      if found.is_some() {
        return;
      }
      if let gpui_kit::component::dock::PaneRef::Tabs { panels, active_ix } = node.kind() {
        if let Some(id) = panels.get(active_ix).copied() {
          if let Some(panel) = area.panel(id) {
            let dump = panel.dump(cx);
            if panel.panel_name(cx) == "ResultPanel" {
              if let (Some(table), Some(payload)) = (info_string(&dump.info, "table"), payload_from_info(&dump.info)) {
                if let Some(conn_id) = payload.connection_id {
                  found = Some((conn_id, table));
                }
              }
            }
          }
        }
      }
    });
    found
  }

  pub(in crate::workspace) fn handle_tree_hotkey(
    &mut self,
    action: TreeHotkey,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    if self.sidebar_panel != SidebarPanel::Explorer {
      return;
    }
    let selected = self
      .explorer_tree
      .read(cx)
      .selected_entry()
      .map(|entry| entry.item().id.to_string());
    match action {
      TreeHotkey::Rename => {
        if selected.as_deref().is_some_and(|id| id.starts_with("conn:")) {
          self.rename_selected_connection(window, cx);
        }
      }
      TreeHotkey::Properties => self.edit_selected_connection(window, cx),
      TreeHotkey::Editor => {
        if let Some(id) = selected.as_deref().and_then(connection_id_from_explorer_id).or_else(|| self.active_id.clone()) {
          self.activate_explorer_connection(&id, cx);
          self.open_sql("SELECT 1;".into(), window, cx);
        }
      }
      TreeHotkey::Refresh => self.refresh_schema(cx),
      TreeHotkey::Delete => {
        if let Some(id) = selected {
          if id.starts_with("conn:") {
            self.confirm_delete_connection(window, cx);
          } else if let Some(rest) = id.strip_prefix("table:") {
            if let Some((conn_id, table)) = rest.split_once(':') {
              self.confirm_drop_table(conn_id.to_string(), table.to_string(), window, cx);
            }
          }
        }
      }
    }
  }

  pub(in crate::workspace) fn open_table(&mut self, table: String, window: &mut Window, cx: &mut Context<Self>) {
    let Some(payload) = self.active_payload() else {
      return;
    };
    if let Some(existing) = existing_table_panel(&payload, &table, window, cx) {
      let id = PanelId::from(existing.entity_id());
      if self.dock_area.read(cx).panel(id).is_some() {
        self.dock_area.update(cx, |area, cx| area.select_panel(id, window, cx));
        return;
      }
    }
    let page_size = self.settings.page_size;
    let panel = cx.new(|cx| {
      ResultPanel::new_table(
        table.clone(),
        payload.clone(),
        page_size,
        self.runtime.clone(),
        window,
        cx,
      )
    });
    self.add_center_panel(panel, window, cx);
  }

  fn open_sql(&mut self, sql: String, window: &mut Window, cx: &mut Context<Self>) {
    self.open_sql_with_path(sql, None, window, cx);
  }

  pub(in crate::workspace) fn open_sql_and_run(
    &mut self,
    sql: String,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let panel = self.open_sql_with_path(sql, None, window, cx);
    cx.spawn_in(window, async move |_, cx| {
      let _ = panel.update_in(cx, |panel, window, cx| panel.run(window, cx));
    })
    .detach();
  }

  fn open_sql_with_path(
    &mut self,
    sql: String,
    file_path: Option<String>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Entity<SqlPanel> {
    let scratch_id = file_path
      .as_ref()
      .and_then(|p| {
        std::path::Path::new(p)
          .file_stem()
          .and_then(|s| s.to_str())
          .map(|s| s.to_string())
      })
      .unwrap_or_else(new_id);
    if file_path.is_none() {
      self.workspace.last_scratch_id = Some(scratch_id.clone());
      self.persist_all_and_sync(cx);
    }
    let cursor = self.editor_views.cursors.get(&scratch_id).copied();
    let panel = cx.new(|cx| {
      SqlPanel::new(
        sql,
        self.runtime.clone(),
        self.schema.clone(),
        self.active_payload(),
        None,
        self.settings.split_statements,
        self.settings.formatter.clone(),
        self.settings.sqlfmt_path.clone(),
        scratch_id,
        file_path,
        cursor,
        window,
        cx,
      )
    });
    self.add_center_panel(panel.clone(), window, cx);
    panel
  }

  fn restore_scratch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let Some(id) = self.workspace.last_scratch_id.clone() else {
      return;
    };
    if let Ok(sql) = duckling_core::files::read_scratch_sql(&self.data_dir(), &id) {
      if !sql.trim().is_empty() {
        self.open_sql_with_path(sql, None, window, cx);
      }
    }
  }


  fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    crate::settings::open_settings_window(window, cx);
  }

  pub(crate) fn add_sql_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
      files: false,
      directories: true,
      multiple: false,
      prompt: Some("SQL folder".into()),
    });
    cx.spawn_in(window, async move |this, cx| {
      if let Ok(Ok(Some(paths))) = rx.await {
        if let Some(path) = paths.into_iter().next() {
          _ = this.update_in(cx, |this, _, cx| {
            this
              .workspace
              .sql_folders
              .push(path.to_string_lossy().to_string());
            this.persist_all_and_sync(cx);
            this.rebuild_explorer(cx);
            this.rebuild_sql_tree(cx);
            cx.notify();
          });
        }
      }
    })
    .detach();
  }

  fn open_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.command_open = true;
    let mut targets = vec![
      CommandTarget::NewSql,
      CommandTarget::AddConnection,
      CommandTarget::Settings,
    ];
    for conn in &self.connections {
      targets.push(CommandTarget::Connection(conn.id.clone()));
    }
    let mut schema_objects = Vec::new();
    for conn in &self.connections {
      if let Some(tree) = self.schema_trees.get(&conn.id) {
        schema_objects.extend(crate::schema_objects::collect_schema_objects(&conn.id, tree));
      }
    }
    for object in &schema_objects {
      targets.push(CommandTarget::SchemaObject {
        conn_id: object.conn_id.clone(),
        path: object.path.clone(),
        open_table: object.kind.opens_table(),
      });
    }
    for fav in &self.workspace.favorites {
      targets.push(CommandTarget::Favorite(fav.id.clone()));
    }
    for bookmark in &self.workspace.bookmarks {
      targets.push(CommandTarget::Bookmark(bookmark.id.clone()));
    }
    for run in self.workspace.runs.iter().take(20) {
      targets.push(CommandTarget::Run(run.id.clone()));
    }
    for folder in &self.workspace.sql_folders {
      for path in collect_sql_paths(folder) {
        targets.push(CommandTarget::SqlFile(path));
      }
    }
    if let Ok(entries) = duckling_core::files::list_scratch_sql(&self.data_dir()) {
      for entry in entries {
        targets.push(CommandTarget::Scratch(entry.id));
      }
    }
    self.command_targets = targets.clone();
    let state = self.command_state.clone();
    let view = cx.entity().downgrade();
    let connections = self.connections.clone();
    let schema_objects = schema_objects.clone();
    let favorites = self.workspace.favorites.clone();
    let bookmarks = self.workspace.bookmarks.clone();
    let runs = self.workspace.runs.clone();
    let scratch_labels: HashMap<String, String> = targets
      .iter()
      .filter_map(|target| match target {
        CommandTarget::Scratch(id) => Some((id.clone(), scratch_label(&self.data_dir(), id))),
        _ => None,
      })
      .collect();
    window.open_dialog(cx, move |dialog, window, _cx| {
      let state = state.clone();
      let view = view.clone();
      let mut items = vec![
        CommandItem::new()
          .label(rust_i18n::t!("app.new_sql").to_string())
          .action(Box::new(NewSql)),
        CommandItem::new()
          .label(rust_i18n::t!("app.add_connection").to_string())
          .action(Box::new(AddConnection)),
        CommandItem::new()
          .label(rust_i18n::t!("app.settings").to_string())
          .action(Box::new(OpenSettings)),
      ];
      for conn in &connections {
        items.push(
          CommandItem::new()
            .label(format!("{}: {}", rust_i18n::t!("app.connection"), connection_label(conn)))
            .keywords([conn.dialect.clone()]),
        );
      }
      for object in &schema_objects {
        items.push(
          CommandItem::new()
            .label(format!("{} · {}", object.name, object.path))
            .keywords([object.kind.as_str().to_string(), object.path.clone()]),
        );
      }
      for fav in &favorites {
        items.push(CommandItem::new().label(format!("{}: {}", rust_i18n::t!("app.favorites"), fav.title)));
      }
      for bookmark in &bookmarks {
        items.push(CommandItem::new().label(format!(
          "{}: {}",
          rust_i18n::t!("app.bookmarks"),
          sql_preview(&bookmark.sql, 48)
        )));
      }
      for run in runs.iter().take(20) {
        items.push(CommandItem::new().label(sql_preview(&run.sql, 60)));
      }
      for target in targets.iter().skip(3 + connections.len() + schema_objects.len() + favorites.len() + bookmarks.len() + runs.iter().take(20).count()) {
        match target {
          CommandTarget::SqlFile(path) => {
            items.push(CommandItem::new().label(short_label(path)));
          }
          CommandTarget::Scratch(id) => {
            let label = scratch_labels
              .get(id)
              .cloned()
              .unwrap_or_else(|| rust_i18n::t!("app.scratch").to_string());
            items.push(CommandItem::new().label(label));
          }
          _ => {}
        }
      }
      let _ = window;
      dialog.close_button(false).p_0().content({
        let view = view.clone();
        let state = state.clone();
        let items = items.clone();
        move |content, _, _| {
          let view = view.clone();
          content.child(
            Command::new(&state)
              .large()
              .bordered(false)
              .placeholder(rust_i18n::t!("app.open_anything").to_string())
              .items(items.clone())
              .on_confirm({
                let view = view.clone();
                move |index, window, cx| {
                  window.close_dialog(cx);
                  if let Some(ws) = view.upgrade() {
                    ws.update(cx, |this, cx| {
                      this.command_open = false;
                      if index.section == 0 {
                        if let Some(target) = this.command_targets.get(index.row).cloned() {
                          this.open_command_target(target, window, cx);
                        }
                      }
                      cx.notify();
                    });
                  }
                }
              }),
          )
        }
      })
    });
    cx.notify();
  }

  fn open_command_target(&mut self, target: CommandTarget, window: &mut Window, cx: &mut Context<Self>) {
    match target {
      CommandTarget::NewSql => self.open_sql("SELECT 1;".into(), window, cx),
      CommandTarget::AddConnection => self.open_connection_dialog(window, cx),
      CommandTarget::Settings => self.open_settings(window, cx),
      CommandTarget::Connection(id) => {
        self.active_id = Some(id);
        self.refresh_schema(cx);
      }
      CommandTarget::Favorite(id) => self.on_tree_activate(&format!("fav:{id}"), window, cx),
      CommandTarget::Bookmark(id) => self.on_tree_activate(&format!("bookmark:{id}"), window, cx),
      CommandTarget::Run(id) => self.on_tree_activate(&format!("run:{id}"), window, cx),
      CommandTarget::SqlFile(path) => self.on_tree_activate(&path, window, cx),
      CommandTarget::Scratch(id) => self.on_tree_activate(&format!("scratch:{id}"), window, cx),
      CommandTarget::SchemaObject { conn_id, path, open_table } => {
        self.activate_explorer_connection(&conn_id, cx);
        if open_table {
          self.open_table(path, window, cx);
        } else {
          self.refresh_schema(cx);
        }
      }
    }
  }

  fn favorite_selected(&mut self, cx: &mut Context<Self>) {
    let Some(entry) = self.explorer_tree.read(cx).selected_entry() else {
      return;
    };
    let id = entry.item().id.to_string();
    let title = entry.item().label.to_string();
    if let Some(rest) = id.strip_prefix("table:") {
      if let Some((conn_id, table)) = rest.split_once(':') {
        if let Some(ix) = self.workspace.favorites.iter().position(|fav| {
          fav.connection_id.as_deref() == Some(conn_id) && fav.table.as_deref() == Some(table)
        }) {
          self.workspace.favorites.remove(ix);
        } else {
          self.workspace.favorites.push(crate::persist::FavoriteItem {
            id: new_id(),
            title,
            kind: "table".into(),
            connection_id: Some(conn_id.to_string()),
            table: Some(table.to_string()),
            sql: None,
          });
        }
    self.persist_all_and_sync(cx);
        self.rebuild_explorer(cx);
        cx.notify();
      }
    }
  }

  pub(in crate::workspace) fn unpin_favorite(&mut self, id: &str, cx: &mut Context<Self>) {
    self.workspace.favorites.retain(|fav| fav.id != id);
    self.persist_all_and_sync(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn delete_bookmark(&mut self, id: &str, cx: &mut Context<Self>) {
    self.workspace.bookmarks.retain(|bookmark| bookmark.id != id);
    self.persist_all_and_sync(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn delete_run(&mut self, id: &str, cx: &mut Context<Self>) {
    self.workspace.runs.retain(|run| run.id != id);
    self.persist_all_and_sync(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn clear_history(&mut self, cx: &mut Context<Self>) {
    self.workspace.runs.clear();
    self.persist_all_and_sync(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn remove_sql_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
    self.workspace.sql_folders.retain(|path| path != folder);
    self.persist_all_and_sync(cx);
    self.rebuild_sql_tree(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn confirm_delete_scratch(
    &mut self,
    scratch_id: String,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let view = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
      let view = view.clone();
      let scratch_id = scratch_id.clone();
      alert
        .title(rust_i18n::t!("app.delete_scratch").to_string())
        .description(rust_i18n::t!("app.delete_scratch_hint").to_string())
        .confirm()
        .ok_variant(ButtonVariant::Danger)
        .on_ok(move |_, _, cx| {
          if let Some(ws) = view.upgrade() {
            ws.update(cx, |this, cx| this.delete_scratch(&scratch_id, cx));
          }
          true
        })
    });
  }

  fn delete_scratch(&mut self, scratch_id: &str, cx: &mut Context<Self>) {
    let _ = duckling_core::files::delete_scratch_sql(&self.data_dir(), scratch_id);
    if self.workspace.last_scratch_id.as_deref() == Some(scratch_id) {
      self.workspace.last_scratch_id = None;
      self.persist_all_and_sync(cx);
    }
    self.rebuild_sql_tree(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn activate_explorer_connection(
    &mut self,
    conn_id: &str,
    cx: &mut Context<Self>,
  ) {
    if self.active_id.as_deref() != Some(conn_id) {
      self.set_active_connection(conn_id.to_string(), cx);
    }
  }

  pub(in crate::workspace) fn explorer_dialect(&self, conn_id: &str) -> String {
    self
      .connections
      .iter()
      .find(|conn| conn.id == conn_id)
      .map(|conn| conn.dialect.clone())
      .unwrap_or_else(|| "sqlite".into())
  }

  pub(in crate::workspace) fn browse_table_expr(&self, conn_id: &str, table: &str) -> String {
    crate::file_read::rewrite_table_expr(table, &self.explorer_dialect(conn_id), &self.settings.csv)
  }

  pub(in crate::workspace) fn confirm_drop_table(
    &mut self,
    conn_id: String,
    table: String,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let dialect = self.explorer_dialect(&conn_id);
    if !crate::capabilities::can_drop_table(&dialect) {
      return;
    }
    let folder = dialect == "folder";
    let view = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
      let view = view.clone();
      let conn_id = conn_id.clone();
      let table = table.clone();
      alert
        .title(if folder {
          rust_i18n::t!("app.delete_file").to_string()
        } else {
          rust_i18n::t!("app.drop_table").to_string()
        })
        .description(if folder {
          rust_i18n::t!("app.delete_file_hint").to_string()
        } else {
          rust_i18n::t!("app.drop_table_hint").to_string()
        })
        .confirm()
        .ok_variant(ButtonVariant::Danger)
        .on_ok(move |_, _, cx| {
          if let Some(ws) = view.upgrade() {
            ws.update(cx, |this, cx| this.drop_table(conn_id.clone(), table.clone(), cx));
          }
          true
        })
    });
  }

  fn drop_table(&mut self, conn_id: String, table: String, cx: &mut Context<Self>) {
    self.activate_explorer_connection(&conn_id, cx);
    let Some(payload) = self.active_payload() else {
      return;
    };
    if !crate::capabilities::can_drop_table(&payload.dialect) {
      return;
    }
    if payload.dialect == "folder" {
      let root = payload.path.clone().unwrap_or_default();
      match crate::folder_drop::delete_folder_table(&root, &table) {
        Ok(()) => self.refresh_schema(cx),
        Err(err) => self.status = err.into(),
      }
      cx.notify();
      return;
    }
    let schema = crate::editor_session::schema_from_table_path(&payload.dialect, &table);
    let runtime = self.runtime.clone();
    cx.spawn(async move |this, cx| {
      let result = cx
        .background_spawn(async move {
          runtime.block_on(runtime.engine.drop_table(schema.as_deref(), &table, payload))
        })
        .await;
      _ = this.update(cx, |this, cx| {
        match result {
          Ok(_) => this.refresh_schema(cx),
          Err(err) => this.status = err.into(),
        }
        cx.notify();
      });
    })
    .detach();
  }

  fn panel_group(&self, id: PanelId, cx: &App) -> Option<Vec<PanelId>> {
    let area = self.dock_area.read(cx);
    let tree = area.layout(DockPlacement::Center)?;
    let mut found = None;
    tree.root().walk(&mut |node| {
      if found.is_some() {
        return;
      }
      if let gpui_kit::component::dock::PaneRef::Tabs { panels, .. } = node.kind() {
        if panels.contains(&id) {
          found = Some(panels.to_vec());
        }
      }
    });
    found
  }

  fn panel_group_node(&self, id: PanelId, cx: &App) -> Option<gpui_kit::component::dock::NodeId> {
    let area = self.dock_area.read(cx);
    let tree = area.layout(DockPlacement::Center)?;
    let mut found = None;
    tree.root().walk(&mut |node| {
      if found.is_some() {
        return;
      }
      if let gpui_kit::component::dock::PaneRef::Tabs { panels, .. } = node.kind() {
        if panels.contains(&id) {
          found = Some(node.id());
        }
      }
    });
    found
  }

  pub(in crate::workspace) fn tab_menu_label(&self, id: PanelId, cx: &App) -> String {
    let Some(panel) = self.dock_area.read(cx).panel(id) else {
      return String::new();
    };
    let dump = panel.dump(cx);
    tab_label(panel.panel_name(cx), &dump.info)
  }

  pub(in crate::workspace) fn tab_can_reveal(&self, id: PanelId, cx: &App) -> bool {
    self.tab_table_target(id, cx).is_some()
  }

  pub(in crate::workspace) fn tab_is_favorite(&self, id: PanelId, cx: &App) -> bool {
    let Some((conn_id, table, _)) = self.tab_table_target(id, cx) else {
      return false;
    };
    self.workspace.favorites.iter().any(|fav| {
      fav.connection_id.as_deref() == Some(conn_id.as_str()) && fav.table.as_deref() == Some(table.as_str())
    })
  }

  fn tab_table_target(&self, id: PanelId, cx: &App) -> Option<(String, String, String)> {
    let panel = self.dock_area.read(cx).panel(id)?;
    if panel.panel_name(cx) != "ResultPanel" {
      return None;
    }
    let dump = panel.dump(cx);
    let table = info_string(&dump.info, "table")?;
    let payload = payload_from_info(&dump.info)?;
    let conn_id = payload.connection_id?;
    Some((conn_id, table, tab_label(panel.panel_name(cx), &dump.info)))
  }

  pub(in crate::workspace) fn select_tab(&mut self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
    self.dock_area.update(cx, |area, cx| area.select_panel(id, window, cx));
  }

  pub(in crate::workspace) fn close_tab(&mut self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
    self.dock_area.update(cx, |area, cx| {
      let Some(panel) = area.panel(id).cloned() else {
        return;
      };
      let name = panel.panel_name(cx);
      let Some(handle) = gpui_kit::component::dock::PanelHandle::of(&panel) else {
        return;
      };
      let view = handle.view();
      match name {
        "WelcomePanel" => {
          if let Ok(entity) = view.downcast::<WelcomePanel>() {
            area.remove_panel(entity, window, cx);
          }
        }
        "SqlPanel" => {
          if let Ok(entity) = view.downcast::<SqlPanel>() {
            area.remove_panel(entity, window, cx);
          }
        }
        "ResultPanel" => {
          if let Ok(entity) = view.downcast::<ResultPanel>() {
            area.remove_panel(entity, window, cx);
          }
        }
        "MetadataPanel" => {
          if let Ok(entity) = view.downcast::<MetadataPanel>() {
            area.remove_panel(entity, window, cx);
          }
        }
        _ => {}
      }
    });
  }

  pub(in crate::workspace) fn close_other_tabs(&mut self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
    let Some(panels) = self.panel_group(id, cx) else {
      return;
    };
    for panel in panels {
      if panel != id {
        self.close_tab(panel, window, cx);
      }
    }
    self.select_tab(id, window, cx);
  }

  pub(in crate::workspace) fn close_tabs_to_right(&mut self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
    let Some(panels) = self.panel_group(id, cx) else {
      return;
    };
    let Some(ix) = panels.iter().position(|panel| *panel == id) else {
      return;
    };
    for panel in panels.into_iter().skip(ix + 1) {
      self.close_tab(panel, window, cx);
    }
    self.select_tab(id, window, cx);
  }

  pub(in crate::workspace) fn split_tab(
    &mut self,
    id: PanelId,
    placement: gpui_kit::component::Placement,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let Some(node) = self.panel_group_node(id, cx) else {
      return;
    };
    self.dock_area.update(cx, |area, cx| area.split_at(node, id, placement, window, cx));
  }

  pub(in crate::workspace) fn toggle_tab_favorite(&mut self, id: PanelId, cx: &mut Context<Self>) {
    let Some((conn_id, table, title)) = self.tab_table_target(id, cx) else {
      return;
    };
    if let Some(ix) = self.workspace.favorites.iter().position(|fav| {
      fav.connection_id.as_deref() == Some(conn_id.as_str()) && fav.table.as_deref() == Some(table.as_str())
    }) {
      self.workspace.favorites.remove(ix);
    } else {
      self.workspace.favorites.push(crate::persist::FavoriteItem {
        id: new_id(),
        title,
        kind: "table".into(),
        connection_id: Some(conn_id),
        table: Some(table),
        sql: None,
      });
    }
    self.persist_all();
    self.rebuild_explorer(cx);
    cx.notify();
  }

  pub(in crate::workspace) fn reveal_tab(&mut self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
    self.select_tab(id, window, cx);
    self.reveal_current_tab(window, cx);
  }

  fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let focus = {
      let area = self.dock_area.read(cx);
      let Some(tree) = area.layout(DockPlacement::Center) else {
        return;
      };
      let mut found = None;
      tree.root().walk(&mut |node| {
        if found.is_some() {
          return;
        }
        if let gpui_kit::component::dock::PaneRef::Tabs { panels, active_ix } = node.kind() {
          found = panels.get(active_ix).copied();
        }
      });
      found.and_then(|panel_id| area.panel(panel_id).map(|view| view.focus_handle(cx)))
    };
    if let Some(focus) = focus {
      focus.focus(window, cx);
    }
    window.dispatch_action(Box::new(gpui_kit::component::dock::ClosePanel), cx);
  }

  fn on_tree_activate(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
    if let Some(conn_id) = id.strip_prefix("conn:") {
      self.set_active_connection(conn_id.to_string(), cx);
      return;
    }
    if let Some(rest) = id.strip_prefix("table:") {
      if let Some((conn_id, table)) = rest.split_once(':') {
        self.activate_explorer_connection(conn_id, cx);
        self.open_table(table.to_string(), window, cx);
      }
      return;
    }
    if let Some(rest) = id.strip_prefix("node:") {
      if let Some((conn_id, path)) = rest.split_once(':') {
        if std::path::Path::new(path).is_file() {
          self.activate_explorer_connection(conn_id, cx);
          self.open_table(path.to_string(), window, cx);
        }
      }
      return;
    }
    if let Some(fav_id) = id.strip_prefix("fav:") {
      if let Some(fav) = self.workspace.favorites.iter().find(|f| f.id == fav_id) {
        if let Some(table) = fav.table.clone() {
          self.open_table(table, window, cx);
        } else if let Some(sql) = fav.sql.clone() {
          self.open_sql(sql, window, cx);
        }
      }
      return;
    }
    if let Some(run_id) = id.strip_prefix("run:") {
      if let Some(run) = self.workspace.runs.iter().find(|r| r.id == run_id) {
        self.open_sql(run.sql.clone(), window, cx);
      }
      return;
    }
    if let Some(bookmark_id) = id.strip_prefix("bookmark:") {
      if let Some(bookmark) = self.workspace.bookmarks.iter().find(|b| b.id == bookmark_id) {
        self.open_sql(bookmark.sql.clone(), window, cx);
      }
      return;
    }
    if let Some(scratch_id) = id.strip_prefix("scratch:") {
      if let Ok(text) = duckling_core::files::read_scratch_sql(&self.data_dir(), scratch_id) {
        self.workspace.last_scratch_id = Some(scratch_id.to_string());
        self.open_sql_with_path(text, None, window, cx);
      }
      return;
    }
    if let Some(path) = id.strip_prefix("sql:") {
      if let Ok(text) = duckling_core::files::read_text_file(path) {
        self.open_sql_with_path(text, Some(path.to_string()), window, cx);
      }
      return;
    }
    if id.ends_with(".sql") {
      if let Ok(text) = duckling_core::files::read_text_file(id) {
        self.open_sql_with_path(text, Some(id.to_string()), window, cx);
      }
    }
  }

  fn handle_cli_paths(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let paths = std::mem::take(&mut self.pending_open);
    for path in paths {
      if let Some(existing) = self
        .connections
        .iter()
        .find(|conn| conn.payload().path.as_deref() == Some(path.as_str()))
      {
        self.active_id = Some(existing.id.clone());
        self.refresh_schema(cx);
        self.rebuild_explorer(cx);
        continue;
      }
      let lower = path.to_lowercase();
      let dialect = if lower.ends_with(".duckdb") {
        "duckdb"
      } else if lower.ends_with(".db") || lower.ends_with(".sqlite") {
        "sqlite"
      } else {
        "file"
      };
      let id = new_id();
      let payload = DialectPayload {
        connection_id: Some(id.clone()),
        dialect: dialect.into(),
        path: Some(path.clone()),
        ..Default::default()
      };
      self.save_connection(
        id,
        short_label(&path),
        dialect.into(),
        payload,
        ConnectionSecrets::default(),
        None,
        0,
        window,
        cx,
      );
    }
  }
}

impl Workspace {
  fn open_connection_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::open_connection_dialog(self, window, cx)
  }

  fn edit_selected_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::edit_selected_connection(self, window, cx)
  }

  fn test_payload(&mut self, payload: DialectPayload, window: &mut Window, cx: &mut Context<Self>) {
    connections::test_payload(self, payload, window, cx)
  }

  fn save_connection(
    &mut self,
    id: String,
    display_name: String,
    dialect: String,
    payload: DialectPayload,
    secrets: ConnectionSecrets,
    visible_databases: Option<Vec<String>>,
    schema_refresh_minutes: u64,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    connections::save_connection(
      self,
      id,
      display_name,
      dialect,
      payload,
      secrets,
      visible_databases,
      schema_refresh_minutes,
      window,
      cx,
    )
  }

  fn selected_connection_id(&self, cx: &App) -> Option<String> {
    connections::selected_connection_id(self, cx)
  }

  fn rename_selected_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::rename_selected_connection(self, window, cx)
  }

  fn confirm_delete_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::confirm_delete_connection(self, window, cx)
  }

  fn delete_connection(&mut self, id: String, cx: &mut Context<Self>) {
    connections::delete_connection(self, id, cx)
  }

  fn move_selected_connection(&mut self, delta: isize, cx: &mut Context<Self>) {
    connections::move_selected_connection(self, delta, cx)
  }

  pub(crate) fn export_connections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::export_connections(self, window, cx)
  }

  fn write_connection_export(&mut self, password: String, window: &mut Window, cx: &mut Context<Self>) {
    connections::write_connection_export(self, password, window, cx)
  }

  pub(crate) fn import_connections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::import_connections(self, window, cx)
  }

  fn apply_connection_import(
    &mut self,
    path: &std::path::Path,
    password: String,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    connections::apply_connection_import(self, path, password, window, cx)
  }

  pub(crate) fn open_ssh_profile_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::open_ssh_profile_dialog(self, None, window, cx)
  }

  pub(crate) fn edit_ssh_profile(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
    connections::open_ssh_profile_dialog(self, Some(id), window, cx)
  }

  pub(crate) fn delete_ssh_profile(&mut self, id: &str, cx: &mut Context<Self>) {
    connections::delete_ssh_profile(self, id, cx)
  }

  pub(crate) fn keep_subscription(&mut self, subscription: Subscription) {
    self._subscriptions.push(subscription);
  }

  pub(crate) fn import_from_tauri(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    connections::import_from_tauri(self, window, cx)
  }

}

impl Workspace {
  fn render_sidebar_header(&self, panel: SidebarPanel, cx: &mut Context<Self>) -> impl IntoElement {
    sidebar::render_sidebar_header(self, panel, cx)
  }

  fn render_sidebar_body(
    &self,
    panel: SidebarPanel,
    query: String,
    tree_state: Entity<TreeState>,
    sql_tree: Entity<TreeState>,
    view: Entity<Self>,
    cx: &mut Context<Self>,
  ) -> AnyElement {
    sidebar::render_sidebar_body(self, panel, query, tree_state, sql_tree, view, cx)
  }

}

impl Render for Workspace {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    if !self.pending_open.is_empty() {
      self.handle_cli_paths(window, cx);
    }
    self.publish_snapshot(cx);
    let view = cx.entity();
    let explorer_query = self.explorer_query.clone();
    let tree_state = self.explorer_tree.clone();
    let sql_tree = self.sql_tree.clone();
    let sidebar_panel = self.sidebar_panel;
    let query = self.explorer_query.read(cx).value().to_lowercase();
    v_flex()
      .size_full()
      .bg(cx.theme().background)
      .text_color(cx.theme().foreground)
      .track_focus(&self.focus)
      .key_context("Workspace")
      .on_action(cx.listener(|this, _: &NewSql, window, cx| {
        this.open_sql("SELECT 1;".into(), window, cx);
      }))
      .on_action(cx.listener(|this, _: &AddConnection, window, cx| {
        this.open_connection_dialog(window, cx);
      }))
      .on_action(cx.listener(|this, _: &OpenAnything, window, cx| {
        this.open_command(window, cx);
      }))
      .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
        this.open_settings(window, cx);
      }))
      .on_action(cx.listener(|this, _: &OpenHotkeys, window, cx| {
        open_hotkeys_dialog(window, cx);
        let _ = this;
      }))
      .on_action(cx.listener(|this, _: &RefreshExplorer, _, cx| {
        this.refresh_schema(cx);
      }))
      .on_action(cx.listener(|this, _: &RevealCurrentTab, window, cx| {
        this.reveal_current_tab(window, cx);
      }))
      .on_action(cx.listener(|this, _: &EditConnection, window, cx| {
        this.edit_selected_connection(window, cx);
      }))
      .on_action(cx.listener(|this, _: &RenameConnection, window, cx| {
        this.rename_selected_connection(window, cx);
      }))
      .on_action(cx.listener(|this, _: &DeleteConnection, window, cx| {
        this.confirm_delete_connection(window, cx);
      }))
      .on_action(cx.listener(|this, _: &MoveConnectionUp, _, cx| {
        this.move_selected_connection(-1, cx);
      }))
      .on_action(cx.listener(|this, _: &MoveConnectionDown, _, cx| {
        this.move_selected_connection(1, cx);
      }))
      .on_action(cx.listener(|this, _: &ImportFromTauri, window, cx| {
        this.import_from_tauri(window, cx);
      }))
      .on_action(cx.listener(|_, _: &CheckUpdates, window, cx| {
        crate::update::check_for_updates(window, cx);
      }))
      .on_action(cx.listener(|this, _: &NewWindow, _, cx| {
        open_workspace_window(cx, this.runtime.clone(), Vec::new());
      }))
      .on_action(|_: &QuitApp, _, cx| cx.quit())
      .on_action(cx.listener(|this, _: &ToggleDark, _, cx| {
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        this.settings.dark = true;
        this.persist_all_and_sync(cx);
        crate::settings::apply_fonts(&this.settings, cx);
      }))
      .on_action(cx.listener(|this, _: &ToggleLight, _, cx| {
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Light, None, cx);
        this.settings.dark = false;
        this.persist_all_and_sync(cx);
        crate::settings::apply_fonts(&this.settings, cx);
      }))
      .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
        this.sidebar_visible = !this.sidebar_visible;
        cx.notify();
      }))
      .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
        this.close_active_tab(window, cx);
      }))
      .child(TitleBar::new().child(self.app_menu_bar.clone()))
      .child(
        div().flex_1().min_h_0().min_w_0().child({
          let mut split = h_resizable("workspace-split");
          if self.sidebar_visible {
            split = split.child(
                resizable_panel()
                  .size(px(300.))
                  .size_range(px(240.)..px(460.))
                  .child(
                    h_flex()
                      .size_full()
                      .min_w_0()
                      .min_h_0()
                      .bg(cx.theme().sidebar)
                      .text_color(cx.theme().sidebar_foreground)
                      .border_r_1()
                      .border_color(cx.theme().sidebar_border)
                      .child(
                        v_flex()
                          .w(px(44.))
                          .h_full()
                          .flex_none()
                          .items_center()
                          .gap_1()
                          .py_2()
                          .border_r_1()
                          .border_color(cx.theme().sidebar_border)
                          .child(
                            Button::new("rail-explorer")
                              .ghost()
                              .selected(sidebar_panel == SidebarPanel::Explorer)
                              .icon(IconName::HardDrive)
                              .tooltip(rust_i18n::t!("app.database_explorer").to_string())
                              .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_panel = SidebarPanel::Explorer;
                                cx.notify();
                              })),
                          )
                          .child(
                            Button::new("rail-fav")
                              .ghost()
                              .selected(sidebar_panel == SidebarPanel::Favorites)
                              .icon(IconName::Star)
                              .tooltip(rust_i18n::t!("app.favorites").to_string())
                              .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_panel = SidebarPanel::Favorites;
                                cx.notify();
                              })),
                          )
                          .child(
                            Button::new("rail-code")
                              .ghost()
                              .selected(sidebar_panel == SidebarPanel::Code)
                              .icon(IconName::FileText)
                              .tooltip(rust_i18n::t!("app.code").to_string())
                              .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_panel = SidebarPanel::Code;
                                cx.notify();
                              })),
                          )
                          .child(
                            Button::new("rail-history")
                              .ghost()
                              .selected(sidebar_panel == SidebarPanel::History)
                              .icon(IconName::RotateCw)
                              .tooltip(rust_i18n::t!("app.history").to_string())
                              .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_panel = SidebarPanel::History;
                                cx.notify();
                              })),
                          )
                          .child(
                            Button::new("rail-tabs")
                              .ghost()
                              .selected(sidebar_panel == SidebarPanel::Tabs)
                              .icon(IconName::LayoutDashboard)
                              .tooltip(rust_i18n::t!("app.tabs").to_string())
                              .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_panel = SidebarPanel::Tabs;
                                cx.notify();
                              })),
                          )
                          .child(div().flex_1())
                          .child(
                            Button::new("rail-settings")
                              .ghost()
                              .icon(IconName::Settings)
                              .tooltip(rust_i18n::t!("app.settings").to_string())
                              .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
                          ),
                      )
                      .child(
                        v_flex()
                          .flex_1()
                          .h_full()
                          .min_w_0()
                          .min_h_0()
                          .child(self.render_sidebar_header(sidebar_panel, cx))
                          .child(
                            h_flex()
                              .px_2()
                              .pb_2()
                              .child(div().w_full().child(Input::new(&explorer_query).small())),
                          )
                          .child(self.render_sidebar_body(
                            sidebar_panel,
                            query,
                            tree_state,
                            sql_tree,
                            view,
                            cx,
                          )),
                      ),
                  ),
            );
          }
          split.child(
            resizable_panel().child(
              div()
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(self.dock_area.clone()),
            ),
          )
        }),
      )
      .child(
        StatusBar::new()
          .overflow_hidden()
          .left(self.status.clone())
          .left(
            self
              .active_connection()
              .map(connection_label)
              .unwrap_or_else(|| rust_i18n::t!("app.connection").to_string()),
          )
          .child(
            div()
              .min_w_0()
              .w_full()
              .overflow_hidden()
              .whitespace_nowrap()
              .text_ellipsis()
              .child(flatten_sql(&self.last_sql)),
          )
          .right(self.selection_stats.clone())
          .right(format!(
            "{} {}{}",
            self.last_rows,
            rust_i18n::t!("app.rows"),
            self
              .last_elapsed
              .map(|ms| format!(" · {ms} ms"))
              .unwrap_or_default()
          )),
      )
  }
}

pub fn open_workspace_window(cx: &mut App, runtime: Runtime, args: Vec<String>) {
  let options = WindowOptions {
    window_bounds: Some(WindowBounds::centered(None, size(px(1280.), px(800.)), cx)),
    window_min_size: Some(size(px(800.), px(520.))),
    ..TitleBar::window_options()
  };
  gpui_kit::open_window(options, cx, |window, cx| {
    cx.set_global(AppRuntime(runtime.clone()));
    register_panel(cx, "WelcomePanel", |_, _, cx| {
      panel_handle(cx.new(|cx| WelcomePanel {
        focus: cx.focus_handle(),
      }))
    });
    register_panel(cx, "MetadataPanel", |ctx, window, cx| {
      let runtime = app_runtime(cx);
      let title = info_string(ctx.info(), "title").unwrap_or_else(|| rust_i18n::t!("app.show_schema").to_string());
      let kind = metadata_panel::MetadataKind::parse(&info_string(ctx.info(), "kind").unwrap_or_default());
      let target = info_string(ctx.info(), "target").unwrap_or_default();
      let find_value = info_string(ctx.info(), "find_value").unwrap_or_default();
      let payload = payload_from_info(ctx.info()).unwrap_or_default();
      panel_handle(cx.new(|cx| {
        MetadataPanel::new(kind, title, target, find_value, payload, runtime, window, cx)
      }))
    });
    register_panel(cx, "ResultPanel", |ctx, window, cx| {
      let runtime = app_runtime(cx);
      let page_size = load_settings(&runtime.engine.data_dir).page_size;
      let title = info_string(ctx.info(), "title").unwrap_or_else(|| rust_i18n::t!("app.query").to_string());
      let table = info_string(ctx.info(), "table");
      let sql = info_string(ctx.info(), "sql").unwrap_or_default();
      let payload = payload_from_info(ctx.info());
      let schema = info_string(ctx.info(), "schema");
      panel_handle(cx.new(|cx| {
        ResultPanel::restored(title, table, sql, payload, schema, page_size, runtime, window, cx)
      }))
    });
    register_panel(cx, "SqlPanel", |ctx, window, cx| {
      let runtime = app_runtime(cx);
      let settings = load_settings(&runtime.engine.data_dir);
      let mut sql = info_string(ctx.info(), "sql").unwrap_or_default();
      let file_path = info_string(ctx.info(), "file_path");
      let scratch_id = info_string(ctx.info(), "scratch_id").unwrap_or_else(new_id);
      if file_path.is_none() {
        if let Ok(saved) = duckling_core::files::read_scratch_sql(&runtime.engine.data_dir, &scratch_id) {
          if !saved.is_empty() {
            sql = saved;
          }
        }
      }
      let mut payload = payload_from_info(ctx.info());
      if let (Some(payload), Some(database)) = (payload.as_mut(), info_string(ctx.info(), "database")) {
        payload.database = Some(database);
      }
      let schema = info_string(ctx.info(), "schema");
      panel_handle(cx.new(|cx| {
        SqlPanel::new(
          sql,
          runtime,
          Arc::new(Mutex::new(SchemaCache::default())),
          payload,
          schema,
          settings.split_statements,
          settings.formatter,
          settings.sqlfmt_path,
          scratch_id,
          file_path,
          None,
          window,
          cx,
        )
      }))
    });
    let workspace = cx.new(|cx| Workspace::new(runtime, args, window, cx));
    register_workspace_window(window, workspace.downgrade(), cx);
    workspace.update(cx, |this, cx| this.publish_snapshot(cx));
    workspace.update(cx, |this, cx| this.finish_startup(window, cx));
    workspace
  })
  .detach_and_log_err(cx);
}

impl Drop for Workspace {
  fn drop(&mut self) {
    self.persist_all();
  }
}

#[cfg(test)]
mod snapshot_tests {
  use super::WorkspaceSnapshot;
  use crate::persist::AppSettings;

  #[test]
  fn snapshot_exposes_render_fields_without_leasing_workspace() {
    let snapshot = WorkspaceSnapshot {
      settings: AppSettings {
        default_beautify: false,
        page_size: 250,
        precision: 4,
        ..AppSettings::default()
      },
      connections: Vec::new(),
      ssh_profiles: Vec::new(),
      active_id: Some("conn-1".into()),
      schema_tree: None,
      where_history: vec!["id > 1".into()],
      order_by_history: vec!["id DESC".into()],
      data_dir: std::path::PathBuf::from("duckling-gpui"),
    };
    let cloned = snapshot.clone();
    assert!(!cloned.settings.default_beautify);
    assert_eq!(cloned.settings.page_size, 250);
    assert_eq!(cloned.settings.precision, 4);
    assert_eq!(cloned.active_id.as_deref(), Some("conn-1"));
    assert_eq!(cloned.where_history, vec!["id > 1"]);
    assert_eq!(cloned.order_by_history, vec!["id DESC"]);
    assert_eq!(cloned.data_dir, std::path::PathBuf::from("duckling-gpui"));
  }
}
