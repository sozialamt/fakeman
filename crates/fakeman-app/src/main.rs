#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod editor;
mod import;
mod json_view;
mod mapping;
mod prefs;
mod response;
mod state;
mod theme;
mod transfer;

use std::path::PathBuf;

use anyhow::Context as _;
use assets::FakemanAssets;
use editor::{RequestEditor, RequestTab};
use fakeman_core::{Endpoint, EndpointId as CoreEndpointId, Method};
use fakeman_store::{EndpointId, Store};
use gpui_kit::component::{
    Icon, IconName, Sizable as _, Size, TitleBar, WindowExt as _,
    button::{Button, ButtonRounded, ButtonVariant, ButtonVariants as _},
    h_flex,
    input::{Escape, Input, InputEvent, InputState},
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
    notification::Notification,
    resizable::{ResizableState, h_resizable, resizable_panel, v_resizable},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use import::ImportForm;
use prefs::{Prefs, SavedBounds, ThemeChoice};
use response::ResponsePanel;
use state::{AppState, StateError};
use theme::{ActiveTokens as _, Tokens, corner, dim, font_size, method_label, spacing};

const WORKSPACE: &str = "My Workspace";

const SEND_TOOLTIP: &str = if cfg!(target_os = "macos") {
    "Send (Cmd+Enter)"
} else {
    "Send (Ctrl+Enter)"
};

actions!(
    fakeman,
    [
        NewEndpoint,
        DuplicateEndpoint,
        SendRequest,
        CancelRun,
        SaveEndpoint
    ]
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarView {
    Collections,
    History,
}

struct Rename {
    id: EndpointId,
    input: Entity<InputState>,
    _subscription: Subscription,
}

struct FakemanWindow {
    state: Entity<AppState>,
    focus: FocusHandle,
    url: Entity<InputState>,
    search: Entity<InputState>,
    rename: Option<Rename>,
    shown: Option<EndpointId>,
    request_tab: RequestTab,
    editor: Option<Entity<RequestEditor>>,
    response: Entity<ResponsePanel>,
    sidebar_view: SidebarView,
    prefs: Prefs,
    prefs_path: Option<PathBuf>,
    _subscriptions: Vec<Subscription>,
}

impl FakemanWindow {
    fn new(
        state: Entity<AppState>,
        prefs: Prefs,
        prefs_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url = cx.new(|cx| InputState::new(window, cx).placeholder("Enter URL or paste text"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search collections"));
        let response = cx.new(|cx| ResponsePanel::new(state.clone(), cx));
        let subscriptions = vec![
            cx.subscribe_in(&url, window, |this, url, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = url.read(cx).value();
                    this.state.update(cx, |state, cx| {
                        state.set_url(&value);
                        state.schedule_save(cx);
                    });
                }
            }),
            cx.subscribe_in(&search, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&state, window, |_, _, StateError(message), window, cx| {
                window.push_notification(Notification::error(message.clone()).title("fakeman"), cx);
            }),
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.observe(&response, |_, _, cx| cx.notify()),
        ];
        let flush_state = state.clone();
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            flush_state.update(cx, |state, cx| state.flush_or_report(cx));
            let bounds = SavedBounds::from_window(window.window_bounds());
            this.update(cx, |this, _| {
                this.prefs.window = Some(bounds);
                // Nothing can be reported once the window is closing.
                let _ = this.save_prefs();
            })
            .ok();
            true
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        let mut this = Self {
            state,
            focus,
            url,
            search,
            rename: None,
            shown: None,
            request_tab: RequestTab::Body,
            editor: None,
            response,
            sidebar_view: SidebarView::Collections,
            prefs,
            prefs_path,
            _subscriptions: subscriptions,
        };
        this.sync_editor(window, cx);
        this
    }

    /// Runs a state change, reports a failure as a notification, and points
    /// the editor at the endpoint that is selected afterwards.
    fn update_state<R>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut AppState) -> anyhow::Result<R>,
    ) -> Option<R> {
        let result = self.state.update(cx, |state, cx| {
            let result = change(state);
            cx.notify();
            result
        });
        self.sync_editor(window, cx);
        result
            .map_err(|err| {
                window.push_notification(
                    Notification::error(format!("{err:#}")).title("fakeman"),
                    cx,
                );
            })
            .ok()
    }

    fn sync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        if state.selected() == self.shown {
            return;
        }
        self.shown = state.selected();
        let draft = state.draft().cloned();
        let url = draft
            .as_ref()
            .map(|draft| draft.url.clone())
            .unwrap_or_default();
        self.url
            .update(cx, |input, cx| input.set_value(url, window, cx));
        self.editor = draft.as_ref().map(|draft| {
            cx.new(|cx| RequestEditor::new(self.state.clone(), draft, self.request_tab, window, cx))
        });
        cx.notify();
    }

    fn select(&mut self, id: EndpointId, window: &mut Window, cx: &mut Context<Self>) {
        self.update_state(window, cx, |state| state.select(id));
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.update_state(window, cx, AppState::create) {
            self.start_rename(id, window, cx);
        }
    }

    fn duplicate(&mut self, id: EndpointId, window: &mut Window, cx: &mut Context<Self>) {
        self.update_state(window, cx, |state| state.duplicate(id));
    }

    fn on_new_endpoint(&mut self, _: &NewEndpoint, window: &mut Window, cx: &mut Context<Self>) {
        self.create(window, cx);
    }

    fn on_duplicate_endpoint(
        &mut self,
        _: &DuplicateEndpoint,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.state.read(cx).selected() {
            self.duplicate(id, window, cx);
        }
    }

    fn save_prefs(&self) -> std::io::Result<()> {
        match &self.prefs_path {
            Some(path) => self.prefs.save(path),
            None => Ok(()),
        }
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prefs.theme = self.prefs.theme.toggled();
        tokens_for(self.prefs.theme).install(cx);
        cx.refresh_windows();
        if let Err(err) = self.save_prefs() {
            window.push_notification(
                Notification::error(format!("Could not save settings: {err}")).title("fakeman"),
                cx,
            );
        }
    }

    fn on_save(&mut self, _: &SaveEndpoint, _: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.flush_or_report(cx));
    }

    fn notify(window: &mut Window, cx: &mut App, result: anyhow::Result<String>) {
        let notification = match result {
            Ok(message) => Notification::success(message),
            Err(err) => Notification::error(format!("{err:#}")),
        };
        window.push_notification(notification.title("fakeman"), cx);
    }

    fn import_menu(t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        Button::new("import")
            .ghost()
            .small()
            .child(Self::small_button(t, "Import"))
            .dropdown_menu(move |menu, _, _| {
                let file = this.clone();
                let curl = this.clone();
                menu.item(
                    PopupMenuItem::new("From file (JSON)").on_click(move |_, window, cx| {
                        file.update(cx, |this, cx| this.import_json(window, cx))
                            .ok();
                    }),
                )
                .item(
                    PopupMenuItem::new("From cURL").on_click(move |_, window, cx| {
                        curl.update(cx, |this, cx| this.import_curl(window, cx))
                            .ok();
                    }),
                )
            })
    }

    fn import_curl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| ImportForm::new(window, cx));
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (form, this) = (form.clone(), this.clone());
            alert
                .confirm()
                .title("Import from cURL")
                .width(dim::IMPORT_DIALOG_WIDTH)
                .child(form.clone())
                .ok_text("Import")
                .on_ok(move |_, window, cx| {
                    let Some(request) = form.update(cx, |form, cx| form.parse(cx)) else {
                        return false;
                    };
                    let notes = request.notes.join("\n");
                    let name = request.suggested_name();
                    let endpoint = request.into_endpoint(CoreEndpointId(0), name);
                    this.update(cx, |this, cx| {
                        let saved = this
                            .update_state(window, cx, |state| state.import(vec![endpoint]))
                            .is_some();
                        if saved && !notes.is_empty() {
                            window.push_notification(
                                Notification::warning(notes).title("Imported with changes"),
                                cx,
                            );
                        }
                        saved
                    })
                    .unwrap_or(false)
                })
        });
    }

    /// Asks for a JSON file and adds its endpoints to the list.
    fn import_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match paths.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else {
                return;
            };
            let parsed = std::fs::read_to_string(&path)
                .map_err(anyhow::Error::from)
                .and_then(|text| transfer::from_json(&text))
                .with_context(|| format!("importing {}", path.display()));
            this.update_in(cx, |this, window, cx| match parsed {
                Ok(endpoints) => {
                    if let Some(count) =
                        this.update_state(window, cx, |state| state.import(endpoints))
                    {
                        let noun = if count == 1 { "endpoint" } else { "endpoints" };
                        Self::notify(window, cx, Ok(format!("Imported {count} {noun}.")));
                    }
                }
                Err(err) => Self::notify(window, cx, Err(err)),
            })
            .ok();
        })
        .detach();
    }

    /// Writes every endpoint to a JSON file the user picks.
    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let exported = self
            .state
            .update(cx, |state, _| state.export_all())
            .and_then(|endpoints| Ok((endpoints.len(), transfer::to_json(&endpoints)?)));
        let (count, text) = match exported {
            Ok(exported) => exported,
            Err(err) => return Self::notify(window, cx, Err(err.context("exporting endpoints"))),
        };
        let dir = directories::UserDirs::new()
            .map(|dirs| dirs.document_dir().unwrap_or(dirs.home_dir()).to_path_buf())
            .unwrap_or_default();
        let path = cx.prompt_for_new_path(&dir, Some(transfer::DEFAULT_FILE_NAME));
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let result = std::fs::write(&path, text)
                .with_context(|| format!("writing {}", path.display()))
                .map(|()| {
                    let noun = if count == 1 { "endpoint" } else { "endpoints" };
                    format!("Exported {count} {noun} to {}.", path.display())
                });
            cx.update(|window, cx| Self::notify(window, cx, result))
                .ok();
        })
        .detach();
    }

    fn on_send(&mut self, _: &SendRequest, _: &mut Window, cx: &mut Context<Self>) {
        self.send(cx);
    }

    fn on_cancel_run(&mut self, _: &CancelRun, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.state.read(cx).selected() {
            self.response.update(cx, |response, _| response.cancel(id));
        }
    }

    /// Saves the draft and sends it with its run settings.
    fn send(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.state.read(cx).draft().cloned() else {
            return;
        };
        self.state.update(cx, |state, cx| state.flush_or_report(cx));
        self.response
            .update(cx, |response, cx| response.send(&draft, cx));
    }

    fn start_rename(&mut self, id: EndpointId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.state.read(cx).endpoint(id).map(|e| e.name.clone()) else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.finish_rename(true, window, cx);
                }
            });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.rename = Some(Rename {
            id,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn finish_rename(&mut self, commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        if commit {
            let name = rename.input.read(cx).value();
            self.update_state(window, cx, |state| state.rename(rename.id, &name));
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn confirm_delete(&mut self, id: EndpointId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.state.read(cx).endpoint(id).map(|e| e.name.clone()) else {
            return;
        };
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            alert
                .confirm()
                .title("Delete endpoint?")
                .description(format!(
                    "\"{name}\" and its fields and headers will be deleted. This cannot be undone."
                ))
                .ok_text("Delete")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    this.update(cx, |this, cx| {
                        this.update_state(window, cx, |state| state.delete(id));
                        this.response
                            .update(cx, |response, cx| response.forget(id, cx));
                    })
                    .ok();
                    true
                })
        });
    }

    fn header(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme_icon, theme_label) = match self.prefs.theme {
            ThemeChoice::Dark => ("icons/sun.svg", "Switch to light theme"),
            ThemeChoice::Light => ("icons/moon.svg", "Switch to dark theme"),
        };
        TitleBar::new().child(
            h_flex()
                .w_full()
                .h_full()
                .pr(spacing::MD)
                .gap(spacing::LG)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(spacing::MD)
                        .items_center()
                        .child(
                            div()
                                .size(dim::LOGO)
                                .rounded_full()
                                .bg(t.brand)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::default()
                                        .path("icons/send.svg")
                                        .size(dim::ICON_SM)
                                        .text_color(t.text_on_accent),
                                ),
                        )
                        .child(
                            div()
                                .text_size(font_size::MD)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text)
                                .child("fakeman"),
                        )
                        .child(
                            h_flex()
                                .gap(spacing::XS)
                                .items_center()
                                .px(spacing::MD)
                                .text_size(font_size::BASE)
                                .text_color(t.text_muted)
                                .child(WORKSPACE)
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(dim::ICON_SM)
                                        .text_color(t.text_subtle),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .w(dim::SEARCH_WIDTH)
                        .h(dim::CONTROL_HEIGHT)
                        .px(spacing::MD)
                        .gap(spacing::SM)
                        .items_center()
                        .rounded(corner::SM)
                        .bg(t.bg_raised)
                        .border_1()
                        .border_color(t.border)
                        .text_size(font_size::BASE)
                        .text_color(t.text_subtle)
                        .child(Icon::new(IconName::Search).size(dim::ICON_SM))
                        .child("Search fakeman"),
                )
                .child(
                    h_flex()
                        .gap(spacing::LG)
                        .items_center()
                        .text_color(t.text_muted)
                        .child(
                            div()
                                .id("toggle-theme")
                                .cursor_pointer()
                                .hover(|s| s.text_color(t.text))
                                .tooltip(move |window, cx| {
                                    Tooltip::new(theme_label).build(window, cx)
                                })
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.toggle_theme(window, cx)
                                    }),
                                )
                                .child(Icon::default().path(theme_icon).size(dim::ICON_MD)),
                        ),
                ),
        )
    }

    fn sidebar_switcher(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |view: SidebarView, icon: &'static str, label: &'static str| {
            let active = self.sidebar_view == view;
            div()
                .id(label)
                .size(dim::CONTROL_HEIGHT)
                .flex()
                .items_center()
                .justify_center()
                .rounded(corner::SM)
                .cursor_pointer()
                .text_color(if active { t.text } else { t.text_muted })
                .map(|this| {
                    if active {
                        this.bg(t.bg_selected)
                    } else {
                        this.hover(|s| s.bg(t.bg_hover))
                    }
                })
                .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sidebar_view = view;
                    cx.notify();
                }))
                .child(Icon::default().path(icon).size(dim::ICON_MD))
        };

        h_flex()
            .h(dim::BAR_HEIGHT)
            .flex_none()
            .px(spacing::MD)
            .gap(spacing::XS)
            .items_center()
            .border_b_1()
            .border_color(t.border)
            .child(item(
                SidebarView::Collections,
                "icons/box.svg",
                "Collections",
            ))
            .child(item(SidebarView::History, "icons/clock.svg", "History"))
    }

    fn history(&self, t: &Tokens) -> impl IntoElement {
        v_flex().py(spacing::XS).child(
            div()
                .h(dim::TREE_ROW_HEIGHT)
                .px(spacing::LG)
                .flex()
                .items_center()
                .text_size(font_size::SM)
                .text_color(t.text_subtle)
                .child("Sent requests will show up here."),
        )
    }

    fn method_tag(t: &Tokens, method: Method) -> impl IntoElement {
        div()
            .w(dim::METHOD_TAG_WIDTH)
            .flex_none()
            .text_size(font_size::XS)
            .font_weight(FontWeight::BOLD)
            .text_color(t.method(method))
            .child(method_label(method))
    }

    fn endpoint_list(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let query = self.search.read(cx).value();
        let selected = state.selected();
        let this = cx.entity().downgrade();
        let rows: Vec<_> = state
            .filtered(&query)
            .into_iter()
            .map(|endpoint| {
                let id = endpoint.id;
                let active = selected == Some(id);
                let label = match &self.rename {
                    Some(rename) if rename.id == id => div()
                        .flex_1()
                        .on_action(cx.listener(|this, _: &Escape, window, cx| {
                            this.finish_rename(false, window, cx)
                        }))
                        .child(Input::new(&rename.input).h(dim::CONTROL_HEIGHT))
                        .into_any_element(),
                    _ => div()
                        .truncate()
                        .child(endpoint.name.clone())
                        .into_any_element(),
                };
                let this = this.clone();
                h_flex()
                    .id(("endpoint", id as u64))
                    .h(dim::TREE_ROW_HEIGHT)
                    .px(spacing::MD)
                    .gap(spacing::SM)
                    .items_center()
                    .cursor_pointer()
                    .text_size(font_size::BASE)
                    .text_color(if active { t.text } else { t.text_muted })
                    .when(active, |this| this.bg(t.bg_selected))
                    .when(!active, |this| this.hover(|s| s.bg(t.bg_hover)))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.select(id, window, cx);
                        if event.click_count() >= 2 {
                            this.start_rename(id, window, cx);
                        }
                    }))
                    .child(Self::method_tag(
                        t,
                        Method::from_name(&endpoint.method).unwrap_or_default(),
                    ))
                    .child(label)
                    .context_menu(move |menu, _, _| {
                        let action = |label: &'static str,
                                      run: fn(
                            &mut FakemanWindow,
                            EndpointId,
                            &mut Window,
                            &mut Context<FakemanWindow>,
                        )| {
                            let this = this.clone();
                            PopupMenuItem::new(label).on_click(move |_, window, cx| {
                                this.update(cx, |this, cx| run(this, id, window, cx)).ok();
                            })
                        };
                        menu.item(action("Rename", Self::start_rename))
                            .item(action("Duplicate", Self::duplicate))
                            .separator()
                            .item(action("Delete", Self::confirm_delete))
                    })
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty();
        let empty_hint = if state.endpoints().is_empty() {
            "No endpoints yet. Click New to create one."
        } else {
            "No endpoints match your search."
        };

        v_flex()
            .id("endpoint-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py(spacing::XS)
            .children(rows)
            .when(empty, |this| {
                this.child(
                    div()
                        .px(spacing::LG)
                        .py(spacing::MD)
                        .text_size(font_size::SM)
                        .text_color(t.text_subtle)
                        .child(empty_hint),
                )
            })
    }

    fn sidebar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.sidebar_view {
            SidebarView::Collections => self.endpoint_list(t, cx).into_any_element(),
            SidebarView::History => self.history(t).into_any_element(),
        };

        v_flex()
            .size_full()
            .bg(t.bg_sidebar)
            .child(self.sidebar_switcher(t, cx))
            .child(
                h_flex()
                    .h(dim::BAR_HEIGHT)
                    .px(spacing::LG)
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .text_size(font_size::BASE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(WORKSPACE),
                    )
                    .child(
                        h_flex()
                            .gap(spacing::XS)
                            .child(Self::small_button(t, "New").on_click(
                                cx.listener(|this, _, window, cx| this.create(window, cx)),
                            ))
                            .child(Self::import_menu(t, cx))
                            .child(Self::small_button(t, "Export").on_click(
                                cx.listener(|this, _, window, cx| this.export(window, cx)),
                            )),
                    ),
            )
            .child(
                h_flex()
                    .h(dim::BAR_HEIGHT)
                    .px(spacing::MD)
                    .gap(spacing::SM)
                    .items_center()
                    .text_color(t.text_muted)
                    .child(
                        div()
                            .id("new-endpoint")
                            .cursor_pointer()
                            .hover(|s| s.text_color(t.text))
                            .tooltip(|window, cx| Tooltip::new("New endpoint").build(window, cx))
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))
                            .child(Icon::new(IconName::Plus).size(dim::ICON_MD)),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .h(dim::CONTROL_HEIGHT)
                            .pl(spacing::MD)
                            .gap(spacing::XS)
                            .items_center()
                            .rounded(corner::SM)
                            .border_1()
                            .border_color(t.border)
                            .text_size(font_size::SM)
                            .text_color(t.text_subtle)
                            .child(Icon::new(IconName::Search).size(dim::ICON_SM))
                            .child(
                                div().flex_1().child(
                                    Input::new(&self.search).appearance(false).cleanable(true),
                                ),
                            ),
                    ),
            )
            .child(content)
    }

    fn small_button(t: &Tokens, label: &'static str) -> Stateful<Div> {
        div()
            .id(label)
            .px(spacing::MD)
            .py(spacing::XXS)
            .rounded(corner::SM)
            .border_1()
            .border_color(t.border_strong)
            .cursor_pointer()
            .text_size(font_size::SM)
            .text_color(t.text)
            .hover(|s| s.bg(t.bg_hover))
            .child(label)
    }

    fn tab_strip(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let selected = state.selected();
        let tabs: Vec<_> = state
            .open_tabs()
            .iter()
            .filter_map(|&id| state.endpoint(id))
            .map(|endpoint| {
                let id = endpoint.id;
                let active = selected == Some(id);
                h_flex()
                    .id(("tab", id as u64))
                    .h_full()
                    .max_w(dim::TAB_MAX_WIDTH)
                    .px(spacing::LG)
                    .gap(spacing::SM)
                    .items_center()
                    .relative()
                    .border_r_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .text_size(font_size::BASE)
                    .map(|this| {
                        if active {
                            this.bg(t.bg_app).text_color(t.text).child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .h(dim::ACCENT_LINE)
                                    .bg(t.brand),
                            )
                        } else {
                            this.text_color(t.text_muted).hover(|s| s.bg(t.bg_hover))
                        }
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.select(id, window, cx)))
                    // Middle-click closes any tab, like in a browser.
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(move |this, _: &MouseUpEvent, window, cx| {
                            cx.stop_propagation();
                            this.update_state(window, cx, |state| state.close_tab(id));
                        }),
                    )
                    .child({
                        let method = Method::from_name(&endpoint.method).unwrap_or_default();
                        div()
                            .text_size(font_size::XS)
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.method(method))
                            .child(method_label(method))
                    })
                    .child(div().truncate().child(endpoint.name.clone()))
                    .child(
                        div()
                            .id(("close-tab", id as u64))
                            .w(dim::ICON_SM)
                            .flex()
                            .justify_center()
                            .when(active, |this| {
                                this.on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.update_state(window, cx, |state| state.close_tab(id));
                                }))
                                .child(
                                    Icon::new(IconName::Close)
                                        .size(dim::ICON_SM)
                                        .text_color(t.text_subtle),
                                )
                            }),
                    )
            })
            .collect();

        h_flex()
            .h(dim::BAR_HEIGHT)
            .flex_none()
            .bg(t.bg_header)
            .border_b_1()
            .border_color(t.border)
            .children(tabs)
            .child(
                div()
                    .id("new-tab")
                    .px(spacing::LG)
                    .cursor_pointer()
                    .text_color(t.text_muted)
                    .hover(|s| s.text_color(t.text))
                    .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))
                    .child(Icon::new(IconName::Plus).size(dim::ICON_MD)),
            )
            .child(div().flex_1())
            .child(
                h_flex()
                    .h_full()
                    .px(spacing::LG)
                    .gap(spacing::SM)
                    .items_center()
                    .border_l_1()
                    .border_color(t.border)
                    .text_size(font_size::BASE)
                    .text_color(t.text_muted)
                    .child("No environment")
                    .child(Icon::new(IconName::ChevronDown).size(dim::ICON_SM)),
            )
    }

    fn request_header(
        &self,
        t: &Tokens,
        draft: &Endpoint,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let crumbs = h_flex()
            .gap(spacing::SM)
            .items_center()
            .text_size(font_size::BASE)
            .text_color(t.text_muted)
            .child(
                div()
                    .px(spacing::XS)
                    .rounded(corner::SM)
                    .border_1()
                    .border_color(t.border_strong)
                    .text_size(font_size::XS)
                    .font_weight(FontWeight::BOLD)
                    .child("HTTP"),
            )
            .child(WORKSPACE)
            .child("/")
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(draft.name.clone()),
            );

        h_flex()
            .h(dim::BAR_HEIGHT)
            .flex_none()
            .px(spacing::XL)
            .items_center()
            .justify_between()
            .child(crumbs)
            .child(
                h_flex()
                    .gap(spacing::SM)
                    .items_center()
                    .child(
                        Self::small_button(t, "Save").on_click(cx.listener(|this, _, _, cx| {
                            this.state.update(cx, |state, cx| state.flush_or_report(cx));
                        })),
                    )
                    .child(Self::small_button(t, "Share")),
            )
    }

    /// The method button at the start of the request line, with a menu of every method.
    fn method_picker(
        &self,
        t: &Tokens,
        current: Method,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let this = cx.entity().downgrade();
        // The dropdown wraps the button in a popover element of its own, so `h_full` would
        // resolve against that wrapper rather than the request line. The button gets the
        // line's inner height (inside its 1px borders) instead, and a custom size, since the
        // named sizes set a fixed height of their own.
        Button::new("method")
            .ghost()
            .with_size(Size::Size(px(0.)))
            .rounded(ButtonRounded::None)
            .w(dim::METHOD_SELECT_WIDTH)
            .h(dim::REQUEST_LINE_HEIGHT - px(2.))
            .accessibility_label("HTTP method")
            .child(
                h_flex()
                    .w_full()
                    .px(spacing::SM)
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(font_size::BASE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.method(current))
                            .child(current.as_str()),
                    )
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(dim::ICON_SM)
                            .text_color(t.text_subtle),
                    ),
            )
            .dropdown_menu(move |mut menu, _, _| {
                for method in Method::ALL {
                    let this = this.clone();
                    menu = menu.item(
                        PopupMenuItem::new(method.as_str())
                            .checked(method == current)
                            .on_click(move |_, _, cx| {
                                this.update(cx, |this, cx| this.set_method(method, cx)).ok();
                            }),
                    );
                }
                menu
            })
    }

    fn set_method(&mut self, method: Method, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            state.set_method(method);
            state.schedule_save(cx);
            cx.notify();
        });
    }

    fn request_line(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let method = state.draft().map(|draft| draft.method).unwrap_or_default();
        let running = state
            .selected()
            .is_some_and(|id| self.response.read(cx).is_running(id));
        h_flex()
            .flex_none()
            .px(spacing::XL)
            .gap(spacing::MD)
            .items_center()
            .child(
                h_flex()
                    .flex_1()
                    .h(dim::REQUEST_LINE_HEIGHT)
                    .items_center()
                    .rounded(corner::MD)
                    .border_1()
                    .border_color(t.border_strong)
                    .child(
                        h_flex()
                            .w(dim::METHOD_SELECT_WIDTH)
                            .h_full()
                            .flex_none()
                            .items_center()
                            .border_r_1()
                            .border_color(t.border_strong)
                            .child(self.method_picker(t, method, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .px(spacing::XS)
                            .child(Input::new(&self.url).appearance(false)),
                    ),
            )
            .child(if running {
                h_flex()
                    .id("cancel")
                    .w(dim::SEND_WIDTH)
                    .h(dim::REQUEST_LINE_HEIGHT)
                    .justify_center()
                    .rounded(corner::MD)
                    .border_1()
                    .border_color(t.border_strong)
                    .bg(t.bg_raised)
                    .hover(|s| s.bg(t.bg_hover))
                    .cursor_pointer()
                    .text_size(font_size::MD)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .tooltip(|window, cx| Tooltip::new("Cancel run (Esc)").build(window, cx))
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.on_cancel_run(&CancelRun, window, cx)
                        }),
                    )
                    .child("Cancel")
            } else {
                h_flex()
                    .id("send")
                    .w(dim::SEND_WIDTH)
                    .h(dim::REQUEST_LINE_HEIGHT)
                    .justify_center()
                    .rounded(corner::MD)
                    .bg(t.send)
                    .hover(|s| s.bg(t.send_hover))
                    .cursor_pointer()
                    .text_size(font_size::MD)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_on_accent)
                    .tooltip(|window, cx| Tooltip::new(SEND_TOOLTIP).build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.send(cx)))
                    .child("Send")
            })
    }

    fn request_tabs(
        &self,
        t: &Tokens,
        draft: &Endpoint,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab = |tab: RequestTab, label: &'static str, count: Option<usize>| {
            let active = self.request_tab == tab;
            h_flex()
                .id(label)
                .h_full()
                .gap(spacing::XS)
                .items_center()
                .border_b_2()
                .border_color(if active { t.brand } else { t.bg_app })
                .cursor_pointer()
                .text_size(font_size::BASE)
                .text_color(if active { t.text } else { t.text_muted })
                .when(!active, |this| this.hover(|s| s.text_color(t.text)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.request_tab = tab;
                    if let Some(editor) = &this.editor {
                        editor.update(cx, |editor, cx| editor.show(tab, cx));
                    }
                    cx.notify();
                }))
                .child(label)
                .when_some(count, |this, count| {
                    this.child(
                        div()
                            .text_size(font_size::XS)
                            .text_color(t.success)
                            .child(count.to_string()),
                    )
                })
        };
        let enabled_fields = draft.fields.iter().filter(|f| f.enabled).count();
        let enabled_params = draft.query.iter().filter(|f| f.enabled).count();

        h_flex()
            .h(dim::BAR_HEIGHT)
            .flex_none()
            .px(spacing::XL)
            .gap(spacing::XL)
            .border_b_1()
            .border_color(t.border)
            .child(tab(RequestTab::Params, "Params", Some(enabled_params)))
            .child(tab(RequestTab::Body, "Body", Some(enabled_fields)))
            .child(tab(
                RequestTab::Headers,
                "Headers",
                Some(draft.headers.len()),
            ))
            .child(tab(RequestTab::Run, "Run", None))
    }

    fn no_endpoint(t: &Tokens) -> impl IntoElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(spacing::MD)
            .text_color(t.text_subtle)
            .child(
                Icon::default()
                    .path("icons/box.svg")
                    .size(dim::ICON_EMPTY_STATE),
            )
            .child(
                div()
                    .text_size(font_size::BASE)
                    .child("Open an endpoint from the sidebar, or create one with New"),
            )
    }

    fn workbench(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let draft = self.state.read(cx).draft().cloned();
        let tab_strip = self.tab_strip(t, cx).into_any_element();
        let Some(draft) = draft else {
            return v_flex()
                .size_full()
                .bg(t.bg_app)
                .child(tab_strip)
                .child(div().flex_1().min_h_0().child(Self::no_endpoint(t)));
        };
        let editor = v_flex()
            .size_full()
            .bg(t.bg_app)
            .child(self.request_header(t, &draft, cx))
            .child(self.request_line(t, cx))
            .child(div().h(spacing::MD).flex_none())
            .child(self.request_tabs(t, &draft, cx))
            .child(
                div()
                    .id("request-editor")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(spacing::XL)
                    .children(self.editor.iter().cloned()),
            );

        v_flex().size_full().bg(t.bg_app).child(tab_strip).child(
            div().flex_1().min_h_0().child(
                v_resizable("request-response")
                    .on_resize(self.remember_size(
                        |prefs, sizes| {
                            prefs.response_height = sizes.get(1).copied();
                        },
                        cx,
                    ))
                    .child(resizable_panel().child(editor))
                    .child(
                        resizable_panel()
                            .size(Prefs::panel_size(
                                self.prefs.response_height,
                                dim::RESPONSE_HEIGHT,
                            ))
                            .size_range(dim::RESPONSE_MIN..px(2000.))
                            .child(self.response.clone()),
                    ),
            ),
        )
    }

    /// An `on_resize` handler that stores a split size in the preferences;
    /// they are written when the window closes.
    fn remember_size(
        &self,
        store: fn(&mut Prefs, &[f32]),
        cx: &mut Context<Self>,
    ) -> impl Fn(&Entity<ResizableState>, &mut Window, &mut App) + 'static {
        let this = cx.entity().downgrade();
        move |state, _, cx| {
            let sizes: Vec<f32> = state
                .read(cx)
                .sizes()
                .iter()
                .map(|s| f32::from(*s))
                .collect();
            this.update(cx, |this, _| store(&mut this.prefs, &sizes))
                .ok();
        }
    }

    fn status_bar(&self, t: &Tokens) -> impl IntoElement {
        h_flex()
            .h(dim::STATUS_BAR_HEIGHT)
            .flex_none()
            .px(spacing::LG)
            .items_center()
            .justify_between()
            .bg(t.bg_header)
            .border_t_1()
            .border_color(t.border)
            .text_size(font_size::XS)
            .text_color(t.text_muted)
            .child(
                h_flex()
                    .gap(spacing::LG)
                    .items_center()
                    .child(Icon::new(IconName::PanelLeft).size(dim::ICON_SM))
                    .child(
                        h_flex()
                            .gap(spacing::XS)
                            .items_center()
                            .child(div().size(spacing::SM).rounded_full().bg(t.success))
                            .child("Online"),
                    )
                    .child(
                        h_flex()
                            .gap(spacing::XS)
                            .items_center()
                            .child(Icon::new(IconName::SquareTerminal).size(dim::ICON_SM))
                            .child("Console"),
                    ),
            )
            .child(concat!("fakeman ", env!("CARGO_PKG_VERSION")))
    }
}

