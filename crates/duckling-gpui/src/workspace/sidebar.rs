
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dock::DockPlacement;
use gpui_kit::component::empty::{
  Empty, EmptyDescription, EmptyHeader, EmptyTitle,
};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::tree::{tree, TreeState};
use gpui_kit::component::{
  h_flex, v_flex, Icon, IconName, StyledExt as _,
};
use gpui_kit::component::dock::PanelId;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::actions::*;
use super::helpers::*;
use super::metadata_panel::MetadataKind;
use super::{SidebarPanel, Workspace};

fn explorer_node_menu(menu: PopupMenu, id: String, view: Entity<Workspace>, cx: &App) -> PopupMenu {
  if let Some(conn_id) = id.strip_prefix("conn:") {
    let dialect = view.read(cx).explorer_dialect(conn_id);
    let mut menu = menu
      .menu(rust_i18n::t!("app.refresh").to_string(), Box::new(RefreshExplorer))
      .menu(rust_i18n::t!("app.add_connection").to_string(), Box::new(AddConnection))
      .menu(rust_i18n::t!("app.properties").to_string(), Box::new(EditConnection))
      .menu(rust_i18n::t!("app.rename").to_string(), Box::new(RenameConnection))
      .menu(rust_i18n::t!("app.move_up").to_string(), Box::new(MoveConnectionUp))
      .menu(rust_i18n::t!("app.move_down").to_string(), Box::new(MoveConnectionDown))
      .menu(rust_i18n::t!("app.delete").to_string(), Box::new(DeleteConnection));
    if dialect == "folder" || dialect == "quack" {
      if let Some(path) = view.read(cx).payload_for(conn_id).and_then(|payload| payload.path.or(payload.uri)) {
        menu = schema_folder_actions(menu, conn_id.to_string(), path, view.clone(), cx);
      }
    } else if crate::capabilities::can_metadata(&dialect) {
      let show_view = view.clone();
      let show_conn = conn_id.to_string();
      menu = menu.item(PopupMenuItem::new(rust_i18n::t!("app.show_schema").to_string()).on_click(move |_, window, cx| {
        show_view.update(cx, |this, cx| {
          this.open_metadata(
            MetadataKind::Schema,
            rust_i18n::t!("app.show_schema").to_string(),
            String::new(),
            String::new(),
            &show_conn,
            window,
            cx,
          );
        });
      }));
    }
    return menu;
  }
  if let Some((conn_id, table)) = crate::reveal::parse_table_explorer_id(&id) {
    return table_node_menu(menu, conn_id, table, view, cx);
  }
  if let Some((conn_id, path)) = crate::reveal::parse_node_explorer_id(&id) {
    if crate::reveal::is_browsable_data_file(&path) {
      return table_node_menu(menu, conn_id, path, view, cx);
    }
    return schema_node_menu(menu, conn_id, path, view, cx);
  }
  menu
}

