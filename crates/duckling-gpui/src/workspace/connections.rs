
use duckling_core::connection_registry::RegisterConnectionRequest;
use duckling_core::payload::DialectPayload;
use duckling_core::secret_store::ConnectionSecrets;
use serde_json::json;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::form::{field, Form};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{
  h_flex, Placement, WindowExt as _,
};
use gpui_kit::*;

use crate::persist::{
  connection_config_value, import_tauri_connections, new_id, overlay_connection_form,
  ssh_profile_secret_id, SavedConnection, SshProfile,
};
use super::helpers::*;
use super::{current_workspace, Workspace};

pub(in crate::workspace) fn open_connection_dialog(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
  open_connection_form(ws, None, window, cx);
}

pub(in crate::workspace) fn edit_selected_connection(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
  let Some(id) = ws.selected_connection_id(cx) else {
    return;
  };
  let Some(conn) = ws.connections.iter().find(|c| c.id == id).cloned() else {
    return;
  };
  open_connection_form(ws, Some(conn), window, cx);
}

fn open_connection_form(
  ws: &mut Workspace,
  existing: Option<SavedConnection>,
  window: &mut Window,
  cx: &mut Context<Workspace>,
) {
    let ssh_profiles = ws.ssh_profiles().to_vec();
    let ssh_config_hosts = connector::ssh_config::list_ssh_config_hosts();
    let data_dir = ws.data_dir();
    let editing = existing.is_some();
    let existing_id = existing.as_ref().map(|c| c.id.clone());
    let existing_payload = existing.as_ref().map(|c| c.payload());
    let existing_visible = existing.as_ref().and_then(|c| c.visible_databases());
    let refresh_minutes = filled_input(
      window,
      cx,
      existing
        .as_ref()
        .map(|c| c.schema_refresh_minutes().to_string())
        .unwrap_or_else(|| "0".into()),
    );
    let available_dbs = cx.new(|_| Vec::<String>::new());
    let selected_dbs = cx.new(|_| existing_visible.clone().unwrap_or_default());
    let dbs_loaded = cx.new(|_| false);
    if let Some(payload) = existing_payload.clone() {
      let runtime = ws.runtime.clone();
      let available_dbs = available_dbs.clone();
      let selected_dbs = selected_dbs.clone();
      let dbs_loaded = dbs_loaded.clone();
      let had_visible = existing_visible.is_some();
      cx.spawn(async move |_, cx| {
        let dbs = cx
          .background_spawn(async move { runtime.block_on(runtime.engine.list_databases(payload)) })
          .await
          .unwrap_or_default();
        let _ = cx.update(|cx| {
          available_dbs.update(cx, |list, _| *list = dbs.clone());
          if !had_visible {
            selected_dbs.update(cx, |list, _| *list = dbs);
          }
          dbs_loaded.update(cx, |loaded, _| *loaded = true);
        });
      })
      .detach();
    }
    let name = filled_input(
      window,
      cx,
      existing.as_ref().map(|c| c.display_name.clone()).unwrap_or_default(),
    );
    let dialect = dialect_select_for(
      window,
      cx,
      existing.as_ref().map(|c| c.dialect.as_str()).unwrap_or("duckdb"),
    );
    let path = filled_input(
      window,
      cx,
      existing_payload
        .as_ref()
        .and_then(|p| p.path.clone().or_else(|| p.uri.clone()))
        .unwrap_or_default(),
    );
    let host = filled_input(
      window,
      cx,
      existing_payload.as_ref().and_then(|p| p.host.clone()).unwrap_or_default(),
    );
    let port = filled_input(
      window,
      cx,
      existing_payload.as_ref().and_then(|p| p.port.clone()).unwrap_or_default(),
    );
    port.update(cx, |state, cx| {
      let dialect = existing.as_ref().map(|c| c.dialect.as_str()).unwrap_or("duckdb");
      state.set_placeholder(default_port(dialect), window, cx);
    });
    let cwd = filled_input(
      window,
      cx,
      existing_payload.as_ref().and_then(|p| p.cwd.clone()).unwrap_or_default(),
    );
    let glob = filled_input(
      window,
      cx,
      existing_payload
        .as_ref()
        .and_then(|p| p.glob.clone())
        .unwrap_or_else(|| "['**/*.parquet', '**/*.csv', '**/*.json']".into()),
    );
    let disable_ssl = cx.new(|_| {
      existing_payload
        .as_ref()
        .and_then(|p| p.disable_ssl)
        .unwrap_or(true)
    });
    let ssl_mode = ssl_mode_select(
      window,
      cx,
      existing_payload
        .as_ref()
        .and_then(|p| p.ssl_mode.as_deref())
        .unwrap_or("disable"),
    );
    let database = filled_input(
      window,
      cx,
      existing_payload.as_ref().and_then(|p| p.database.clone()).unwrap_or_default(),
    );
    let username = filled_input(
      window,
      cx,
      existing_payload.as_ref().and_then(|p| p.username.clone()).unwrap_or_default(),
    );
    let password = masked_input(
      window,
      cx,
      if editing {
        rust_i18n::t!("app.keep_password").to_string()
      } else {
        rust_i18n::t!("app.password").to_string()
      },
    );
    let token = masked_input(
      window,
      cx,
      if editing {
        rust_i18n::t!("app.keep_password").to_string()
      } else {
        rust_i18n::t!("app.token").to_string()
      },
    );
    let ssh_enabled = cx.new(|_| {
      existing_payload.as_ref().map(|p| {
        p.ssh_enabled.unwrap_or_else(|| {
          p.ssh_host.as_ref().map(|s| !s.is_empty()).unwrap_or(false)
        })
      }).unwrap_or(false)
    });
    let ssh_host = filled_input(
      window,
      cx,
      existing_payload.as_ref().and_then(|p| p.ssh_host.clone()).unwrap_or_default(),
    );
    ssh_host.update(cx, |state, cx| {
      state.set_placeholder(rust_i18n::t!("app.ssh_hint").to_string(), window, cx);
    });
    let ssh_port = filled_input(
      window,
      cx,
      existing_payload
        .as_ref()
        .and_then(|p| p.ssh_port.clone())
        .unwrap_or_default(),
    );
    ssh_port.update(cx, |state, cx| {
      state.set_placeholder("22", window, cx);
    });
    let ssh_username = filled_input(
      window,
      cx,
      existing_payload
        .as_ref()
        .and_then(|p| p.ssh_username.clone())
        .unwrap_or_default(),
    );
    let ssh_password = masked_input(
      window,
      cx,
      if editing {
        rust_i18n::t!("app.keep_password").to_string()
      } else {
        rust_i18n::t!("app.ssh_password").to_string()
      },
    );
    let ssh_key = filled_input(
      window,
      cx,
      existing_payload
        .as_ref()
        .and_then(|p| p.ssh_private_key_path.clone())
        .unwrap_or_default(),
    );
    let ssh_passphrase = masked_input(
      window,
      cx,
      if editing {
        rust_i18n::t!("app.keep_password").to_string()
      } else {
        rust_i18n::t!("app.ssh_passphrase").to_string()
      },
    );
    let ssh_policy = host_key_select(
      window,
      cx,
      existing_payload
        .as_ref()
        .and_then(|p| p.ssh_host_key_policy.as_deref())
        .unwrap_or("accept_new"),
    );
    let mut profile_labels = vec![rust_i18n::t!("app.ssh_manual").to_string()];
    profile_labels.extend(ssh_profiles.iter().map(|profile| {
      if profile.name.is_empty() {
        profile.host.clone()
      } else {
        profile.name.clone()
      }
    }));
    let ssh_profile_select = cx.new(|cx| {
      SelectState::new(
        SearchableVec::new(profile_labels),
        Some(gpui_kit::component::IndexPath::new(0)),
        window,
        cx,
      )
    });
    let mut config_labels = vec![rust_i18n::t!("app.ssh_config_custom").to_string()];
    config_labels.extend(ssh_config_hosts.iter().map(|host| host.label.clone()));
    let ssh_config_select = cx.new(|cx| {
      SelectState::new(
        SearchableVec::new(config_labels),
        Some(gpui_kit::component::IndexPath::new(0)),
        window,
        cx,
      )
    });
    let selected_profile_id = cx.new(|_| None::<String>);
    ws.keep_subscription(cx.subscribe_in(&ssh_profile_select, window, {
      let ssh_profiles = ssh_profiles.clone();
      let ssh_host = ssh_host.clone();
      let ssh_port = ssh_port.clone();
      let ssh_username = ssh_username.clone();
      let ssh_key = ssh_key.clone();
      let ssh_policy = ssh_policy.clone();
      let selected_profile_id = selected_profile_id.clone();
      move |_, _, event, window, cx| {
        if let SelectEvent::Confirm(Some(label)) = event {
          if label == &rust_i18n::t!("app.ssh_manual").to_string() {
            selected_profile_id.update(cx, |id, _| *id = None);
            return;
          }
          if let Some(profile) = ssh_profiles.iter().find(|profile| {
            profile.name == *label || (profile.name.is_empty() && profile.host == *label)
          }) {
            apply_profile_fields(profile, &ssh_host, &ssh_port, &ssh_username, &ssh_key, &ssh_policy, window, cx);
            selected_profile_id.update(cx, |id, _| *id = Some(profile.id.clone()));
          }
        }
      }
    }));
    ws.keep_subscription(cx.subscribe_in(&ssh_config_select, window, {
      let ssh_config_hosts = ssh_config_hosts.clone();
      let ssh_host = ssh_host.clone();
      let ssh_port = ssh_port.clone();
      let ssh_username = ssh_username.clone();
      let ssh_key = ssh_key.clone();
      move |_, _, event, window, cx| {
        if let SelectEvent::Confirm(Some(label)) = event {
          if let Some(host) = ssh_config_hosts.iter().find(|host| host.label == *label) {
            ssh_host.update(cx, |state, cx| state.set_value(host.host.clone(), window, cx));
            ssh_port.update(cx, |state, cx| state.set_value(host.port.to_string(), window, cx));
            if let Some(username) = &host.username {
              ssh_username.update(cx, |state, cx| state.set_value(username.clone(), window, cx));
            }
            if let Some(path) = &host.identity_file {
              ssh_key.update(cx, |state, cx| state.set_value(path.clone(), window, cx));
            }
          }
        }
      }
    }));
    let view = cx.entity().downgrade();
    window.open_sheet_at(Placement::Right, cx, move |sheet, window, cx| {
      let name = name.clone();
      let dialect = dialect.clone();
      let path = path.clone();
      let host = host.clone();
      let port = port.clone();
      let database = database.clone();
      let username = username.clone();
      let password = password.clone();
      let token = token.clone();
      let ssh_enabled = ssh_enabled.clone();
      let ssh_host = ssh_host.clone();
      let ssh_port = ssh_port.clone();
      let ssh_username = ssh_username.clone();
      let ssh_password = ssh_password.clone();
      let ssh_key = ssh_key.clone();
      let ssh_passphrase = ssh_passphrase.clone();
      let ssh_policy = ssh_policy.clone();
      let ssh_profile_select = ssh_profile_select.clone();
      let ssh_config_select = ssh_config_select.clone();
      let cwd = cwd.clone();
      let glob = glob.clone();
      let disable_ssl = disable_ssl.clone();
      let ssl_mode = ssl_mode.clone();
      let refresh_minutes = refresh_minutes.clone();
      let available_dbs = available_dbs.clone();
      let selected_dbs = selected_dbs.clone();
      let dbs_loaded = dbs_loaded.clone();
      let port = port.clone();
      let view = view.clone();
      let existing_id = existing_id.clone();
      let existing_payload = existing_payload.clone();
      let dialect_s = selected_dialect(&dialect, cx);
      port.update(cx, |state, cx| {
        state.set_placeholder(default_port(&dialect_s), window, cx);
      });
      let mut form = Form::vertical()
        .child(
          field()
            .label(rust_i18n::t!("app.display_name").to_string())
            .description(rust_i18n::t!("app.display_name_hint").to_string())
            .child(Input::new(&name)),
        )
        .child(
          field()
            .label(rust_i18n::t!("app.dialect").to_string())
            .required(true)
            .child(
              h_flex()
                .gap_2()
                .items_center()
                .child(crate::dialect_icons::connection_icon(&dialect_s))
                .child(div().flex_1().child(Select::new(&dialect))),
            ),
        );
      if file_dialect(&dialect_s) {
        form = form.child(
          field()
            .label(rust_i18n::t!("app.path").to_string())
            .required(true)
            .description(rust_i18n::t!("app.path_hint").to_string())
            .child(
              h_flex()
                .gap_2()
                .child(div().flex_1().child(Input::new(&path)))
                .child(
                  Button::new("browse-path")
                    .outline()
                    .label(rust_i18n::t!("app.browse").to_string())
                    .on_click({
                      let path = path.clone();
                      let dialect_s = dialect_s.clone();
                      move |_, window, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                          files: dialect_s != "folder",
                          directories: dialect_s == "folder",
                          multiple: false,
                          prompt: Some(rust_i18n::t!("app.browse").to_string().into()),
                        });
                        let path = path.clone();
                        window
                          .spawn(cx, async move |cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                              if let Some(selected) = paths.into_iter().next() {
                                let _ = cx.update(|window, cx| {
                                  path.update(cx, |state, cx| {
                                    state.set_value(selected.to_string_lossy().to_string(), window, cx);
                                  });
                                });
                              }
                            }
                          })
                          .detach();
                      }
                    }),
                ),
            ),
        );
        if dialect_s == "duckdb" {
          form = form.child(
            field()
              .label(rust_i18n::t!("app.work_path").to_string())
              .child(Input::new(&cwd)),
          );
        }
      } else if dialect_s == "quack" {
        form = form
          .child(
            field()
              .label(rust_i18n::t!("app.path").to_string())
              .required(true)
              .description(rust_i18n::t!("app.path_hint").to_string())
              .child(Input::new(&path)),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.token").to_string())
              .child(Input::new(&token).mask_toggle()),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.disable_ssl").to_string())
              .child(
                Checkbox::new("disable-ssl")
                  .checked(*disable_ssl.read(cx))
                  .on_change({
                    let disable_ssl = disable_ssl.clone();
                    move |checked, _, cx| {
                      disable_ssl.update(cx, |value, _| *value = *checked);
                    }
                  }),
              ),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.glob").to_string())
              .child(Input::new(&glob)),
          );
      } else {
        form = form
          .child(
            field()
              .label(rust_i18n::t!("app.host").to_string())
              .required(true)
              .description(rust_i18n::t!("app.host_hint").to_string())
              .child(Input::new(&host)),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.port").to_string())
              .child(Input::new(&port)),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.database").to_string())
              .child(Input::new(&database)),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.username").to_string())
              .child(Input::new(&username)),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.password").to_string())
              .child(Input::new(&password).mask_toggle()),
          )
          .child(
            field()
              .label(rust_i18n::t!("app.ssh").to_string())
              .child(
                Checkbox::new("ssh-enabled")
                  .checked(*ssh_enabled.read(cx))
                  .on_change({
                    let ssh_enabled = ssh_enabled.clone();
                    move |checked, _, cx| {
                      ssh_enabled.update(cx, |value, _| *value = *checked);
                    }
                  }),
              ),
          );
        if *ssh_enabled.read(cx) {
          form = form
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_profile").to_string())
                .child(Select::new(&ssh_profile_select)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_config_host").to_string())
                .child(Select::new(&ssh_config_select)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_host").to_string())
                .child(Input::new(&ssh_host)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_port").to_string())
                .child(Input::new(&ssh_port)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_username").to_string())
                .child(Input::new(&ssh_username)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_password").to_string())
                .child(Input::new(&ssh_password).mask_toggle()),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.private_key").to_string())
                .child(Input::new(&ssh_key)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_passphrase").to_string())
                .child(Input::new(&ssh_passphrase).mask_toggle()),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.host_key_policy").to_string())
                .child(Select::new(&ssh_policy)),
            );
        }
        if ssl_mode_dialect(&dialect_s) {
          form = form.child(
            field()
              .label(rust_i18n::t!("app.ssl").to_string())
              .child(Select::new(&ssl_mode)),
          );
        }
      }
      form = form.child(
        field()
          .label(rust_i18n::t!("app.schema_refresh").to_string())
          .description(rust_i18n::t!("app.schema_refresh_hint").to_string())
          .child(Input::new(&refresh_minutes)),
      );
      if *dbs_loaded.read(cx) {
        for db in available_dbs.read(cx).clone() {
          let checked = selected_dbs.read(cx).iter().any(|name| name == &db);
          let selected_dbs = selected_dbs.clone();
          let db_name = db.clone();
          form = form.child(
            field()
              .label(rust_i18n::t!("app.visible_databases").to_string())
              .child(
                Checkbox::new(format!("visible-db-{db}"))
                  .label(db.clone())
                  .checked(checked)
                  .on_change(move |is_checked, _, cx| {
                    selected_dbs.update(cx, |list, _| {
                      if *is_checked {
                        if !list.iter().any(|name| name == &db_name) {
                          list.push(db_name.clone());
                        }
                      } else {
                        list.retain(|name| name != &db_name);
                      }
                    });
                  }),
              ),
          );
        }
      }
      sheet
        .title(if existing_id.is_some() {
          rust_i18n::t!("app.connection_properties").to_string()
        } else {
          rust_i18n::t!("app.add_connection").to_string()
        })
        .size(px(440.))
        .child(form)
        .footer(
          DialogFooter::new()
            .child(
              Button::new("test-conn")
                .outline()
                .label(rust_i18n::t!("app.test_connection").to_string())
                .on_click({
                  let dialect = dialect.clone();
                  let path = path.clone();
                  let host = host.clone();
                  let port = port.clone();
                  let database = database.clone();
                  let username = username.clone();
                  let password = password.clone();
                  let token = token.clone();
                  let ssh_enabled = ssh_enabled.clone();
                  let ssh_host = ssh_host.clone();
                  let ssh_port = ssh_port.clone();
                  let ssh_username = ssh_username.clone();
                  let ssh_password = ssh_password.clone();
                  let ssh_key = ssh_key.clone();
                  let ssh_passphrase = ssh_passphrase.clone();
                  let ssh_policy = ssh_policy.clone();
                  let selected_profile_id = selected_profile_id.clone();
                  let data_dir = data_dir.clone();
                  let cwd = cwd.clone();
                  let glob = glob.clone();
                  let disable_ssl = disable_ssl.clone();
                  let ssl_mode = ssl_mode.clone();
                  let view = view.clone();
                  let existing_id = existing_id.clone();
                  let existing_payload = existing_payload.clone();
                  move |_, window, cx| {
                    let dialect_s = selected_dialect(&dialect, cx);
                    let mut payload = form_payload(
                      existing_id.as_deref().unwrap_or(""),
                      &dialect_s,
                      path.read(cx).value().as_ref(),
                      host.read(cx).value().as_ref(),
                      port.read(cx).value().as_ref(),
                      database.read(cx).value().as_ref(),
                      username.read(cx).value().as_ref(),
                      password.read(cx).value().as_ref(),
                      token.read(cx).value().as_ref(),
                    );
                    apply_form_extras(
                      &mut payload,
                      &dialect_s,
                      cwd.read(cx).value().as_ref(),
                      glob.read(cx).value().as_ref(),
                      *disable_ssl.read(cx),
                      selected_ssl_mode(&ssl_mode, cx),
                    );
                    apply_ssh_form(
                      &mut payload,
                      *ssh_enabled.read(cx),
                      ssh_host.read(cx).value().as_ref(),
                      ssh_port.read(cx).value().as_ref(),
                      ssh_username.read(cx).value().as_ref(),
                      ssh_password.read(cx).value().as_ref(),
                      ssh_key.read(cx).value().as_ref(),
                      ssh_passphrase.read(cx).value().as_ref(),
                      selected_host_key_policy(&ssh_policy, cx),
                    );
                    apply_profile_secrets(&mut payload, selected_profile_id.read(cx).as_deref(), &data_dir);
                    if let Some(base) = existing_payload.clone() {
                      payload = overlay_connection_form(base, payload);
                    }
                    if let Some(ws) = view.upgrade() {
                      ws.update(cx, |this, cx| this.test_payload(payload, window, cx));
                    }
                  }
                }),
            )
            .child(
              Button::new("cancel-conn")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_sheet(cx)),
            )
            .child(
              Button::new("save-conn")
                .primary()
                .label(rust_i18n::t!("app.save").to_string())
                .on_click({
                  let name = name.clone();
                  let dialect = dialect.clone();
                  let path = path.clone();
                  let host = host.clone();
                  let port = port.clone();
                  let database = database.clone();
                  let username = username.clone();
                  let password = password.clone();
                  let token = token.clone();
                  let ssh_enabled = ssh_enabled.clone();
                  let ssh_host = ssh_host.clone();
                  let ssh_port = ssh_port.clone();
                  let ssh_username = ssh_username.clone();
                  let ssh_password = ssh_password.clone();
                  let ssh_key = ssh_key.clone();
                  let ssh_passphrase = ssh_passphrase.clone();
                  let ssh_policy = ssh_policy.clone();
                  let selected_profile_id = selected_profile_id.clone();
                  let data_dir = data_dir.clone();
                  let cwd = cwd.clone();
                  let glob = glob.clone();
                  let disable_ssl = disable_ssl.clone();
                  let ssl_mode = ssl_mode.clone();
                  let view = view.clone();
                  let existing_id = existing_id.clone();
                  let existing_payload = existing_payload.clone();
                  let refresh_minutes = refresh_minutes.clone();
                  let selected_dbs = selected_dbs.clone();
                  let dbs_loaded = dbs_loaded.clone();
                  move |_, window, cx| {
                    let id = existing_id.clone().unwrap_or_else(new_id);
                    let dialect_s = selected_dialect(&dialect, cx);
                    let mut payload = form_payload(
                      &id,
                      &dialect_s,
                      path.read(cx).value().as_ref(),
                      host.read(cx).value().as_ref(),
                      port.read(cx).value().as_ref(),
                      database.read(cx).value().as_ref(),
                      username.read(cx).value().as_ref(),
                      password.read(cx).value().as_ref(),
                      token.read(cx).value().as_ref(),
                    );
                    apply_form_extras(
                      &mut payload,
                      &dialect_s,
                      cwd.read(cx).value().as_ref(),
                      glob.read(cx).value().as_ref(),
                      *disable_ssl.read(cx),
                      selected_ssl_mode(&ssl_mode, cx),
                    );
                    apply_ssh_form(
                      &mut payload,
                      *ssh_enabled.read(cx),
                      ssh_host.read(cx).value().as_ref(),
                      ssh_port.read(cx).value().as_ref(),
                      ssh_username.read(cx).value().as_ref(),
                      ssh_password.read(cx).value().as_ref(),
                      ssh_key.read(cx).value().as_ref(),
                      ssh_passphrase.read(cx).value().as_ref(),
                      selected_host_key_policy(&ssh_policy, cx),
                    );
                    apply_profile_secrets(&mut payload, selected_profile_id.read(cx).as_deref(), &data_dir);
                    if let Some(base) = existing_payload.clone() {
                      payload = overlay_connection_form(base, payload);
                    }
                    let display = {
                      let n = name.read(cx).value().to_string();
                      if !n.is_empty() {
                        n
                      } else if let Some(path) = nonempty(path.read(cx).value().as_ref()) {
                        short_label(&path)
                      } else if let Some(host) = nonempty(host.read(cx).value().as_ref()) {
                        host
                      } else {
                        dialect_s.clone()
                      }
                    };
                    let secrets = ConnectionSecrets {
                      password: Some(password.read(cx).value().to_string()).filter(|s| !s.is_empty()),
                      token: Some(token.read(cx).value().to_string()).filter(|s| !s.is_empty()),
                      ssh_password: payload.ssh_password.clone().filter(|s| !s.is_empty()),
                      ssh_passphrase: payload.ssh_passphrase.clone().filter(|s| !s.is_empty()),
                    };
                    let minutes = refresh_minutes
                      .read(cx)
                      .value()
                      .trim()
                      .parse::<u64>()
                      .unwrap_or(0)
                      .min(24 * 60);
                    let visible = if *dbs_loaded.read(cx) {
                      Some(selected_dbs.read(cx).clone())
                    } else {
                      None
                    };
                    if let Some(ws) = view.upgrade() {
                      ws.update(cx, |this, cx| {
                        this.save_connection(
                          id,
                          display,
                          dialect_s,
                          payload,
                          secrets,
                          visible,
                          minutes,
                          window,
                          cx,
                        );
                      });
                    }
                    window.close_sheet(cx);
                  }
                }),
            ),
        )
    });
  }

fn host_key_select(
  window: &mut Window,
  cx: &mut App,
  policy: &str,
) -> Entity<SelectState<SearchableVec<&'static str>>> {
  let ix = match policy {
    "insecure" => 0,
    "strict" => 2,
    _ => 1,
  };
  cx.new(|cx| {
    SelectState::new(
      SearchableVec::new(vec!["insecure", "accept_new", "strict"]),
      Some(gpui_kit::component::IndexPath::new(ix)),
      window,
      cx,
    )
  })
}