impl Render for FakemanWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.tokens();
        v_flex()
            .key_context("Fakeman")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_new_endpoint))
            .on_action(cx.listener(Self::on_duplicate_endpoint))
            .on_action(cx.listener(Self::on_send))
            .on_action(cx.listener(Self::on_cancel_run))
            .on_action(cx.listener(Self::on_save))
            .size_full()
            .bg(t.bg_app)
            .text_color(t.text)
            .child(self.header(&t, cx))
            .child(
                h_flex().flex_1().min_h_0().child(
                    div().flex_1().min_w_0().h_full().child(
                        h_resizable("sidebar-workbench")
                            .on_resize(self.remember_size(
                                |prefs, sizes| {
                                    prefs.sidebar_width = sizes.first().copied();
                                },
                                cx,
                            ))
                            .child(
                                resizable_panel()
                                    .size(Prefs::panel_size(
                                        self.prefs.sidebar_width,
                                        dim::SIDEBAR_WIDTH,
                                    ))
                                    .size_range(dim::SIDEBAR_MIN..dim::SIDEBAR_MAX)
                                    .fixed()
                                    .child(self.sidebar(&t, cx)),
                            )
                            .child(resizable_panel().child(self.workbench(&t, cx))),
                    ),
                ),
            )
            .child(self.status_bar(&t))
    }
}

