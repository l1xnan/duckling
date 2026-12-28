
use std::collections::HashMap;

use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{
  h_flex, v_flex, WindowExt as _,
};
use gpui_kit::*;

use crate::actions::*;
use crate::hotkeys::{display_key, HOTKEYS};

pub(crate) fn open_hotkeys_dialog(window: &mut Window, cx: &mut App) {
  let overrides = crate::workspace::current_workspace_snapshot(cx)
    .map(|snapshot| snapshot.settings.hotkey_overrides.clone())
    .unwrap_or_default();
  window.open_dialog(cx, move |dialog, _, _| {
    let mut list = v_flex().gap_2();
    for def in HOTKEYS {
      list = list.child(hotkey_row(
        &display_key(def, &overrides),
        rust_i18n::t!(def.label_key).to_string(),
      ));
    }
    dialog
      .title(rust_i18n::t!("app.hotkeys").to_string())
      .w(px(420.))
      .child(list)
  });
}

fn hotkey_row(keys: &str, label: String) -> impl IntoElement {
  h_flex()
    .w_full()
    .items_center()
    .justify_between()
    .gap_3()
    .child(div().text_sm().child(label))
    .child(Kbd::label(keys.to_string()))
}

pub fn bind_keys(cx: &mut App, overrides: &HashMap<String, String>) {
  crate::hotkeys::bind_workspace_keys(cx, overrides);
}

fn build_menus() -> Vec<Menu> {
  vec![
    Menu::new(rust_i18n::t!("app.name").to_string()).items(vec![
      MenuItem::action(rust_i18n::t!("app.new_sql").to_string(), NewSql),
      MenuItem::action(rust_i18n::t!("app.add_connection").to_string(), AddConnection),
      MenuItem::separator(),
      MenuItem::action(rust_i18n::t!("app.settings").to_string(), OpenSettings),
      MenuItem::action(rust_i18n::t!("app.new_window").to_string(), NewWindow),
      MenuItem::separator(),
      MenuItem::action(rust_i18n::t!("app.quit").to_string(), QuitApp),
    ]),
    Menu::new(rust_i18n::t!("app.query").to_string()).items(vec![
      MenuItem::action(rust_i18n::t!("app.run").to_string(), RunSql),
      MenuItem::action(rust_i18n::t!("app.run_new_tab").to_string(), RunSqlNewTab),
      MenuItem::action(rust_i18n::t!("app.cancel").to_string(), CancelQuery),
      MenuItem::action(rust_i18n::t!("app.format").to_string(), FormatSql),
      MenuItem::action(rust_i18n::t!("app.explain").to_string(), ExplainSql),
      MenuItem::action(rust_i18n::t!("app.bookmark").to_string(), BookmarkSql),
    ]),
    Menu::new(rust_i18n::t!("app.view").to_string()).items(vec![
      MenuItem::action(rust_i18n::t!("app.light").to_string(), ToggleLight),
      MenuItem::action(rust_i18n::t!("app.dark").to_string(), ToggleDark),
      MenuItem::action(rust_i18n::t!("app.open_anything").to_string(), OpenAnything),
    ]),
    Menu::new(rust_i18n::t!("app.help").to_string()).items(vec![
      MenuItem::action(rust_i18n::t!("app.hotkeys").to_string(), OpenHotkeys),
      MenuItem::action(rust_i18n::t!("app.check_updates").to_string(), CheckUpdates),
    ]),
  ]
}

pub fn install_menus(cx: &mut App) {
  let menus = build_menus();
  let owned = build_menus().into_iter().map(|m| m.owned()).collect();
  cx.set_menus(menus);
  gpui_kit::component::GlobalState::global_mut(cx).set_app_menus(owned);
}