fn selected_host_key_policy(state: &Entity<SelectState<SearchableVec<&'static str>>>, cx: &App) -> String {
  state
    .read(cx)
    .selected_value()
    .copied()
    .unwrap_or("accept_new")
    .to_string()
}

fn apply_profile_fields(
  profile: &SshProfile,
  ssh_host: &Entity<InputState>,
  ssh_port: &Entity<InputState>,
  ssh_username: &Entity<InputState>,
  ssh_key: &Entity<InputState>,
  ssh_policy: &Entity<SelectState<SearchableVec<&'static str>>>,
  window: &mut Window,
  cx: &mut App,
) {
  ssh_host.update(cx, |state, cx| state.set_value(profile.host.clone(), window, cx));
  ssh_port.update(cx, |state, cx| {
    state.set_value(
      if profile.port.is_empty() {
        "22".into()
      } else {
        profile.port.clone()
      },
      window,
      cx,
    )
  });
  ssh_username.update(cx, |state, cx| state.set_value(profile.username.clone(), window, cx));
  ssh_key.update(cx, |state, cx| state.set_value(profile.private_key_path.clone(), window, cx));
  let policy = match profile.host_key_policy.as_str() {
    "insecure" => "insecure",
    "strict" => "strict",
    _ => "accept_new",
  };
  ssh_policy.update(cx, |state, cx| {
    state.set_selected_value(&policy, window, cx);
  });
}