fn table_node_menu(menu: PopupMenu, conn_id: String, table: String, view: Entity<Workspace>, cx: &App) -> PopupMenu {
  let open_view = view.clone();
  let open_conn = conn_id.clone();
  let open_table = table.clone();
  let columns_view = view.clone();
  let columns_conn = conn_id.clone();
  let columns_table = table.clone();
  let describe_view = view.clone();
  let describe_conn = conn_id.clone();
  let describe_table = table.clone();
  let sample_view = view.clone();
  let sample_conn = conn_id.clone();
  let sample_table = table.clone();
  let copy_table = table.clone();
  let drop_view = view.clone();
  menu
    .item(PopupMenuItem::new(rust_i18n::t!("app.open_table").to_string()).on_click(move |_, window, cx| {
      open_view.update(cx, |this, cx| {
        this.activate_explorer_connection(&open_conn, cx);
        this.open_table(open_table.clone(), window, cx);
      });
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.show_columns").to_string()).on_click(move |_, window, cx| {
      columns_view.update(cx, |this, cx| {
        this.open_metadata(
          MetadataKind::Columns,
          format!("{} · {}", rust_i18n::t!("app.show_columns"), columns_table),
          columns_table.clone(),
          String::new(),
          &columns_conn,
          window,
          cx,
        );
      });
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.count_rows").to_string()).on_click({
      let count_view = view.clone();
      let count_conn = conn_id.clone();
      let count_table = table.clone();
      move |_, window, cx| {
        count_view.update(cx, |this, cx| {
          this.count_table_rows(&count_conn, &count_table, window, cx);
        });
      }
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.describe_table").to_string()).on_click(move |_, window, cx| {
      describe_view.update(cx, |this, cx| {
        this.activate_explorer_connection(&describe_conn, cx);
        let dialect = this.explorer_dialect(&describe_conn);
        let table = this.browse_table_expr(&describe_conn, &describe_table);
        this.open_sql_and_run(crate::sql::describe_sql(&table, &dialect), window, cx);
      });
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.sample_100").to_string()).on_click(move |_, window, cx| {
      sample_view.update(cx, |this, cx| {
        this.activate_explorer_connection(&sample_conn, cx);
        let dialect = this.explorer_dialect(&sample_conn);
        let table = this.browse_table_expr(&sample_conn, &sample_table);
        this.open_sql_and_run(crate::sql::sample_sql(&table, &dialect, 100), window, cx);
      });
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.copy_path").to_string()).on_click(move |_, _, cx| {
      cx.write_to_clipboard(ClipboardItem::new_string(copy_table.clone()));
    }))
    .when(crate::capabilities::can_open_path(&view.read(cx).explorer_dialect(&conn_id)), |menu| {
      let open_path_view = view.clone();
      let open_path = table.clone();
      menu.item(PopupMenuItem::new(rust_i18n::t!("app.open_path").to_string()).on_click(move |_, window, cx| {
        open_path_view.update(cx, |this, cx| this.open_path_in_file_manager(&open_path, window, cx));
      }))
    })
    .when(crate::capabilities::can_drop_table(&view.read(cx).explorer_dialect(&conn_id)), |menu| {
      let dialect = view.read(cx).explorer_dialect(&conn_id);
      menu.separator().item(
        PopupMenuItem::new(if dialect == "folder" {
          rust_i18n::t!("app.delete_file").to_string()
        } else {
          rust_i18n::t!("app.drop_table").to_string()
        })
        .danger()
        .on_click(move |_, window, cx| {
          drop_view.update(cx, |this, cx| {
            this.confirm_drop_table(conn_id.clone(), table.clone(), window, cx);
          });
        }),
      )
    })
}

fn sql_node_menu(menu: PopupMenu, id: String, view: Entity<Workspace>) -> PopupMenu {
  if let Some(scratch_id) = id.strip_prefix("scratch:") {
    let open_view = view.clone();
    let open_id = format!("scratch:{scratch_id}");
    let delete_id = scratch_id.to_string();
    return menu
      .item(PopupMenuItem::new(rust_i18n::t!("app.open_table").to_string()).on_click(move |_, window, cx| {
        open_view.update(cx, |this, cx| this.on_tree_activate(&open_id, window, cx));
      }))
      .item(
        PopupMenuItem::new(rust_i18n::t!("app.delete_scratch").to_string())
          .danger()
          .on_click(move |_, window, cx| {
            view.update(cx, |this, cx| {
              this.confirm_delete_scratch(delete_id.clone(), window, cx);
            });
          }),
      );
  }
  if let Some(folder) = id.strip_prefix("folder:") {
    let folder = folder.to_string();
    return menu.item(
      PopupMenuItem::new(rust_i18n::t!("app.remove_sql_folder").to_string()).on_click(move |_, _, cx| {
        view.update(cx, |this, cx| this.remove_sql_folder(&folder, cx));
      }),
    );
  }
  if let Some(path) = id.strip_prefix("sql:") {
    let open_id = format!("sql:{path}");
    return menu.item(PopupMenuItem::new(rust_i18n::t!("app.open_table").to_string()).on_click(
      move |_, window, cx| {
        view.update(cx, |this, cx| this.on_tree_activate(&open_id, window, cx));
      },
    ));
  }
  menu
}

