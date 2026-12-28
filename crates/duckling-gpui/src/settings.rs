use std::sync::OnceLock;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::component::group_box::GroupBoxVariant;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::setting::{
  NumberFieldOptions, RenderOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
};
use gpui_kit::component::{
  h_flex, v_flex, ActiveTheme as _, Disableable as _, IndexPath, Sizable as _, TitleBar,
  WindowExt as _,
};
use gpui_kit::*;

use crate::hotkeys::{
  bind_workspace_keys, display_key, find_conflict, is_modifier_key, normalize_key, HOTKEYS,
};
use crate::persist::AppSettings;
use crate::workspace::{
  current_workspace, current_workspace_snapshot, install_menus, remember_settings_owner,
  workspace_entities, SettingsWindowHandle,
};

type FontSelect = SelectState<SearchableVec<String>>;

pub fn apply_fonts(settings: &AppSettings, cx: &mut App) {
  gpui_kit::component::Theme::update(cx, |theme| {
    theme.font_family = settings.main_font_family.clone().into();
    theme.font_size = px(settings.font_size.clamp(10.0, 24.0));
    theme.mono_font_family = settings.code_font_family.clone().into();
    theme.mono_font_size = px(settings.code_font_size.clamp(8.0, 32.0));
  });
  cx.refresh_windows();
}

fn current_settings(cx: &App) -> AppSettings {
  current_workspace_snapshot(cx)
    .map(|snapshot| snapshot.settings)
    .unwrap_or_default()
}

const UI_FONTS: &[&str] = &[
  ".SystemUIFont",
  "Segoe UI",
  "Microsoft YaHei",
  "Segoe UI Variable",
];

const MONO_FONTS: &[&str] = &[
  "Consolas",
  "Cascadia Mono",
  "Cascadia Code",
  "Courier New",
  "Microsoft YaHei Mono",
];

fn installed_fonts() -> Vec<String> {
  static CACHE: OnceLock<Vec<String>> = OnceLock::new();
  CACHE
    .get_or_init(|| duckling_core::files::list_system_fonts().unwrap_or_default())
    .clone()
}

fn push_unique(list: &mut Vec<String>, family: &str) {
  if family.is_empty() {
    return;
  }
  if !list.iter().any(|item| item.eq_ignore_ascii_case(family)) {
    list.push(family.to_string());
  }
}

fn font_families(current: &str, preferred: &[&str], installed: &[String]) -> Vec<String> {
  let mut families = Vec::new();
  for name in preferred {
    if *name == ".SystemUIFont"
      || installed
        .iter()
        .any(|family| family.eq_ignore_ascii_case(name))
    {
      push_unique(&mut families, name);
    }
  }
  push_unique(&mut families, current);
  if installed.is_empty() {
    for name in preferred {
      push_unique(&mut families, name);
    }
  } else {
    for family in installed {
      push_unique(&mut families, family);
    }
  }
  families
}

fn font_index(families: &[String], current: &str) -> Option<IndexPath> {
  families
    .iter()
    .position(|family| family.eq_ignore_ascii_case(current))
    .map(IndexPath::new)
}

fn font_select(
  families: Vec<String>,
  current: &str,
  window: &mut Window,
  cx: &mut Context<SettingsView>,
) -> Entity<FontSelect> {
  let selected = font_index(&families, current);
  cx.new(|cx| SelectState::new(SearchableVec::new(families), selected, window, cx).searchable(true))
}

fn font_field(state: Entity<FontSelect>) -> SettingField<SharedString> {
  SettingField::render(move |options: &RenderOptions, _, _| {
    div().w(px(220.)).max_w_full().flex_shrink_0().child(
      Select::new(&state)
        .w_full()
        .with_size(options.size())
        .search_placeholder(rust_i18n::t!("app.search_fonts").to_string())
        .menu_width(px(220.))
        .menu_max_h(px(320.)),
    )
  })
}

pub struct SettingsView {
  main_font: Entity<FontSelect>,
  table_font: Entity<FontSelect>,
  code_font: Entity<FontSelect>,
  focus: FocusHandle,
  recording_hotkey: Option<&'static str>,
  hotkey_conflict: Option<String>,
  _subscriptions: Vec<Subscription>,
}