fn apply_profile_secrets(payload: &mut DialectPayload, profile_id: Option<&str>, data_dir: &std::path::Path) {
  let Some(profile_id) = profile_id else {
    return;
  };
  if payload.ssh_enabled != Some(true) {
    return;
  }
  if let Ok(Some(secrets)) =
    duckling_core::secret_store::secret_get(data_dir, &ssh_profile_secret_id(profile_id))
  {
    if payload.ssh_password.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
      payload.ssh_password = secrets.ssh_password.or(secrets.password);
    }
    if payload.ssh_passphrase.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
      payload.ssh_passphrase = secrets.ssh_passphrase;
    }
  }
}

fn save_ssh_profile_secrets(data_dir: &std::path::Path, profile_id: &str, password: &str, passphrase: &str) {
  let id = ssh_profile_secret_id(profile_id);
  let mut secrets = duckling_core::secret_store::secret_get(data_dir, &id)
    .ok()
    .flatten()
    .unwrap_or_default();
  if !password.is_empty() {
    secrets.ssh_password = Some(password.to_string());
  }
  if !passphrase.is_empty() {
    secrets.ssh_passphrase = Some(passphrase.to_string());
  }
  if !secrets.is_empty() {
    let _ = duckling_core::secret_store::secret_set(data_dir, &id, secrets);
  }
}