fn schema_folder_actions(menu: PopupMenu, conn_id: String, path: String, view: Entity<Workspace>, cx: &App) -> PopupMenu {
  schema_node_menu(menu, conn_id, path, view, cx)
}

fn schema_node_menu(menu: PopupMenu, conn_id: String, path: String, view: Entity<Workspace>, cx: &App) -> PopupMenu {
  let dialect = view.read(cx).explorer_dialect(&conn_id);
  let browsable = crate::capabilities::is_browsable_path_node("path", &path, &dialect)
    || (dialect == "folder" && view.read(cx).payload_for(&conn_id).and_then(|payload| payload.path).as_deref() == Some(path.as_str()));
  let show_view = view.clone();
  let show_conn = conn_id.clone();
  let show_path = path.clone();
  let copy_path = path.clone();
  let refresh_view = view.clone();
  let mut menu = menu;
  if browsable {
    let files_view = view.clone();
    let files_conn = conn_id.clone();
    let files_path = path.clone();
    menu = menu.item(PopupMenuItem::new(rust_i18n::t!("app.show_file_list").to_string()).on_click(move |_, window, cx| {
      files_view.update(cx, |this, cx| {
        this.open_metadata(
          MetadataKind::Files,
          format!("{} · {}", rust_i18n::t!("app.show_file_list"), files_path),
          files_path.clone(),
          String::new(),
          &files_conn,
          window,
          cx,
        );
      });
    }));
    if crate::capabilities::can_union_query(&dialect) {
      let parquet_view = view.clone();
      let parquet_conn = conn_id.clone();
      let parquet_path = path.clone();
      let csv_view = view.clone();
      let csv_conn = conn_id.clone();
      let csv_path = path.clone();
      menu = menu
        .item(PopupMenuItem::new(rust_i18n::t!("app.query_all_parquet").to_string()).on_click(move |_, window, cx| {
          parquet_view.update(cx, |this, cx| {
            this.activate_explorer_connection(&parquet_conn, cx);
            this.open_table(crate::folder_ops::union_parquet_expr(&parquet_path), window, cx);
          });
        }))
        .item(PopupMenuItem::new(rust_i18n::t!("app.query_all_csv").to_string()).on_click(move |_, window, cx| {
          csv_view.update(cx, |this, cx| {
            this.activate_explorer_connection(&csv_conn, cx);
            this.open_table(crate::folder_ops::union_csv_expr(&csv_path), window, cx);
          });
        }));
    }
    if crate::capabilities::can_find(&dialect) {
      let search_view = view.clone();
      let search_conn = conn_id.clone();
      let search_path = path.clone();
      menu = menu.item(PopupMenuItem::new(rust_i18n::t!("app.search").to_string()).on_click(move |_, window, cx| {
        search_view.update(cx, |this, cx| {
          this.open_folder_search(search_conn.clone(), search_path.clone(), window, cx);
        });
      }));
    }
    if crate::capabilities::can_open_path(&dialect) {
      let open_view = view.clone();
      let open_path = path.clone();
      menu = menu.item(PopupMenuItem::new(rust_i18n::t!("app.open_path").to_string()).on_click(move |_, window, cx| {
        open_view.update(cx, |this, cx| this.open_path_in_file_manager(&open_path, window, cx));
      }));
    }
  } else {
    menu = menu.item(PopupMenuItem::new(rust_i18n::t!("app.show_schema").to_string()).on_click(move |_, window, cx| {
      show_view.update(cx, |this, cx| {
        this.open_metadata(
          MetadataKind::Schema,
          format!("{} · {}", rust_i18n::t!("app.show_schema"), show_path),
          crate::sql::selected_schema_name(&show_path),
          String::new(),
          &show_conn,
          window,
          cx,
        );
      });
    }));
  }
  menu
    .item(PopupMenuItem::new(rust_i18n::t!("app.copy_path").to_string()).on_click(move |_, _, cx| {
      cx.write_to_clipboard(ClipboardItem::new_string(copy_path.clone()));
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.refresh").to_string()).on_click(move |_, _, cx| {
      refresh_view.update(cx, |this, cx| {
        this.activate_explorer_connection(&conn_id, cx);
        this.refresh_schema(cx);
      });
    }))
}