fn tokens_for(theme: ThemeChoice) -> Tokens {
    match theme {
        ThemeChoice::Dark => Tokens::postman_dark(),
        ThemeChoice::Light => Tokens::postman_light(),
    }
}

/// The database file: `FAKEMAN_DB` when set, for trying fakeman out without touching the
/// real data, otherwise `fakeman.db` in the OS data directory.
fn db_path() -> anyhow::Result<PathBuf> {
    match std::env::var_os("FAKEMAN_DB") {
        Some(path) if !path.is_empty() => Ok(PathBuf::from(path)),
        _ => Ok(fakeman_store::default_db_path()?),
    }
}

/// Opens the database at `path`, creating its folder. If that fails, the app
/// runs on an empty in-memory database and says so, rather than not starting.
fn open_store(path: anyhow::Result<PathBuf>) -> (Store, Option<String>) {
    let opened = path.and_then(|path| {
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        Store::open(&path).with_context(|| format!("opening {}", path.display()))
    });
    match opened {
        Ok(store) => (store, None),
        Err(err) => (
            Store::open_in_memory().expect("an in-memory database always opens"),
            Some(format!("{err:#}. Changes will not be saved.")),
        ),
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(FakemanAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            let db_path = db_path();
            let prefs_path = db_path.as_deref().ok().map(Prefs::path_next_to);
            let prefs = prefs_path.as_deref().map(Prefs::load).unwrap_or_default();
            tokens_for(prefs.theme).install(cx);
            let (new, duplicate, send, save) = if cfg!(target_os = "macos") {
                ("cmd-n", "cmd-d", "cmd-enter", "cmd-s")
            } else {
                ("ctrl-n", "ctrl-d", "ctrl-enter", "ctrl-s")
            };
            cx.bind_keys([
                KeyBinding::new(new, NewEndpoint, Some("Fakeman")),
                KeyBinding::new(duplicate, DuplicateEndpoint, Some("Fakeman")),
                KeyBinding::new(send, SendRequest, Some("Fakeman")),
                KeyBinding::new("escape", CancelRun, Some("Fakeman")),
                KeyBinding::new(save, SaveEndpoint, Some("Fakeman")),
            ]);

            let (store, mut startup_error) = open_store(db_path);
            let state = match AppState::load(store) {
                Ok(state) => state,
                Err(err) => {
                    startup_error = Some(format!("{err:#}"));
                    AppState::load(
                        Store::open_in_memory().expect("an in-memory database always opens"),
                    )
                    .expect("an empty database always loads")
                }
            };
            let state = cx.new(|_| state);

            let mut options = TitleBar::window_options();
            if let Some(titlebar) = options.titlebar.as_mut() {
                titlebar.title = Some("fakeman".into());
            }
            let displays: Vec<_> = cx.displays().iter().map(|d| d.bounds()).collect();
            options.window_bounds = Some(
                prefs
                    .window
                    .and_then(|saved| saved.to_window_bounds(&displays))
                    .unwrap_or_else(|| WindowBounds::centered(size(px(1280.), px(800.)), cx)),
            );

            gpui_kit::open_window(options, cx, move |window, cx| {
                if let Some(message) = startup_error.take() {
                    window.push_notification(Notification::error(message).title("Database"), cx);
                }
                cx.new(|cx| {
                    FakemanWindow::new(state.clone(), prefs.clone(), prefs_path.clone(), window, cx)
                })
            })
            .expect("failed to open the fakeman window");
        });
}