fn apply_ssh_form(
  payload: &mut DialectPayload,
  enabled: bool,
  host: &str,
  port: &str,
  username: &str,
  password: &str,
  key: &str,
  passphrase: &str,
  policy: String,
) {
  payload.ssh_enabled = Some(enabled);
  if !enabled {
    return;
  }
  payload.ssh_host = nonempty(host);
  payload.ssh_port = nonempty(port).or_else(|| Some("22".into()));
  payload.ssh_username = nonempty(username);
  payload.ssh_password = nonempty(password);
  payload.ssh_private_key_path = nonempty(key);
  payload.ssh_passphrase = nonempty(passphrase);
  payload.ssh_host_key_policy = Some(policy);
}

fn ssl_mode_select(
  window: &mut Window,
  cx: &mut App,
  mode: &str,
) -> Entity<SelectState<SearchableVec<&'static str>>> {
  let ix = if mode == "require" { 1 } else { 0 };
  cx.new(|cx| {
    SelectState::new(
      SearchableVec::new(vec!["disable", "require"]),
      Some(gpui_kit::component::IndexPath::new(ix)),
      window,
      cx,
    )
  })
}

fn selected_ssl_mode(state: &Entity<SelectState<SearchableVec<&'static str>>>, cx: &App) -> String {
  state
    .read(cx)
    .selected_value()
    .copied()
    .unwrap_or("disable")
    .to_string()
}

