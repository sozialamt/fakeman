//! The "Import from cURL" dialog: a paste box that parses a cURL command and
//! shows why it could not be imported.

use fakeman_core::{CurlRequest, parse_curl};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{ActiveTokens as _, dim, font_size, spacing};

const PLACEHOLDER: &str = "curl 'https://api.example.com/users' \\\n  -H 'content-type: application/json' \\\n  --data-raw '{\"firstname\":\"Lena\"}'";

pub struct ImportForm {
    input: Entity<TextareaState>,
    error: Option<String>,
    _subscription: Subscription,
}

impl ImportForm {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).placeholder(PLACEHOLDER));
        let subscription = cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && this.error.take().is_some() {
                cx.notify();
            }
        });
        Self {
            input,
            error: None,
            _subscription: subscription,
        }
    }

    /// Parses the pasted command, or keeps the dialog open with the reason.
    pub fn parse(&mut self, cx: &mut Context<Self>) -> Option<CurlRequest> {
        let result = parse_curl(&self.input.read(cx).value());
        self.error = result.as_ref().err().map(ToString::to_string);
        cx.notify();
        result.ok()
    }
}

impl Render for ImportForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.tokens();
        v_flex()
            .gap(spacing::MD)
            .child(
                div()
                    .text_size(font_size::SM)
                    .text_color(t.text_muted)
                    .child(
                        "In your browser's dev tools, right-click a request in the Network tab and \
                         choose Copy as cURL (bash or cmd), then paste it here. Body values become \
                         fixed-value fields you can switch to fake generators.",
                    ),
            )
            .child(Textarea::new(&self.input).h(dim::IMPORT_INPUT_HEIGHT))
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    div()
                        .text_size(font_size::SM)
                        .text_color(t.brand)
                        .child(error),
                )
            })
    }
}