impl SettingsView {
  fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
    let _ = crate::cli_mcp::refresh_status();
    let settings = current_settings(cx);
    let installed = installed_fonts();
    let main_font = font_select(
      font_families(&settings.main_font_family, UI_FONTS, &installed),
      &settings.main_font_family,
      window,
      cx,
    );
    let table_font = font_select(
      font_families(&settings.table_font_family, MONO_FONTS, &installed),
      &settings.table_font_family,
      window,
      cx,
    );
    let code_font = font_select(
      font_families(&settings.code_font_family, MONO_FONTS, &installed),
      &settings.code_font_family,
      window,
      cx,
    );
    let subscriptions = vec![
      cx.subscribe(&main_font, |_, _, event, cx| {
        if let SelectEvent::Confirm(Some(value)) = event {
          let family = value.clone();
          with_workspace(cx, |this, cx| {
            this.settings.main_font_family = family;
            this.persist_all_and_sync(cx);
            apply_fonts(&this.settings, cx);
            cx.notify();
          });
        }
      }),
      cx.subscribe(&table_font, |_, _, event, cx| {
        if let SelectEvent::Confirm(Some(value)) = event {
          let family = value.clone();
          with_workspace(cx, |this, cx| {
            this.settings.table_font_family = family;
            this.persist_all_and_sync(cx);
            cx.refresh_windows();
            cx.notify();
          });
        }
      }),
      cx.subscribe(&code_font, |_, _, event, cx| {
        if let SelectEvent::Confirm(Some(value)) = event {
          let family = value.clone();
          with_workspace(cx, |this, cx| {
            this.settings.code_font_family = family;
            this.persist_all_and_sync(cx);
            apply_fonts(&this.settings, cx);
            cx.notify();
          });
        }
      }),
    ];
    Self {
      main_font,
      table_font,
      code_font,
      focus: cx.focus_handle(),
      recording_hotkey: None,
      hotkey_conflict: None,
      _subscriptions: subscriptions,
    }
  }
}

impl Render for SettingsView {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let view = cx.entity();
    v_flex()
      .size_full()
      .bg(cx.theme().background)
      .text_color(cx.theme().foreground)
      .track_focus(&self.focus)
      .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
        this.on_hotkey_record(event, cx);
      }))
      .child(TitleBar::new().child(rust_i18n::t!("app.settings").to_string()))
      .child(
        div().flex_1().min_h_0().child(
          Settings::new("duckling-settings")
            .with_group_variant(GroupBoxVariant::Outline)
            .pages(vec![
              appearance_page(self),
              editor_page(self),
              sql_format_page(),
              ssh_page(),
              hotkeys_page(view, self, cx),
              import_export_page(),
              csv_page(),
              cli_mcp_page(),
              about_page(),
            ]),
        ),
      )
  }
}

impl SettingsView {
  fn on_hotkey_record(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
    let Some(id) = self.recording_hotkey else {
      return;
    };
    cx.stop_propagation();
    if event.is_held {
      return;
    }
    let key = normalize_key(&event.keystroke.key);
    if key == "escape" {
      self.recording_hotkey = None;
      cx.notify();
      return;
    }
    if is_modifier_key(&key) {
      return;
    }
    let recorded = normalize_key(&event.keystroke.unparse(cx.platform_info().os));
    if recorded.is_empty() {
      return;
    }
    let overrides = current_settings(cx).hotkey_overrides;
    if let Some(other) = find_conflict(id, &recorded, &overrides) {
      self.recording_hotkey = None;
      self.hotkey_conflict = Some(
        rust_i18n::t!(
          "app.hotkey_conflict",
          name = rust_i18n::t!(other.label_key).to_string()
        )
        .to_string(),
      );
      cx.notify();
      return;
    }
    self.recording_hotkey = None;
    self.hotkey_conflict = None;
    apply_hotkey_override(id, Some(recorded), cx);
    cx.notify();
  }
}

fn apply_hotkey_override(id: &str, key: Option<String>, cx: &mut App) {
  let mut overrides = current_settings(cx).hotkey_overrides;
  match key {
    Some(value) => {
      overrides.insert(id.to_string(), value);
    }
    None => {
      overrides.remove(id);
    }
  }
  persist_hotkey_overrides(overrides, cx);
}

fn persist_hotkey_overrides(overrides: std::collections::HashMap<String, String>, cx: &mut App) {
  if let Some(ws) = current_workspace(cx) {
    ws.update(cx, |this, cx| {
      this.settings.hotkey_overrides = overrides.clone();
      this.persist_all_and_sync(cx);
    });
  }
  for ws in workspace_entities(cx) {
    ws.update(cx, |this, cx| {
      this.settings.hotkey_overrides = overrides.clone();
      this.publish_snapshot(cx);
    });
  }
  bind_workspace_keys(cx, &overrides);
  cx.refresh_windows();
}

fn with_workspace(cx: &mut App, f: impl FnOnce(&mut crate::workspace::Workspace, &mut Context<crate::workspace::Workspace>)) {
  if let Some(ws) = current_workspace(cx) {
    ws.update(cx, f);
  }
}