fn apply_form_extras(
  payload: &mut DialectPayload,
  dialect: &str,
  cwd: &str,
  glob: &str,
  disable_ssl: bool,
  ssl_mode: String,
) {
  match dialect {
    "duckdb" => payload.cwd = nonempty(cwd),
    "quack" => {
      payload.glob = nonempty(glob);
      payload.disable_ssl = Some(disable_ssl);
    }
    "postgres" | "cockroachdb" => payload.ssl_mode = Some(ssl_mode),
    _ => {}
  }
}

pub(in crate::workspace) fn test_payload(ws: &mut Workspace, mut payload: DialectPayload, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(id) = payload.connection_id.clone() {
      if let Ok(Some(secrets)) = ws.runtime.engine.load_secrets(&id) {
        if payload.password.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
          payload.password = secrets.password;
        }
        if payload.token.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
          payload.token = secrets.token;
        }
        if payload.ssh_password.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
          payload.ssh_password = secrets.ssh_password;
        }
        if payload.ssh_passphrase.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
          payload.ssh_passphrase = secrets.ssh_passphrase;
        }
      }
    }
    let runtime = ws.runtime.clone();
    cx.spawn_in(window, async move |this, cx| {
      let result = cx
        .background_spawn(async move { runtime.block_on(runtime.engine.test_connection(payload)) })
        .await;
      _ = this.update_in(cx, |this, window, cx| match result {
        Ok(()) => window.push_notification(
          (
            NotificationType::Success,
            rust_i18n::t!("app.connection_ok").to_string(),
          ),
          cx,
        ),
        Err(err) => this.notify_err(window, cx, err),
      });
    })
    .detach();
  }

pub(in crate::workspace) fn save_connection(
  ws: &mut Workspace,
  id: String,
  display_name: String,
  dialect: String,
  payload: DialectPayload,
  secrets: ConnectionSecrets,
  visible_databases: Option<Vec<String>>,
  schema_refresh_minutes: u64,
  window: &mut Window,
  cx: &mut Context<Workspace>,
) {
    let previous = ws
      .connections
      .iter()
      .find(|c| c.id == id)
      .cloned();
    let mut config = connection_config_value(&payload);
    if let Some(obj) = config.as_object_mut() {
      let visible = visible_databases.or_else(|| previous.as_ref().and_then(|c| c.visible_databases()));
      if let Some(visible) = visible {
        obj.insert("visibleDatabases".into(), json!(visible));
      }
      obj.insert("schemaRefreshMinutes".into(), json!(schema_refresh_minutes));
    }
    let saved = SavedConnection {
      id: id.clone(),
      display_name,
      dialect,
      config: Some(config),
    };
    if let Some(existing) = ws.connections.iter_mut().find(|c| c.id == id) {
      *existing = saved;
    } else {
      ws.connections.push(saved);
    }
    ws.active_id = Some(id.clone());
    crate::schema_cache::invalidate_connection(&mut ws.schema_cache, &id);
    ws.schema_trees.remove(&id);
    let _ = crate::schema_cache::save_schema_cache(&ws.data_dir(), &ws.schema_cache);
    let mut secrets = secrets;
    if let Ok(Some(stored)) = ws.runtime.engine.load_secrets(&id) {
      if secrets.password.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
        secrets.password = stored.password;
      }
      if secrets.token.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
        secrets.token = stored.token;
      }
      if secrets.ssh_password.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
        secrets.ssh_password = stored.ssh_password;
      }
      if secrets.ssh_passphrase.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
        secrets.ssh_passphrase = stored.ssh_passphrase;
      }
    }
    if !secrets.is_empty() {
      let _ = duckling_core::secret_store::secret_set(&ws.data_dir(), &id, secrets.clone());
    }
    ws.persist_all_and_sync(cx);
    let runtime = ws.runtime.clone();
    let req = RegisterConnectionRequest {
      id,
      payload,
      secrets: Some(secrets),
    };
    cx.spawn_in(window, async move |this, cx| {
      let result = cx
        .background_spawn(async move { runtime.block_on(runtime.engine.register(req)) })
        .await;
      _ = this.update_in(cx, |this, window, cx| {
        if let Err(err) = result {
          this.notify_err(window, cx, err);
        }
        this.refresh_schema(cx);
        this.rebuild_explorer(cx);
        this.schedule_schema_refresh(cx);
        cx.notify();
      });
    })
    .detach();
  }

