use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::*;

use crate::actions::*;

#[derive(Clone, Copy)]
pub struct HotkeyDef {
  pub id: &'static str,
  pub label_key: &'static str,
  pub default_keys: &'static [&'static str],
  pub context: Option<&'static str>,
  make_action: fn() -> Box<dyn Action>,
}

pub const HOTKEYS: &[HotkeyDef] = &[
  HotkeyDef {
    id: "run",
    label_key: "app.run",
    default_keys: &["ctrl-enter", "cmd-enter"],
    context: Some("SqlEditor"),
    make_action: || Box::new(RunSql),
  },
  HotkeyDef {
    id: "open_anything",
    label_key: "app.open_anything",
    default_keys: &["ctrl-p", "cmd-p"],
    context: None,
    make_action: || Box::new(OpenAnything),
  },
  HotkeyDef {
    id: "new_sql",
    label_key: "app.new_sql",
    default_keys: &["ctrl-n", "cmd-n"],
    context: None,
    make_action: || Box::new(NewSql),
  },
  HotkeyDef {
    id: "save",
    label_key: "app.save",
    default_keys: &["ctrl-s", "cmd-s"],
    context: Some("SqlEditor"),
    make_action: || Box::new(SaveSql),
  },
  HotkeyDef {
    id: "settings",
    label_key: "app.settings",
    default_keys: &["ctrl-,", "cmd-,"],
    context: None,
    make_action: || Box::new(OpenSettings),
  },
  HotkeyDef {
    id: "hotkeys",
    label_key: "app.hotkeys",
    default_keys: &["ctrl-/", "cmd-/"],
    context: None,
    make_action: || Box::new(OpenHotkeys),
  },
  HotkeyDef {
    id: "copy_csv",
    label_key: "app.copy_csv",
    default_keys: &["ctrl-c", "cmd-c"],
    context: Some("ResultGrid"),
    make_action: || Box::new(CopyCsv),
  },
  HotkeyDef {
    id: "toggle_sidebar",
    label_key: "app.toggle_sidebar",
    default_keys: &["ctrl-b", "cmd-b"],
    context: None,
    make_action: || Box::new(ToggleSidebar),
  },
  HotkeyDef {
    id: "close_tab",
    label_key: "app.close_tab",
    default_keys: &["ctrl-w", "cmd-w"],
    context: None,
    make_action: || Box::new(CloseTab),
  },
  HotkeyDef {
    id: "reveal_tab",
    label_key: "app.reveal_current_tab",
    default_keys: &["ctrl-shift-e", "cmd-shift-e"],
    context: None,
    make_action: || Box::new(RevealCurrentTab),
  },
  HotkeyDef {
    id: "tree_rename",
    label_key: "app.rename",
    default_keys: &["f2"],
    context: Some("ExplorerTree"),
    make_action: || Box::new(TreeRename),
  },
  HotkeyDef {
    id: "tree_properties",
    label_key: "app.properties",
    default_keys: &["f3"],
    context: Some("ExplorerTree"),
    make_action: || Box::new(TreeProperties),
  },
  HotkeyDef {
    id: "tree_editor",
    label_key: "app.new_sql",
    default_keys: &["f4"],
    context: Some("ExplorerTree"),
    make_action: || Box::new(TreeEditor),
  },
  HotkeyDef {
    id: "tree_refresh",
    label_key: "app.refresh",
    default_keys: &["f5"],
    context: Some("ExplorerTree"),
    make_action: || Box::new(TreeRefresh),
  },
  HotkeyDef {
    id: "tree_delete",
    label_key: "app.delete",
    default_keys: &["delete"],
    context: Some("ExplorerTree"),
    make_action: || Box::new(TreeDelete),
  },
];

#[derive(Clone)]
struct BoundHotkey {
  key: String,
  action_name: SharedString,
  context: Option<&'static str>,
}

struct BoundHotkeys {
  items: Vec<BoundHotkey>,
}

impl Global for BoundHotkeys {}