fn appearance_page(view: &SettingsView) -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.appearance").to_string())
    .icon(gpui_kit::component::IconName::Sun)
    .default_open(true)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.appearance").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.theme").to_string(),
            SettingField::dropdown(
              vec![
                ("light".into(), rust_i18n::t!("app.light").to_string().into()),
                ("dark".into(), rust_i18n::t!("app.dark").to_string().into()),
              ],
              |cx: &App| {
                if cx.theme().mode.is_dark() {
                  "dark".into()
                } else {
                  "light".into()
                }
              },
              |val: SharedString, cx: &mut App| {
                let dark = val.as_ref() == "dark";
                gpui_kit::component::Theme::change(
                  if dark {
                    gpui_kit::component::ThemeMode::Dark
                  } else {
                    gpui_kit::component::ThemeMode::Light
                  },
                  None,
                  cx,
                );
                with_workspace(cx, |this, cx| {
                  this.settings.dark = dark;
                  this.persist_all_and_sync(cx);
                  apply_fonts(&this.settings, cx);
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.theme_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.language").to_string(),
            SettingField::dropdown(
              vec![
                ("en".into(), "English".into()),
                ("zh-CN".into(), "简体中文".into()),
              ],
              |cx: &App| {
                current_workspace_snapshot(cx)
                  .map(|snapshot| snapshot.settings.locale.clone().into())
                  .unwrap_or_else(|| "en".into())
              },
              |val: SharedString, cx: &mut App| {
                gpui_kit::component::set_locale(val.as_ref());
                with_workspace(cx, |this, cx| {
                  this.settings.locale = val.to_string();
                  this.persist_all_and_sync(cx);
                  install_menus(cx);
                  cx.refresh_windows();
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.language_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.main_font_family").to_string(),
            font_field(view.main_font.clone()),
          )
          .description(rust_i18n::t!("app.main_font_family_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.font_size").to_string(),
            SettingField::number_input(
              NumberFieldOptions {
                min: 10.0,
                max: 24.0,
                ..Default::default()
              },
              |cx: &App| current_settings(cx).font_size as f64,
              |val: f64, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.font_size = (val as f32).clamp(10.0, 24.0);
                  this.persist_all_and_sync(cx);
                  apply_fonts(&this.settings, cx);
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.font_size_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.table_font_family").to_string(),
            font_field(view.table_font.clone()),
          )
          .description(rust_i18n::t!("app.table_font_family_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.table_font_size").to_string(),
            SettingField::number_input(
              NumberFieldOptions {
                min: 8.0,
                max: 32.0,
                ..Default::default()
              },
              |cx: &App| current_settings(cx).table_font_size as f64,
              |val: f64, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.table_font_size = (val as f32).clamp(8.0, 32.0);
                  this.persist_all_and_sync(cx);
                  cx.refresh_windows();
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.table_font_size_hint").to_string()),
        ),
    )
}

fn editor_page(view: &SettingsView) -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.editor").to_string())
    .icon(gpui_kit::component::IconName::FileText)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.editor").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.code_font_family").to_string(),
            font_field(view.code_font.clone()),
          )
          .description(rust_i18n::t!("app.code_font_family_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.code_font_size").to_string(),
            SettingField::number_input(
              NumberFieldOptions {
                min: 8.0,
                max: 32.0,
                ..Default::default()
              },
              |cx: &App| current_settings(cx).code_font_size as f64,
              |val: f64, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.code_font_size = (val as f32).clamp(8.0, 32.0);
                  this.persist_all_and_sync(cx);
                  apply_fonts(&this.settings, cx);
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.code_font_size_hint").to_string()),
        ),
    )
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.query").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.float_precision").to_string(),
            SettingField::number_input(
              NumberFieldOptions {
                min: 0.0,
                max: 12.0,
                ..Default::default()
              },
              |cx: &App| current_settings(cx).precision as f64,
              |val: f64, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.precision = crate::grid_layout::clamp_precision(val.round() as u8);
                  this.persist_all_and_sync(cx);
                  cx.refresh_windows();
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.float_precision_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.default_beautify").to_string(),
            SettingField::switch(
              |cx: &App| {
                current_workspace_snapshot(cx)
                  .map(|snapshot| snapshot.settings.default_beautify)
                  .unwrap_or(true)
              },
              |val: bool, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.default_beautify = val;
                  this.persist_all_and_sync(cx);
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.default_beautify_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.page_size").to_string(),
            SettingField::dropdown(
              vec![
                ("50".into(), "50".into()),
                ("100".into(), "100".into()),
                ("200".into(), "200".into()),
                ("500".into(), "500".into()),
                ("1000".into(), "1000".into()),
                ("5000".into(), "5000".into()),
              ],
              |cx: &App| {
                current_workspace_snapshot(cx)
                  .map(|snapshot| snapshot.settings.page_size.to_string().into())
                  .unwrap_or_else(|| "100".into())
              },
              |val: SharedString, cx: &mut App| {
                if let Ok(size) = val.parse::<usize>() {
                  with_workspace(cx, |this, cx| {
                    this.settings.page_size = size;
                    this.persist_all_and_sync(cx);
                    cx.notify();
                  });
                }
              },
            ),
          )
          .description(rust_i18n::t!("app.page_size_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.session_idle").to_string(),
            SettingField::dropdown(
              vec![
                ("60".into(), rust_i18n::t!("app.idle_1m").to_string().into()),
                ("300".into(), rust_i18n::t!("app.idle_5m").to_string().into()),
                ("900".into(), rust_i18n::t!("app.idle_15m").to_string().into()),
              ],
              |cx: &App| {
                current_workspace_snapshot(cx)
                  .map(|snapshot| snapshot.settings.session_idle_secs.to_string().into())
                  .unwrap_or_else(|| "300".into())
              },
              |val: SharedString, cx: &mut App| {
                if let Ok(secs) = val.parse::<u64>() {
                  with_workspace(cx, |this, cx| {
                    this.settings.session_idle_secs = secs;
                    this.runtime.engine.set_session_idle_ttl(secs);
                    this.persist_all_and_sync(cx);
                    cx.notify();
                  });
                }
              },
            ),
          )
          .description(rust_i18n::t!("app.session_idle_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.split_statements").to_string(),
            SettingField::switch(
              |cx: &App| {
                current_workspace_snapshot(cx)
                  .map(|snapshot| snapshot.settings.split_statements)
                  .unwrap_or(false)
              },
              |val: bool, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.split_statements = val;
                  this.persist_all_and_sync(cx);
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.split_hint").to_string()),
        ),
    )
}

fn sql_format_page() -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.sql_format").to_string())
    .icon(gpui_kit::component::IconName::Replace)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.sql_format").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.formatter").to_string(),
            SettingField::dropdown(
              vec![
                ("sqlformat".into(), "sqlformat".into()),
                ("sqlfmt".into(), "sqlfmt".into()),
              ],
              |cx: &App| {
                current_workspace_snapshot(cx)
                  .map(|snapshot| snapshot.settings.formatter.clone().into())
                  .unwrap_or_else(|| "sqlformat".into())
              },
              |val: SharedString, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.formatter = val.to_string();
                  this.persist_all_and_sync(cx);
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.formatter_hint").to_string()),
        ),
    )
}

fn ssh_page() -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.ssh_profiles").to_string())
    .icon(gpui_kit::component::IconName::HardDrive)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.ssh_profiles").to_string())
        .item(SettingItem::new(
          rust_i18n::t!("app.add_ssh_profile").to_string(),
          SettingField::render(|options, _, cx| {
            let profiles = current_workspace_snapshot(cx)
              .map(|snapshot| {
                snapshot
                  .ssh_profiles
                  .iter()
                  .map(|profile| {
                    (
                      profile.id.clone(),
                      format!("{} · {}", profile.name, profile.host),
                    )
                  })
                  .collect::<Vec<_>>()
              })
              .unwrap_or_default();
            gpui_kit::component::v_flex()
              .gap_2()
              .children(profiles.into_iter().map(|(id, label)| {
                let edit_id = id.clone();
                let delete_id = id.clone();
                h_flex()
                  .gap_2()
                  .child(
                    gpui_kit::div()
                      .flex_1()
                      .text_sm()
                      .text_color(cx.theme().muted_foreground)
                      .child(label),
                  )
                  .child(
                    Button::new(format!("edit-ssh-{id}"))
                      .outline()
                      .label(rust_i18n::t!("app.edit").to_string())
                      .with_size(options.size())
                      .on_click(move |_, window, cx| {
                        with_workspace(cx, |this, cx| {
                          this.edit_ssh_profile(edit_id.clone(), window, cx)
                        });
                      }),
                  )
                  .child(
                    Button::new(format!("delete-ssh-{id}"))
                      .outline()
                      .label(rust_i18n::t!("app.delete").to_string())
                      .with_size(options.size())
                      .on_click(move |_, _, cx| {
                        with_workspace(cx, |this, cx| this.delete_ssh_profile(&delete_id, cx));
                      }),
                  )
              }))
              .child(
                Button::new("add-ssh")
                  .outline()
                  .label(rust_i18n::t!("app.add_ssh_profile").to_string())
                  .with_size(options.size())
                  .on_click(|_, window, cx| {
                    with_workspace(cx, |this, cx| this.open_ssh_profile_dialog(window, cx));
                  }),
              )
          }),
        )),
    )
}