pub(in crate::workspace) fn selected_connection_id(ws: &Workspace, cx: &App) -> Option<String> {
    if let Some(entry) = ws.explorer_tree.read(cx).selected_entry() {
      let id = entry.item().id.to_string();
      if let Some(conn_id) = id.strip_prefix("conn:") {
        return Some(conn_id.to_string());
      }
    }
    ws.active_id.clone()
  }

pub(in crate::workspace) fn rename_selected_connection(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(id) = ws.selected_connection_id(cx) else {
      return;
    };
    let current = ws
      .connections
      .iter()
      .find(|c| c.id == id)
      .map(|c| c.display_name.clone())
      .unwrap_or_default();
    let name = cx.new(|cx| InputState::new(window, cx).default_value(current));
    let view = cx.entity().downgrade();
    window.open_dialog(cx, move |dialog, _, _| {
      let name = name.clone();
      let view = view.clone();
      let id = id.clone();
      dialog
        .title(rust_i18n::t!("app.rename").to_string())
        .w(px(400.))
        .child(
          Form::vertical().child(
            field()
              .label(rust_i18n::t!("app.display_name").to_string())
              .child(Input::new(&name)),
          ),
        )
        .footer(
          DialogFooter::new()
            .child(
              Button::new("rename-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("rename-save")
                .primary()
                .label(rust_i18n::t!("app.save").to_string())
                .on_click({
                  let name = name.clone();
                  let view = view.clone();
                  let id = id.clone();
                  move |_, window, cx| {
                    let next = name.read(cx).value().to_string();
                    if let Some(ws) = view.upgrade() {
                      ws.update(cx, |this, cx| {
                        if let Some(conn) = this.connections.iter_mut().find(|c| c.id == id) {
                          conn.display_name = next;
                          this.persist_all_and_sync(cx);
                          this.rebuild_explorer(cx);
                          cx.notify();
                        }
                      });
                    }
                    window.close_dialog(cx);
                  }
                }),
            ),
        )
    });
  }

pub(in crate::workspace) fn confirm_delete_connection(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(id) = ws.selected_connection_id(cx) else {
      return;
    };
    let view = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
      let view = view.clone();
      let id = id.clone();
      alert
        .title(rust_i18n::t!("app.delete_connection").to_string())
        .description(rust_i18n::t!("app.delete_connection_hint").to_string())
        .confirm()
        .ok_variant(ButtonVariant::Danger)
        .on_ok(move |_, _, cx| {
          if let Some(ws) = view.upgrade() {
            ws.update(cx, |this, cx| this.delete_connection(id.clone(), cx));
          }
          true
        })
    });
  }

pub(in crate::workspace) fn delete_connection(ws: &mut Workspace, id: String, cx: &mut Context<Workspace>) {
    ws.connections.retain(|c| c.id != id);
    if ws.active_id.as_deref() == Some(id.as_str()) {
      ws.active_id = ws.connections.first().map(|c| c.id.clone());
      ws.schema_tree = None;
      ws.schema_trees.remove(&id);
    } else {
      ws.schema_trees.remove(&id);
    }
    crate::schema_cache::invalidate_connection(&mut ws.schema_cache, &id);
    let _ = crate::schema_cache::save_schema_cache(&ws.data_dir(), &ws.schema_cache);
    let runtime = ws.runtime.clone();
    let data_dir = ws.data_dir();
    let id_clone = id.clone();
    cx.spawn(async move |this, cx| {
      let _ = cx
        .background_spawn({
          let runtime = runtime.clone();
          let id = id_clone.clone();
          async move { runtime.block_on(runtime.engine.unregister(id, true)) }
        })
        .await;
      let _ = duckling_core::secret_store::secret_delete(&data_dir, &id_clone);
      _ = this.update(cx, |this, cx| {
        this.persist_all_and_sync(cx);
        this.rebuild_explorer(cx);
        if this.active_id.is_some() {
          this.refresh_schema(cx);
        }
        cx.notify();
      });
    })
    .detach();
  }

pub(in crate::workspace) fn move_selected_connection(ws: &mut Workspace, delta: isize, cx: &mut Context<Workspace>) {
    let Some(id) = ws.selected_connection_id(cx) else {
      return;
    };
    let Some(ix) = ws.connections.iter().position(|c| c.id == id) else {
      return;
    };
    let next = ix as isize + delta;
    if next < 0 || next >= ws.connections.len() as isize {
      return;
    }
    ws.connections.swap(ix, next as usize);
    ws.persist_all_and_sync(cx);
    ws.rebuild_explorer(cx);
    cx.notify();
  }