pub(in crate::workspace) fn render_sidebar_header(_ws: &Workspace, panel: SidebarPanel, cx: &mut Context<Workspace>) -> impl IntoElement {
    let title = match panel {
      SidebarPanel::Explorer => rust_i18n::t!("app.database_explorer"),
      SidebarPanel::Favorites => rust_i18n::t!("app.favorites"),
      SidebarPanel::Code => rust_i18n::t!("app.code"),
      SidebarPanel::History => rust_i18n::t!("app.history"),
      SidebarPanel::Tabs => rust_i18n::t!("app.tabs"),
    };
    v_flex()
      .px_2()
      .pt_2()
      .pb_1()
      .gap_1()
      .flex_none()
      .child(
        div()
          .w_full()
          .overflow_hidden()
          .whitespace_nowrap()
          .text_ellipsis()
          .text_sm()
          .font_medium()
          .child(title.to_string()),
      )
      .child(
        h_flex()
          .w_full()
          .gap_1()
          .flex_wrap()
          .when(panel == SidebarPanel::Explorer, |row| {
            row
              .child(
                Button::new("sidebar-search")
                  .ghost()
                  .icon(IconName::Search)
                  .tooltip(rust_i18n::t!("app.open_anything").to_string())
                  .on_click(cx.listener(|this, _, window, cx| this.open_command(window, cx))),
              )
              .child(
                Button::new("sidebar-expand")
                  .ghost()
                  .icon(IconName::ChevronsUpDown)
                  .tooltip(rust_i18n::t!("app.expand_all").to_string())
                  .on_click(cx.listener(|this, _, _, cx| {
                    this.explorer_expanded = true;
                    this.rebuild_explorer_with(false, cx);
                    cx.notify();
                  })),
              )
              .child(
                Button::new("sidebar-collapse")
                  .ghost()
                  .icon(IconName::ChevronUp)
                  .tooltip(rust_i18n::t!("app.collapse_all").to_string())
                  .on_click(cx.listener(|this, _, _, cx| {
                    this.explorer_expanded = false;
                    this.rebuild_explorer_with(false, cx);
                    cx.notify();
                  })),
              )
          })
          .when(panel == SidebarPanel::Explorer, |row| {
            row
              .child(
                Button::new("sidebar-add")
                  .ghost()
                  .icon(IconName::Plus)
                  .tooltip(rust_i18n::t!("app.add_connection").to_string())
                  .on_click(cx.listener(|this, _, window, cx| this.open_connection_dialog(window, cx))),
              )
              .child(
                Button::new("sidebar-folder")
                  .ghost()
                  .icon(IconName::Folder)
                  .tooltip(rust_i18n::t!("app.add_folder").to_string())
                  .on_click(cx.listener(|this, _, window, cx| this.add_data_folder(window, cx))),
              )
              .child(
                Button::new("sidebar-refresh")
                  .ghost()
                  .icon(IconName::RotateCw)
                  .tooltip(rust_i18n::t!("app.refresh").to_string())
                  .on_click(cx.listener(|this, _, _, cx| this.refresh_schema(cx))),
              )
              .child(
                Button::new("sidebar-reveal")
                  .ghost()
                  .icon(IconName::Inspector)
                  .tooltip(rust_i18n::t!("app.reveal_current_tab").to_string())
                  .on_click(cx.listener(|this, _, window, cx| this.reveal_current_tab(window, cx))),
              )
              .child(
                Button::new("sidebar-fav")
                  .ghost()
                  .icon(IconName::Star)
                  .tooltip(rust_i18n::t!("app.favorites").to_string())
                  .on_click(cx.listener(|this, _, _, cx| this.favorite_selected(cx))),
              )
          })
          .when(panel == SidebarPanel::Code, |row| {
            row.child(
              Button::new("sidebar-sql-folder")
                .ghost()
                .icon(IconName::Plus)
                .tooltip(rust_i18n::t!("app.add_sql_folder").to_string())
                .on_click(cx.listener(|this, _, window, cx| this.add_sql_folder(window, cx))),
            )
          })
          .when(panel == SidebarPanel::History, |row| {
            row.child(
              Button::new("sidebar-clear-history")
                .ghost()
                .icon(IconName::Close)
                .tooltip(rust_i18n::t!("app.clear_history").to_string())
                .on_click(cx.listener(|this, _, _, cx| this.clear_history(cx))),
            )
          }),
      )
  }