fn hotkeys_page(view: Entity<SettingsView>, state: &SettingsView, cx: &App) -> SettingPage {
  let recording = state.recording_hotkey;
  let conflict = state.hotkey_conflict.clone();
  let overrides = current_settings(cx).hotkey_overrides;
  let mut group = SettingGroup::new()
    .title(rust_i18n::t!("app.hotkeys").to_string())
    .item(SettingItem::new(
      rust_i18n::t!("app.hotkey_hint").to_string(),
      SettingField::render(|_, _, _| div().text_sm().child(rust_i18n::t!("app.hotkey_hint").to_string())),
    ));
  for def in HOTKEYS {
    let id = def.id;
    let view = view.clone();
    let label = rust_i18n::t!(def.label_key).to_string();
    let shown = if recording == Some(id) {
      rust_i18n::t!("app.press_keys").to_string()
    } else {
      display_key(def, &overrides)
    };
    let overridden = overrides.contains_key(id);
    group = group.item(SettingItem::new(
      label,
      SettingField::render(move |options, _, _cx| {
        let view = view.clone();
        let reset_view = view.clone();
        h_flex()
          .gap_2()
          .items_center()
          .when(overridden, |row| {
            row.child(
              Button::new(SharedString::from(format!("hotkey-reset-{id}")))
                .ghost()
                .label(rust_i18n::t!("app.reset_hotkey").to_string())
                .with_size(options.size())
                .on_click(move |_, _, cx| {
                  reset_view.update(cx, |this, cx| {
                    this.recording_hotkey = None;
                    this.hotkey_conflict = None;
                    apply_hotkey_override(id, None, cx);
                    cx.notify();
                  });
                }),
            )
          })
          .child(
            Button::new(SharedString::from(format!("hotkey-{id}")))
              .outline()
              .label(shown.clone())
              .with_size(options.size())
              .on_click({
                let view = view.clone();
                move |_, window, cx| {
                  view.update(cx, |this, cx| {
                    this.recording_hotkey = Some(id);
                    this.hotkey_conflict = None;
                    this.focus.focus(window, cx);
                    cx.notify();
                  });
                }
              }),
          )
          .into_any_element()
      }),
    ));
  }
  if let Some(message) = conflict {
    group = group.item(SettingItem::new(
      rust_i18n::t!("app.hotkeys").to_string(),
      SettingField::render(move |_, _, _| div().text_sm().child(message.clone())),
    ));
  }
  let reset_view = view.clone();
  group = group.item(SettingItem::new(
    rust_i18n::t!("app.reset_all").to_string(),
    SettingField::render(move |options, _, _| {
      let reset_view = reset_view.clone();
      Button::new("hotkey-reset-all")
        .outline()
        .label(rust_i18n::t!("app.reset_all").to_string())
        .with_size(options.size())
        .on_click(move |_, _, cx| {
          reset_view.update(cx, |this, cx| {
            this.recording_hotkey = None;
            this.hotkey_conflict = None;
            persist_hotkey_overrides(std::collections::HashMap::new(), cx);
            cx.notify();
          });
        })
    }),
  ));
  SettingPage::new(rust_i18n::t!("app.hotkeys").to_string())
    .icon(gpui_kit::component::IconName::Settings)
    .group(group)
}