pub(in crate::workspace) fn export_connections(_ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let password = masked_input(window, cx, rust_i18n::t!("app.master_password").to_string());
    let view = cx.entity().downgrade();
    window.open_dialog(cx, move |dialog, _, _| {
      let password = password.clone();
      let view = view.clone();
      dialog
        .title(rust_i18n::t!("app.export_connections").to_string())
        .w(px(420.))
        .child(
          Form::vertical().child(
            field()
              .label(rust_i18n::t!("app.master_password").to_string())
              .child(Input::new(&password).mask_toggle()),
          ),
        )
        .footer(
          DialogFooter::new()
            .child(
              Button::new("export-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("export-go")
                .primary()
                .label(rust_i18n::t!("app.export").to_string())
                .on_click({
                  let password = password.clone();
                  let view = view.clone();
                  move |_, window, cx| {
                    let secret = password.read(cx).value().to_string();
                    if let Some(ws) = view.upgrade() {
                      ws.update(cx, |this, cx| this.write_connection_export(secret, window, cx));
                    }
                    window.close_dialog(cx);
                  }
                }),
            ),
        )
    });
  }

pub(in crate::workspace) fn write_connection_export(ws: &mut Workspace, password: String, window: &mut Window, cx: &mut Context<Workspace>) {
    let profiles: Vec<_> = ws.connections.iter().map(|c| c.to_profile_dto()).collect();
    let mut secrets = std::collections::HashMap::new();
    for conn in &ws.connections {
      if let Ok(Some(s)) = ws.runtime.engine.load_secrets(&conn.id) {
        secrets.insert(conn.id.clone(), s);
      }
    }
    match duckling_core::secret_store::connections_export_encrypt(profiles, secrets, password) {
      Ok(file) => {
        let path = ws.data_dir().join("connections-export.json");
        match serde_json::to_string_pretty(&file)
          .map_err(|e| e.to_string())
          .and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string()))
        {
          Ok(()) => window.push_notification(
            (
              NotificationType::Success,
              format!("{} {}", rust_i18n::t!("app.exported"), path.display()),
            ),
            cx,
          ),
          Err(err) => ws.notify_err(window, cx, err),
        }
      }
      Err(err) => ws.notify_err(window, cx, err),
    }
  }

pub(in crate::workspace) fn import_connections(_ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
      files: true,
      directories: false,
      multiple: false,
      prompt: Some(rust_i18n::t!("app.import_connections").to_string().into()),
    });
    let password = masked_input(window, cx, rust_i18n::t!("app.master_password").to_string());
    cx.spawn_in(window, async move |this, cx| {
      if let Ok(Ok(Some(paths))) = rx.await {
        if let Some(path) = paths.into_iter().next() {
          _ = this.update_in(cx, |_, window, cx| {
            let password = password.clone();
            let path = path.clone();
            let view_holder = password.clone();
            window.open_dialog(cx, move |dialog, _, _| {
              let password = view_holder.clone();
              let path = path.clone();
              dialog
                .title(rust_i18n::t!("app.import_connections").to_string())
                .w(px(420.))
                .child(
                  Form::vertical().child(
                    field()
                      .label(rust_i18n::t!("app.master_password").to_string())
                      .child(Input::new(&password).mask_toggle()),
                  ),
                )
                .footer(
                  DialogFooter::new()
                    .child(
                      Button::new("import-cancel")
                        .label(rust_i18n::t!("app.cancel").to_string())
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                      Button::new("import-go")
                        .primary()
                        .label(rust_i18n::t!("app.save").to_string())
                        .on_click({
                          let password = password.clone();
                          let path = path.clone();
                          move |_, window, cx| {
                            let secret = password.read(cx).value().to_string();
                            if let Some(handle) = current_workspace(cx) {
                              handle.update(cx, |this, cx| {
                                this.apply_connection_import(&path, secret, window, cx);
                              });
                            }
                            window.close_dialog(cx);
                          }
                        }),
                    ),
                )
            });
          });
        }
      }
    })
    .detach();
  }

pub(in crate::workspace) fn apply_connection_import(
  ws: &mut Workspace,
  path: &std::path::Path,
  password: String,
  window: &mut Window,
  cx: &mut Context<Workspace>,
) {
    let Ok(text) = std::fs::read_to_string(path) else {
      ws.notify_err(window, cx, "Unable to read export file");
      return;
    };
    let Ok(file) = serde_json::from_str::<duckling_core::secret_store::ConnectionsExportDto>(&text) else {
      ws.notify_err(window, cx, "Invalid connections export");
      return;
    };
    let connections = file.connections.clone();
    match duckling_core::secret_store::connections_import_decrypt(file, password) {
      Ok(secrets) => {
        for dto in connections {
          if ws.connections.iter().any(|c| c.id == dto.id) {
            continue;
          }
          if let Some(secret) = secrets.get(&dto.id) {
            let _ = duckling_core::secret_store::secret_set(&ws.data_dir(), &dto.id, secret.clone());
          }
          ws.connections.push(SavedConnection {
            id: dto.id,
            display_name: dto.display_name,
            dialect: dto.dialect,
            config: dto.config,
          });
        }
        ws.persist_all_and_sync(cx);
        ws.register_saved_connections(cx);
        ws.rebuild_explorer(cx);
        window.push_notification(
          (
            NotificationType::Success,
            rust_i18n::t!("app.imported").to_string(),
          ),
          cx,
        );
        cx.notify();
      }
      Err(err) => ws.notify_err(window, cx, err),
    }
  }