pub(in crate::workspace) fn render_sidebar_body(
  ws: &Workspace,
  panel: SidebarPanel,
  query: String,
  tree_state: Entity<TreeState>,
  sql_tree: Entity<TreeState>,
  view: Entity<Workspace>,
  cx: &mut Context<Workspace>,
) -> AnyElement {
    match panel {
      SidebarPanel::Explorer => div()
        .id("explorer-tree")
        .flex_1()
        .min_h_0()
        .size_full()
        .overflow_hidden()
        .track_focus(&ws.explorer_focus)
        .key_context("ExplorerTree")
        .on_action({
          let view = view.clone();
          move |_: &TreeRename, window, cx| {
            view.update(cx, |this, cx| this.handle_tree_hotkey(super::TreeHotkey::Rename, window, cx));
          }
        })
        .on_action({
          let view = view.clone();
          move |_: &TreeProperties, window, cx| {
            view.update(cx, |this, cx| this.handle_tree_hotkey(super::TreeHotkey::Properties, window, cx));
          }
        })
        .on_action({
          let view = view.clone();
          move |_: &TreeEditor, window, cx| {
            view.update(cx, |this, cx| this.handle_tree_hotkey(super::TreeHotkey::Editor, window, cx));
          }
        })
        .on_action({
          let view = view.clone();
          move |_: &TreeRefresh, window, cx| {
            view.update(cx, |this, cx| this.handle_tree_hotkey(super::TreeHotkey::Refresh, window, cx));
          }
        })
        .on_action({
          let view = view.clone();
          move |_: &TreeDelete, window, cx| {
            view.update(cx, |this, cx| this.handle_tree_hotkey(super::TreeHotkey::Delete, window, cx));
          }
        })
        .context_menu(|menu, _, _| {
          menu
            .menu(rust_i18n::t!("app.refresh").to_string(), Box::new(RefreshExplorer))
            .menu(rust_i18n::t!("app.add_connection").to_string(), Box::new(AddConnection))
            .menu(rust_i18n::t!("app.properties").to_string(), Box::new(EditConnection))
            .menu(rust_i18n::t!("app.rename").to_string(), Box::new(RenameConnection))
            .menu(rust_i18n::t!("app.move_up").to_string(), Box::new(MoveConnectionUp))
            .menu(rust_i18n::t!("app.move_down").to_string(), Box::new(MoveConnectionDown))
            .menu(rust_i18n::t!("app.delete").to_string(), Box::new(DeleteConnection))
        })
        .child(tree(&tree_state, {
          let view = view.clone();
          let connections = ws.connections.clone();
          move |ix, entry, selected, _, cx| {
            let id = entry.item().id.clone();
            explorer_tree_item(ix, entry, selected, &connections, cx).on_click({
              let view = view.clone();
              let id = id.clone();
              move |_, window, cx| {
                view.update(cx, |this, cx| {
                  this.explorer_focus.focus(window, cx);
                  this.explorer_tree.update(cx, |state, cx| {
                    state.set_selected_index(Some(ix), cx);
                  });
                  this.on_tree_activate(&id, window, cx);
                });
              }
            })
          }
        })
        .context_menu({
          let view = view.clone();
          move |_, entry, menu, _, cx| explorer_node_menu(menu, entry.item().id.to_string(), view.clone(), cx)
        })
        .size_full())
        .when(ws.connections.is_empty(), |el| {
          el.child(
            div().px_3().pb_3().child(
              Empty::new().header(
                EmptyHeader::new()
                  .title(EmptyTitle::new().child(rust_i18n::t!("app.add_connection").to_string()))
                  .description(
                    EmptyDescription::new().child(rust_i18n::t!("app.add_connection_hint").to_string()),
                  ),
              ),
            ),
          )
        })
        .into_any_element(),
      SidebarPanel::Code => {
        let empty = ws.workspace.sql_folders.is_empty() && !ws.has_scratch_sql;
        div()
          .id("sql-tree")
          .flex_1()
          .min_h_0()
          .size_full()
          .overflow_hidden()
          .child(tree(&sql_tree, {
            let view = view.clone();
            move |ix, entry, selected, _, cx| {
              let id = entry.item().id.clone();
              explorer_tree_item(ix, entry, selected, &[], cx).on_click({
                let view = view.clone();
                let id = id.clone();
                move |_, window, cx| {
                  view.update(cx, |this, cx| {
                    this.sql_tree.update(cx, |state, cx| {
                      state.set_selected_index(Some(ix), cx);
                    });
                    this.on_tree_activate(&id, window, cx);
                  });
                }
              })
            }
          })
          .context_menu({
            let view = view.clone();
            move |_, entry, menu, _, _| sql_node_menu(menu, entry.item().id.to_string(), view.clone())
          })
          .size_full())
          .when(empty, |el| {
            el.child(
              div().px_3().child(
                Empty::new().header(
                  EmptyHeader::new()
                    .title(EmptyTitle::new().child(rust_i18n::t!("app.code").to_string()))
                    .description(EmptyDescription::new().child(rust_i18n::t!("app.empty_code").to_string())),
                ),
              ),
            )
          })
          .into_any_element()
      }
      SidebarPanel::Favorites => {
        let mut rows = Vec::new();
        for fav in &ws.workspace.favorites {
          if query.is_empty() || fav.title.to_lowercase().contains(&query) {
            let id = format!("fav:{}", fav.id);
            let fav_id = fav.id.clone();
            let menu_view = view.clone();
            let row_view = view.clone();
            let open_id = id.clone();
            rows.push(
              div()
                .id(SharedString::from(format!("fav-row-{}", fav.id)))
                .w_full()
                .context_menu(move |menu, _, _| {
                  let open_view = menu_view.clone();
                  let open_id = open_id.clone();
                  let view = menu_view.clone();
                  let fav_id = fav_id.clone();
                  menu
                    .item(PopupMenuItem::new(rust_i18n::t!("app.open_table").to_string()).on_click(
                      move |_, window, cx| {
                        open_view.update(cx, |this, cx| this.on_tree_activate(&open_id, window, cx));
                      },
                    ))
                    .item(PopupMenuItem::new(rust_i18n::t!("app.unpin").to_string()).on_click(
                      move |_, _, cx| {
                        view.update(cx, |this, cx| this.unpin_favorite(&fav_id, cx));
                      },
                    ))
                })
                .child(sidebar_row(
                  id.clone(),
                  IconName::Star,
                  fav.title.clone(),
                  cx,
                  {
                    let id = id.clone();
                    move |_, window, cx| {
                      row_view.update(cx, |this, cx| this.on_tree_activate(&id, window, cx));
                    }
                  },
                ))
                .into_any_element(),
            );
          }
        }
        for bookmark in &ws.workspace.bookmarks {
          let label = {
            let preview = sql_preview(&bookmark.sql, 40);
            if preview.is_empty() {
              sql_preview(&bookmark.title, 40)
            } else {
              preview
            }
          };
          if query.is_empty() || label.to_lowercase().contains(&query) {
            let id = format!("bookmark:{}", bookmark.id);
            let bookmark_id = bookmark.id.clone();
            let menu_view = view.clone();
            let row_view = view.clone();
            let open_id = id.clone();
            rows.push(
              div()
                .id(SharedString::from(format!("bookmark-row-{}", bookmark.id)))
                .w_full()
                .context_menu(move |menu, _, _| {
                  let open_view = menu_view.clone();
                  let open_id = open_id.clone();
                  let view = menu_view.clone();
                  let bookmark_id = bookmark_id.clone();
                  menu
                    .item(PopupMenuItem::new(rust_i18n::t!("app.open_table").to_string()).on_click(
                      move |_, window, cx| {
                        open_view.update(cx, |this, cx| this.on_tree_activate(&open_id, window, cx));
                      },
                    ))
                    .item(
                      PopupMenuItem::new(rust_i18n::t!("app.delete_bookmark").to_string())
                        .danger()
                        .on_click(move |_, _, cx| {
                          view.update(cx, |this, cx| this.delete_bookmark(&bookmark_id, cx));
                        }),
                    )
                })
                .child(sidebar_row(
                  id.clone(),
                  IconName::BookOpen,
                  label,
                  cx,
                  {
                    let id = id.clone();
                    move |_, window, cx| {
                      row_view.update(cx, |this, cx| this.on_tree_activate(&id, window, cx));
                    }
                  },
                ))
                .into_any_element(),
            );
          }
        }
        let empty = rows.is_empty();
        v_flex()
          .id("favorites-list")
          .flex_1()
          .min_h_0()
          .size_full()
          .overflow_y_scroll()
          .children(rows)
          .when(empty, |el| {
            el.child(
              div().px_3().child(
                Empty::new().header(
                  EmptyHeader::new()
                    .title(EmptyTitle::new().child(rust_i18n::t!("app.favorites").to_string()))
                    .description(
                      EmptyDescription::new().child(rust_i18n::t!("app.empty_favorites_panel").to_string()),
                    ),
                ),
              ),
            )
          })
          .into_any_element()
      }
      SidebarPanel::History => {
        let mut rows = Vec::new();
        let mut last = String::new();
        for run in ws.workspace.runs.iter().take(80) {
          let label = sql_preview(&run.sql, 48);
          if label == last {
            continue;
          }
          last = label.clone();
          if query.is_empty() || label.to_lowercase().contains(&query) {
            let id = format!("run:{}", run.id);
            let run_id = run.id.clone();
            let menu_view = view.clone();
            let row_view = view.clone();
            let open_id = id.clone();
            rows.push(
              div()
                .id(SharedString::from(format!("run-row-{}", run.id)))
                .w_full()
                .context_menu(move |menu, _, _| {
                  let open_view = menu_view.clone();
                  let open_id = open_id.clone();
                  let view = menu_view.clone();
                  let run_id = run_id.clone();
                  menu
                    .item(PopupMenuItem::new(rust_i18n::t!("app.open_table").to_string()).on_click(
                      move |_, window, cx| {
                        open_view.update(cx, |this, cx| this.on_tree_activate(&open_id, window, cx));
                      },
                    ))
                    .item(
                      PopupMenuItem::new(rust_i18n::t!("app.delete").to_string())
                        .danger()
                        .on_click(move |_, _, cx| {
                          view.update(cx, |this, cx| this.delete_run(&run_id, cx));
                        }),
                    )
                })
                .child(sidebar_row(
                  id.clone(),
                  IconName::RotateCw,
                  label,
                  cx,
                  {
                    let id = id.clone();
                    move |_, window, cx| {
                      row_view.update(cx, |this, cx| this.on_tree_activate(&id, window, cx));
                    }
                  },
                ))
                .into_any_element(),
            );
          }
        }
        let empty = rows.is_empty();
        v_flex()
          .id("history-list")
          .flex_1()
          .min_h_0()
          .size_full()
          .overflow_y_scroll()
          .children(rows)
          .when(empty, |el| {
            el.child(
              div().px_3().child(
                Empty::new().header(
                  EmptyHeader::new()
                    .title(EmptyTitle::new().child(rust_i18n::t!("app.history").to_string()))
                    .description(EmptyDescription::new().child(rust_i18n::t!("app.empty_history").to_string())),
                ),
              ),
            )
          })
          .into_any_element()
      }
      SidebarPanel::Tabs => {
        use std::collections::BTreeMap;
        #[derive(Clone)]
        struct TabEntry {
          id: PanelId,
          label: String,
          panel_name: SharedString,
          dump_info: gpui_kit::component::dock::PanelInfo,
        }
        let mut groups: BTreeMap<String, (String, String, Vec<TabEntry>)> = BTreeMap::new();
        let area = ws.dock_area.read(cx);
        if let Some(tree) = area.layout(DockPlacement::Center) {
          for id in tree.panels() {
            let Some(panel) = area.panel(id) else {
              continue;
            };
            let dump = panel.dump(cx);
            let panel_name = panel.panel_name(cx);
            let label = tab_label(panel_name, &dump.info);
            if !query.is_empty() && !label.to_lowercase().contains(&query) {
              continue;
            }
            let conn_id = panel_connection_id(&dump.info).unwrap_or_else(|| "__other".to_string());
            let dialect = panel_payload_dialect(&dump.info).unwrap_or_else(|| "root".to_string());
            let group_label = ws
              .connections
              .iter()
              .find(|conn| conn.id == conn_id)
              .map(connection_label)
              .unwrap_or_else(|| rust_i18n::t!("app.tabs").to_string());
            groups
              .entry(conn_id.clone())
              .or_insert((group_label, dialect, Vec::new()))
              .2
              .push(TabEntry {
                id,
                label,
                panel_name: SharedString::from(panel_name),
                dump_info: dump.info.clone(),
              });
          }
        }
        let mut rows = Vec::new();
        for (conn_id, (group_label, dialect, tabs)) in groups {
          let group_visible = query.is_empty()
            || group_label.to_lowercase().contains(&query)
            || tabs.iter().any(|tab| tab.label.to_lowercase().contains(&query));
          if !group_visible {
            continue;
          }
          let toggle_view = view.clone();
          let group_key = conn_id.clone();
          rows.push(
            sidebar_row(
              format!("tab-group:{group_key}"),
              crate::dialect_icons::connection_icon(&dialect),
              format!("{} ({})", group_label, tabs.len()),
              cx,
              move |_, _, cx| {
                let key = group_key.clone();
                toggle_view.update(cx, |this, cx| {
                  if this.tab_groups_collapsed.contains(&key) {
                    this.tab_groups_collapsed.remove(&key);
                  } else {
                    this.tab_groups_collapsed.insert(key);
                  }
                  cx.notify();
                });
              },
            ),
          );
          if !ws.tab_groups_collapsed.contains(&conn_id) {
            for tab in tabs {
              let view = view.clone();
              let menu_view = view.downgrade();
              let id = tab.id;
              let tab_icon_element =
                Icon::new(tab_icon(tab.panel_name.as_ref())).into_any_element();
              rows.push(
                div()
                  .id(SharedString::from(format!("tab-row-{id:?}")))
                  .w_full()
                  .pl_5()
                  .context_menu(move |menu, _, cx| {
                    super::tab_menu::tab_context_menu(menu, id, menu_view.clone(), cx)
                  })
                  .child(sidebar_row(
                    format!("tab:{id:?}"),
                    tab_icon_element,
                    tab.label,
                    cx,
                    move |_, window, cx| {
                      view.update(cx, |this, cx| {
                        this.dock_area.update(cx, |area, cx| area.select_panel(id, window, cx));
                      });
                    },
                  ))
                  .into_any_element(),
              );
            }
          }
        }
        let empty = rows.is_empty();
        v_flex()
          .id("tabs-list")
          .flex_1()
          .min_h_0()
          .size_full()
          .overflow_y_scroll()
          .children(rows)
          .when(empty, |el| {
            el.child(
              div().px_3().child(
                Empty::new().header(
                  EmptyHeader::new()
                    .title(EmptyTitle::new().child(rust_i18n::t!("app.tabs").to_string()))
                    .description(EmptyDescription::new().child(rust_i18n::t!("app.empty_tabs").to_string())),
                ),
              ),
            )
          })
          .into_any_element()
      }
    }
  }