fn import_export_page() -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.import_export").to_string())
    .icon(gpui_kit::component::IconName::HardDrive)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.connection").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.import_from_tauri").to_string(),
            SettingField::render(|options, _, _| {
              Button::new("import-tauri")
                .outline()
                .label(rust_i18n::t!("app.import_from_tauri").to_string())
                .with_size(options.size())
                .on_click(|_, window, cx| {
                  with_workspace(cx, |this, cx| this.import_from_tauri(window, cx));
                })
            }),
          )
          .description(rust_i18n::t!("app.import_tauri_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.export_connections").to_string(),
            SettingField::render(|options, _, _| {
              Button::new("export-conns")
                .outline()
                .label(rust_i18n::t!("app.export_connections").to_string())
                .with_size(options.size())
                .on_click(|_, window, cx| {
                  with_workspace(cx, |this, cx| this.export_connections(window, cx));
                })
            }),
          )
          .description(rust_i18n::t!("app.export_connections_hint").to_string()),
        )
        .item(
          SettingItem::new(
            rust_i18n::t!("app.import_connections").to_string(),
            SettingField::render(|options, _, _| {
              Button::new("import-conns")
                .outline()
                .label(rust_i18n::t!("app.import_connections").to_string())
                .with_size(options.size())
                .on_click(|_, window, cx| {
                  with_workspace(cx, |this, cx| this.import_connections(window, cx));
                })
            }),
          )
          .description(rust_i18n::t!("app.import_connections_hint").to_string()),
        ),
    )
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.sql_folders").to_string())
        .item(SettingItem::new(
          rust_i18n::t!("app.add_sql_folder").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("add-sql-folder")
              .outline()
              .label(rust_i18n::t!("app.add_sql_folder").to_string())
              .with_size(options.size())
              .on_click(|_, window, cx| {
                with_workspace(cx, |this, cx| this.add_sql_folder(window, cx));
              })
          }),
        )),
    )
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.ssh_profiles").to_string())
        .item(SettingItem::new(
          rust_i18n::t!("app.add_ssh_profile").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("add-ssh")
              .outline()
              .label(rust_i18n::t!("app.add_ssh_profile").to_string())
              .with_size(options.size())
              .on_click(|_, window, cx| {
                with_workspace(cx, |this, cx| this.open_ssh_profile_dialog(window, cx));
              })
          }),
        )),
    )
}