pub(in crate::workspace) fn open_ssh_profile_dialog(
  ws: &mut Workspace,
  existing_id: Option<String>,
  window: &mut Window,
  cx: &mut Context<Workspace>,
) {
    let existing = existing_id
      .as_ref()
      .and_then(|id| ws.ssh_profiles.iter().find(|profile| profile.id == *id).cloned());
    let editing = existing.is_some();
    let name = filled_input(
      window,
      cx,
      existing.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
    );
    let host = filled_input(
      window,
      cx,
      existing.as_ref().map(|p| p.host.clone()).unwrap_or_default(),
    );
    let port = filled_input(
      window,
      cx,
      existing
        .as_ref()
        .map(|p| p.port.clone())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "22".into()),
    );
    let username = filled_input(
      window,
      cx,
      existing.as_ref().map(|p| p.username.clone()).unwrap_or_default(),
    );
    let password = masked_input(
      window,
      cx,
      if editing {
        rust_i18n::t!("app.keep_password").to_string()
      } else {
        rust_i18n::t!("app.ssh_password").to_string()
      },
    );
    let key = filled_input(
      window,
      cx,
      existing
        .as_ref()
        .map(|p| p.private_key_path.clone())
        .unwrap_or_default(),
    );
    let passphrase = masked_input(
      window,
      cx,
      if editing {
        rust_i18n::t!("app.keep_password").to_string()
      } else {
        rust_i18n::t!("app.ssh_passphrase").to_string()
      },
    );
    let policy = host_key_select(
      window,
      cx,
      existing
        .as_ref()
        .map(|p| p.host_key_policy.as_str())
        .filter(|p| !p.is_empty())
        .unwrap_or("accept_new"),
    );
    let ssh_config_hosts = connector::ssh_config::list_ssh_config_hosts();
    let mut config_labels = vec![rust_i18n::t!("app.ssh_config_custom").to_string()];
    config_labels.extend(ssh_config_hosts.iter().map(|item| item.label.clone()));
    let selected_config = existing
      .as_ref()
      .and_then(|profile| {
        ssh_config_hosts
          .iter()
          .position(|item| item.alias == profile.config_host)
          .map(|ix| ix + 1)
      })
      .unwrap_or(0);
    let config_select = cx.new(|cx| {
      SelectState::new(
        SearchableVec::new(config_labels),
        Some(gpui_kit::component::IndexPath::new(selected_config)),
        window,
        cx,
      )
    });
    ws.keep_subscription(cx.subscribe_in(&config_select, window, {
      let ssh_config_hosts = ssh_config_hosts.clone();
      let host = host.clone();
      let port = port.clone();
      let username = username.clone();
      let key = key.clone();
      move |_, _, event, window, cx| {
        if let SelectEvent::Confirm(Some(label)) = event {
          if let Some(item) = ssh_config_hosts.iter().find(|item| item.label == *label) {
            host.update(cx, |state, cx| state.set_value(item.host.clone(), window, cx));
            port.update(cx, |state, cx| state.set_value(item.port.to_string(), window, cx));
            if let Some(user) = &item.username {
              username.update(cx, |state, cx| state.set_value(user.clone(), window, cx));
            }
            if let Some(path) = &item.identity_file {
              key.update(cx, |state, cx| state.set_value(path.clone(), window, cx));
            }
          }
        }
      }
    }));
    let view = cx.entity().downgrade();
    let existing_id_for_dialog = existing.as_ref().map(|p| p.id.clone());
    window.open_dialog(cx, move |dialog, _, _| {
      let name = name.clone();
      let host = host.clone();
      let port = port.clone();
      let username = username.clone();
      let password = password.clone();
      let key = key.clone();
      let passphrase = passphrase.clone();
      let policy = policy.clone();
      let config_select = config_select.clone();
      let ssh_config_hosts = ssh_config_hosts.clone();
      let view = view.clone();
      let existing_id = existing_id_for_dialog.clone();
      dialog
        .title(if existing_id.is_some() {
          rust_i18n::t!("app.edit_ssh_profile").to_string()
        } else {
          rust_i18n::t!("app.add_ssh_profile").to_string()
        })
        .w(px(440.))
        .child(
          Form::vertical()
            .child(
              field()
                .label(rust_i18n::t!("app.display_name").to_string())
                .child(Input::new(&name)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_config_host").to_string())
                .child(Select::new(&config_select)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.host").to_string())
                .child(Input::new(&host)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.port").to_string())
                .child(Input::new(&port)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.username").to_string())
                .child(Input::new(&username)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_password").to_string())
                .child(Input::new(&password).mask_toggle()),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.private_key").to_string())
                .child(Input::new(&key)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.ssh_passphrase").to_string())
                .child(Input::new(&passphrase).mask_toggle()),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.host_key_policy").to_string())
                .child(Select::new(&policy)),
            ),
        )
        .footer(
          DialogFooter::new()
            .child(
              Button::new("ssh-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("save-ssh")
                .primary()
                .label(rust_i18n::t!("app.save").to_string())
                .on_click({
                  let name = name.clone();
                  let host = host.clone();
                  let port = port.clone();
                  let username = username.clone();
                  let password = password.clone();
                  let key = key.clone();
                  let passphrase = passphrase.clone();
                  let policy = policy.clone();
                  let config_select = config_select.clone();
                  let ssh_config_hosts = ssh_config_hosts.clone();
                  let view = view.clone();
                  let existing_id = existing_id.clone();
                  move |_, window, cx| {
                    let config_host = config_select
                      .read(cx)
                      .selected_value()
                      .and_then(|label| {
                        ssh_config_hosts
                          .iter()
                          .find(|item| item.label == *label)
                          .map(|item| item.alias.clone())
                      })
                      .unwrap_or_default();
                    let profile = SshProfile {
                      id: existing_id.clone().unwrap_or_else(new_id),
                      name: name.read(cx).value().to_string(),
                      host: host.read(cx).value().to_string(),
                      port: port.read(cx).value().to_string(),
                      username: username.read(cx).value().to_string(),
                      private_key_path: key.read(cx).value().to_string(),
                      config_host,
                      host_key_policy: selected_host_key_policy(&policy, cx),
                    };
                    let password = password.read(cx).value().to_string();
                    let passphrase = passphrase.read(cx).value().to_string();
                    if let Some(ws) = view.upgrade() {
                      ws.update(cx, |this, cx| {
                        save_ssh_profile_secrets(
                          &this.data_dir(),
                          &profile.id,
                          &password,
                          &passphrase,
                        );
                        if let Some(existing) = this.ssh_profiles.iter_mut().find(|item| item.id == profile.id) {
                          *existing = profile;
                        } else {
                          this.ssh_profiles.push(profile);
                        }
                        this.persist_all_and_sync(cx);
                        cx.notify();
                        cx.refresh_windows();
                      });
                    }
                    window.close_dialog(cx);
                  }
                }),
            ),
        )
    });
  }

pub(in crate::workspace) fn delete_ssh_profile(ws: &mut Workspace, id: &str, cx: &mut Context<Workspace>) {
  ws.ssh_profiles.retain(|profile| profile.id != id);
  let _ = duckling_core::secret_store::secret_delete(&ws.data_dir(), &ssh_profile_secret_id(id));
  ws.persist_all_and_sync(cx);
  cx.notify();
  cx.refresh_windows();
}
pub(in crate::workspace) fn import_from_tauri(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let imported = import_tauri_connections(&crate::identity::tauri_data_dir());
    if imported.is_empty() {
      window.push_notification(
        (
          NotificationType::Warning,
          rust_i18n::t!("app.no_connections_found").to_string(),
        ),
        cx,
      );
      return;
    }
    for conn in imported {
      if ws.connections.iter().any(|c| c.id == conn.id) {
        continue;
      }
      let secrets = duckling_core::secret_store::secret_get_with_service(
        crate::identity::TAURI_KEYRING_SERVICE,
        &crate::identity::tauri_data_dir(),
        &conn.id,
      )
        .ok()
        .flatten();
      if let Some(secrets) = secrets {
        let _ = duckling_core::secret_store::secret_set(&ws.data_dir(), &conn.id, secrets);
      }
      ws.connections.push(conn);
    }
    ws.persist_all_and_sync(cx);
    ws.register_saved_connections(cx);
    ws.rebuild_explorer(cx);
    window.push_notification(
      (
        NotificationType::Success,
        rust_i18n::t!("app.imported").to_string(),
      ),
      cx,
    );
    cx.notify();
  }
