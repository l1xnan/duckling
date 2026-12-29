#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod analysis;
mod capabilities;
mod cli_mcp;
mod copy;
mod dialect_icons;
mod dialect_select;
mod editor;
mod editor_session;
mod file_read;
mod folder_drop;
mod folder_ops;
mod reveal;
mod schema_cache;
mod grid;
mod grid_layout;
mod hotkeys;
mod identity;
mod model;
mod persist;
mod query_request;
mod runtime;
mod schema_objects;
mod settings;
mod sql;
mod tab_title;
mod update;
mod workspace;

rust_i18n::i18n!("locales", fallback = "en");

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

use crate::persist::load_settings;
use crate::runtime::Runtime;
use crate::workspace::open_workspace_window;

fn main() {
  if cli_mcp::should_dispatch_cli(std::env::args()) {
    duckling_cli::app_data::set_cli_overrides(None, Some(identity::APP_ID));
    let code = duckling_cli::run_cli();
    std::process::exit(if code == std::process::ExitCode::SUCCESS {
      0
    } else {
      1
    });
  }

  std::thread::Builder::new()
    .name("duckling-gpui".into())
    .stack_size(16 * 1024 * 1024)
    .spawn(run_app)
    .expect("spawn ui thread")
    .join()
    .expect("ui thread");
}

fn run_app() {
  identity::init();
  let engine = duckling_core::Engine::new(identity::data_dir());
  let settings = load_settings(&engine.data_dir);
  let runtime = Runtime::new(engine);
  let args: Vec<String> = std::env::args().skip(1).collect();

  application()
    .with_assets(gpui_kit::assets::Assets)
    .run(move |cx| {
      use gpui_kit::component as gpui_component;
      rust_i18n::extend!(gpui_component);
      gpui_kit::init(cx);
      if settings.dark {
        Theme::change(ThemeMode::Dark, None, cx);
      }
      crate::settings::apply_fonts(&settings, cx);
      gpui_kit::component::set_locale(&settings.locale);
      workspace::bind_keys(cx, &settings.hotkey_overrides);
      workspace::install_menus(cx);

      let runtime = runtime.clone();
      let args = args.clone();
      open_workspace_window(cx, runtime, args);
    });
}