fn csv_text_field(
  label_key: &'static str,
  hint_key: &'static str,
  get: fn(&crate::file_read::CsvReadParams) -> String,
  set: fn(&mut crate::file_read::CsvReadParams, String),
) -> SettingItem {
  SettingItem::new(
    rust_i18n::t!(label_key).to_string(),
    SettingField::input(
      move |cx: &App| get(&current_settings(cx).csv).into(),
      move |val: SharedString, cx: &mut App| {
        with_workspace(cx, |this, cx| {
          set(&mut this.settings.csv, val.to_string());
          this.persist_all_and_sync(cx);
          cx.notify();
        });
      },
    ),
  )
  .description(rust_i18n::t!(hint_key).to_string())
}

fn csv_page() -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.csv").to_string())
    .icon(gpui_kit::component::IconName::FileText)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.csv").to_string())
        .item(csv_text_field(
          "app.csv_delim",
          "app.csv_delim_hint",
          |csv| csv.delim.clone(),
          |csv, value| csv.delim = value,
        ))
        .item(csv_text_field(
          "app.csv_quote",
          "app.csv_quote_hint",
          |csv| csv.quote.clone(),
          |csv, value| csv.quote = value,
        ))
        .item(csv_text_field(
          "app.csv_escape",
          "app.csv_escape_hint",
          |csv| csv.escape.clone(),
          |csv, value| csv.escape = value,
        ))
        .item(csv_text_field(
          "app.csv_new_line",
          "app.csv_new_line_hint",
          |csv| csv.new_line.clone(),
          |csv, value| csv.new_line = value,
        ))
        .item(
          SettingItem::new(
            rust_i18n::t!("app.csv_header").to_string(),
            SettingField::dropdown(
              vec![
                ("".into(), rust_i18n::t!("app.csv_header_auto").to_string().into()),
                ("true".into(), rust_i18n::t!("app.csv_header_true").to_string().into()),
                ("false".into(), rust_i18n::t!("app.csv_header_false").to_string().into()),
              ],
              |cx: &App| current_settings(cx).csv.header.clone().into(),
              |val: SharedString, cx: &mut App| {
                with_workspace(cx, |this, cx| {
                  this.settings.csv.header = val.to_string();
                  this.persist_all_and_sync(cx);
                  cx.notify();
                });
              },
            ),
          )
          .description(rust_i18n::t!("app.csv_header_hint").to_string()),
        ),
    )
}