pub fn hotkey_def(id: &str) -> Option<&'static HotkeyDef> {
  HOTKEYS.iter().find(|item| item.id == id)
}

pub fn normalize_key(key: &str) -> String {
  key.trim().to_ascii_lowercase()
}

pub fn effective_keys(def: &HotkeyDef, overrides: &HashMap<String, String>) -> Vec<String> {
  if let Some(over) = overrides.get(def.id) {
    let key = normalize_key(over);
    if !key.is_empty() {
      return vec![key];
    }
  }
  def.default_keys.iter().map(|key| (*key).to_string()).collect()
}

pub fn display_key(def: &HotkeyDef, overrides: &HashMap<String, String>) -> String {
  let keys = effective_keys(def, overrides);
  let preferred = keys
    .iter()
    .find(|key| key.starts_with("ctrl-") || !key.starts_with("cmd-"))
    .cloned()
    .or_else(|| keys.first().cloned())
    .unwrap_or_default();
  format_key(&preferred)
}

pub fn format_key(key: &str) -> String {
  key
    .split('-')
    .filter(|part| !part.is_empty())
    .map(|part| match part {
      "ctrl" | "control" => "Ctrl".to_string(),
      "cmd" | "platform" | "win" | "super" => "Win".to_string(),
      "alt" => "Alt".to_string(),
      "shift" => "Shift".to_string(),
      "enter" => "Enter".to_string(),
      other if other.len() == 1 => other.to_ascii_uppercase(),
      other => {
        let mut chars = other.chars();
        match chars.next() {
          Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
          None => String::new(),
        }
      }
    })
    .collect::<Vec<_>>()
    .join("+")
}

pub fn find_conflict(
  id: &str,
  key: &str,
  overrides: &HashMap<String, String>,
) -> Option<&'static HotkeyDef> {
  let key = normalize_key(key);
  HOTKEYS.iter().find(|def| {
    def.id != id && effective_keys(def, overrides).iter().any(|item| item == &key)
  })
}

pub fn is_modifier_key(key: &str) -> bool {
  matches!(
    normalize_key(key).as_str(),
    "ctrl" | "control" | "shift" | "alt" | "cmd" | "platform" | "win" | "super" | "fn"
  )
}

pub fn bind_workspace_keys(cx: &mut App, overrides: &HashMap<String, String>) {
  unbind_workspace_keys(cx);
  let mut bound = Vec::new();
  for def in HOTKEYS {
    for key in effective_keys(def, overrides) {
      if bind_one(cx, &key, (def.make_action)(), def.context) {
        bound.push(BoundHotkey {
          key,
          action_name: (def.make_action)().name().into(),
          context: def.context,
        });
      }
    }
  }
  cx.set_global(BoundHotkeys { items: bound });
}

fn unbind_workspace_keys(cx: &mut App) {
  let Some(bound) = cx.try_global::<BoundHotkeys>().cloned_items() else {
    return;
  };
  for item in bound {
    let _ = bind_one(
      cx,
      &item.key,
      Box::new(Unbind(item.action_name)),
      item.context,
    );
  }
}

trait BoundHotkeysExt {
  fn cloned_items(&self) -> Option<Vec<BoundHotkey>>;
}

impl BoundHotkeysExt for Option<&BoundHotkeys> {
  fn cloned_items(&self) -> Option<Vec<BoundHotkey>> {
    self.map(|bound| bound.items.clone())
  }
}

fn bind_one(cx: &mut App, key: &str, action: Box<dyn Action>, context: Option<&str>) -> bool {
  let predicate = context.and_then(|source| {
    KeyBindingContextPredicate::parse(source)
      .ok()
      .map(|parsed| Rc::new(parsed))
  });
  match KeyBinding::load(key, action, predicate, false, None, cx) {
    Ok(binding) => {
      cx.bind_keys([binding]);
      true
    }
    Err(err) => {
      log::warn!("invalid hotkey {key}: {err}");
      false
    }
  }
}