fn cli_mcp_page() -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.cli_mcp").to_string())
    .icon(gpui_kit::component::IconName::Settings)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.cli_mcp").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.cli_program").to_string(),
            SettingField::render(|_, _, cx| {
              let text = crate::cli_mcp::cached_status()
                .map(|status| status.exe_path)
                .unwrap_or_else(|| "—".into());
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(text)
            }),
          )
          .description(rust_i18n::t!("app.cli_mcp_hint").to_string()),
        )
        .item(SettingItem::new(
          rust_i18n::t!("app.cli_status").to_string(),
          SettingField::render(|_, _, cx| {
            let available = crate::cli_mcp::cached_status()
              .map(|status| status.available)
              .unwrap_or(false);
            let text = if available {
              rust_i18n::t!("app.cli_available").to_string()
            } else {
              rust_i18n::t!("app.cli_unavailable").to_string()
            };
            div()
              .text_sm()
              .text_color(cx.theme().muted_foreground)
              .child(text)
          }),
        ))
        .item(SettingItem::new(
          rust_i18n::t!("app.cli_resolved").to_string(),
          SettingField::render(|_, _, cx| {
            let text = crate::cli_mcp::cached_status()
              .and_then(|status| status.resolved_path)
              .unwrap_or_else(|| "—".into());
            div()
              .text_sm()
              .text_color(cx.theme().muted_foreground)
              .child(text)
          }),
        ))
        .item(
          SettingItem::new(
            rust_i18n::t!("app.cli_install").to_string(),
            SettingField::render(|options, _, _| {
              let available = crate::cli_mcp::cached_status()
                .map(|status| status.available)
                .unwrap_or(false);
              Button::new("cli-install")
                .outline()
                .label(rust_i18n::t!("app.cli_install").to_string())
                .with_size(options.size())
                .disabled(available)
                .on_click(|_, window, cx| match crate::cli_mcp::install() {
                  Ok(_) => {
                    cx.refresh_windows();
                    window.push_notification(
                      (
                        gpui_kit::component::notification::NotificationType::Success,
                        rust_i18n::t!("app.cli_installed").to_string(),
                      ),
                      cx,
                    );
                  }
                  Err(err) => window.push_notification(
                    (
                      gpui_kit::component::notification::NotificationType::Error,
                      rust_i18n::t!("app.cli_install_failed", error = err).to_string(),
                    ),
                    cx,
                  ),
                })
            }),
          )
          .description(rust_i18n::t!("app.cli_path_hint").to_string()),
        )
        .item(SettingItem::new(
          rust_i18n::t!("app.cli_remove").to_string(),
          SettingField::render(|options, _, _| {
            let status = crate::cli_mcp::cached_status();
            let disabled = status
              .as_ref()
              .map(|item| !item.managed || item.system_managed)
              .unwrap_or(true);
            Button::new("cli-remove")
              .outline()
              .label(rust_i18n::t!("app.cli_remove").to_string())
              .with_size(options.size())
              .disabled(disabled)
              .on_click(|_, window, cx| match crate::cli_mcp::uninstall() {
                Ok(_) => {
                  cx.refresh_windows();
                  window.push_notification(
                    (
                      gpui_kit::component::notification::NotificationType::Success,
                      rust_i18n::t!("app.cli_removed").to_string(),
                    ),
                    cx,
                  );
                }
                Err(err) => window.push_notification(
                  (
                    gpui_kit::component::notification::NotificationType::Error,
                    rust_i18n::t!("app.cli_remove_failed", error = err).to_string(),
                  ),
                  cx,
                ),
              })
          }),
        ))
        .item(SettingItem::new(
          rust_i18n::t!("app.refresh").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("cli-refresh")
              .outline()
              .label(rust_i18n::t!("app.refresh").to_string())
              .with_size(options.size())
              .on_click(|_, window, cx| match crate::cli_mcp::refresh_status() {
                Ok(_) => {
                  cx.refresh_windows();
                  window.push_notification(
                    (
                      gpui_kit::component::notification::NotificationType::Info,
                      rust_i18n::t!("app.cli_status_refreshed").to_string(),
                    ),
                    cx,
                  );
                }
                Err(err) => window.push_notification(
                  (
                    gpui_kit::component::notification::NotificationType::Error,
                    rust_i18n::t!("app.cli_status_failed", error = err).to_string(),
                  ),
                  cx,
                ),
              })
          }),
        )),
    )
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.mcp_config").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.mcp_config").to_string(),
            SettingField::render(|_, _, cx| {
              let config = crate::cli_mcp::mcp_config(crate::cli_mcp::cached_status().as_ref());
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(config)
            }),
          )
          .description(rust_i18n::t!("app.mcp_config_hint").to_string()),
        )
        .item(SettingItem::new(
          rust_i18n::t!("app.copy_mcp_config").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("copy-mcp")
              .outline()
              .label(rust_i18n::t!("app.copy_mcp_config").to_string())
              .with_size(options.size())
              .on_click(|_, window, cx| {
                let config = crate::cli_mcp::mcp_config(crate::cli_mcp::cached_status().as_ref());
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(config));
                window.push_notification(
                  (
                    gpui_kit::component::notification::NotificationType::Success,
                    rust_i18n::t!("app.mcp_config_copied").to_string(),
                  ),
                  cx,
                );
              })
          }),
        ))
        .item(SettingItem::new(
          rust_i18n::t!("app.copy_program_path").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("copy-cli-path")
              .outline()
              .label(rust_i18n::t!("app.copy_program_path").to_string())
              .with_size(options.size())
              .on_click(|_, window, cx| {
                let path = crate::cli_mcp::cached_status()
                  .map(|status| status.exe_path)
                  .unwrap_or_default();
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(path));
                window.push_notification(
                  (
                    gpui_kit::component::notification::NotificationType::Success,
                    rust_i18n::t!("app.program_path_copied").to_string(),
                  ),
                  cx,
                );
              })
          }),
        )),
    )
}

fn about_page() -> SettingPage {
  SettingPage::new(rust_i18n::t!("app.about").to_string())
    .icon(gpui_kit::component::IconName::Info)
    .group(
      SettingGroup::new()
        .title(rust_i18n::t!("app.about").to_string())
        .item(
          SettingItem::new(
            rust_i18n::t!("app.diagnostics").to_string(),
            SettingField::render(|_, _, cx| {
              let dir = current_workspace_snapshot(cx)
                .map(|snapshot| snapshot.data_dir)
                .unwrap_or_default();
              let label = dir
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(crate::identity::APP_ID)
                .to_string();
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label)
            }),
          )
          .description(rust_i18n::t!("app.data_dir_hint").to_string()),
        )
        .item(SettingItem::new(
          rust_i18n::t!("app.open_data_dir").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("open-data-dir")
              .outline()
              .label(rust_i18n::t!("app.open_data_dir").to_string())
              .with_size(options.size())
              .on_click(|_, _, cx| {
                let dir = current_workspace_snapshot(cx)
                  .map(|snapshot| snapshot.data_dir)
                  .unwrap_or_else(crate::identity::data_dir);
                let _ = std::fs::create_dir_all(&dir);
                if let Err(err) = open::that(&dir) {
                  log::warn!("open data directory: {err}");
                }
              })
          }),
        ))
        .item(SettingItem::new(
          rust_i18n::t!("app.check_updates").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("check-updates")
              .outline()
              .label(rust_i18n::t!("app.check_updates").to_string())
              .with_size(options.size())
              .on_click(|_, window, cx| {
                crate::update::check_for_updates(window, cx);
              })
          }),
        ))
        .item(SettingItem::new(
          rust_i18n::t!("app.hotkeys").to_string(),
          SettingField::render(|options, _, _| {
            Button::new("hotkeys")
              .outline()
              .label(rust_i18n::t!("app.hotkeys").to_string())
              .with_size(options.size())
              .on_click(|_, window, cx| {
                crate::workspace::open_hotkeys_dialog(window, cx);
              })
          }),
        )),
    )
}

pub fn open_settings_window(owner: &Window, cx: &mut App) {
  let owner_id = owner.window_handle().window_id();
  if let Some(handle) = cx.try_global::<SettingsWindowHandle>().map(|handle| handle.0) {
    if handle
      .update(cx, |_, window, _| {
        window.activate_window();
      })
      .is_ok()
    {
      remember_settings_owner(owner_id, handle.window_id(), cx);
      return;
    }
  }
  let options = WindowOptions {
    window_bounds: Some(WindowBounds::centered(None, size(px(920.), px(640.)), cx)),
    window_min_size: Some(size(px(720.), px(480.))),
    ..TitleBar::window_options()
  };
  let task = gpui_kit::open_window(options, cx, |window, cx| {
    cx.new(|cx| SettingsView::new(window, cx))
  });
  cx.spawn(async move |cx| {
    if let Ok((handle, _)) = task.await {
      let _ = cx.update(|cx| {
        remember_settings_owner(owner_id, handle.window_id(), cx);
        cx.set_global(SettingsWindowHandle(handle));
      });
    }
  })
  .detach();
}

#[cfg(test)]
mod tests {
  use super::{font_families, MONO_FONTS, UI_FONTS};

  #[test]
  fn font_families_prefers_installed_defaults_then_system_fonts() {
    let installed = vec![
      "Arial".into(),
      "Consolas".into(),
      "Segoe UI".into(),
      "SimSun".into(),
    ];
    let ui = font_families(".SystemUIFont", UI_FONTS, &installed);
    assert_eq!(ui[0], ".SystemUIFont");
    assert!(ui.iter().any(|family| family == "Segoe UI"));
    assert!(ui.iter().any(|family| family == "Arial"));
    assert!(ui.iter().any(|family| family == "SimSun"));
    assert!(!ui.iter().any(|family| family == "Microsoft YaHei"));

    let mono = font_families("Cascadia Mono", MONO_FONTS, &installed);
    assert_eq!(mono[0], "Consolas");
    assert!(mono.iter().any(|family| family == "Cascadia Mono"));
    assert!(mono.iter().any(|family| family == "Arial"));
    assert!(!mono.iter().any(|family| family == "Courier New"));
  }

  #[test]
  fn font_families_falls_back_when_system_list_is_empty() {
    let ui = font_families("Custom UI", UI_FONTS, &[]);
    assert_eq!(ui[0], ".SystemUIFont");
    assert!(ui.iter().any(|family| family == "Custom UI"));
    assert!(ui.iter().any(|family| family == "Segoe UI"));
  }
}
