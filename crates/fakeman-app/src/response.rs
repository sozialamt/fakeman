//! Sending: runs an endpoint with the core [`Runner`] and shows the response
//! panel, either one response or, for a batch, a progress bar, a summary and
//! a run log whose rows open each request's payload and response.

use std::collections::HashMap;
use std::time::Duration;

use fakeman_core::{
    CancellationToken, Endpoint, ErrorKind, Outcome, Payload, RequestError, RunEvent, RunEvents,
    RunRequest, RunSummary, Runner,
};
use fakeman_store::EndpointId;
use gpui_kit::component::{
    Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    progress::Progress,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::json_view::Highlighted;
use crate::state::AppState;
use crate::theme::{ActiveTokens as _, Tokens, corner, dim, font_size, spacing};

/// Response text beyond this many bytes is cut off in the panel so that a
/// large body does not stall rendering. Copy still copies what is shown.
const MAX_SHOWN_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DetailTab {
    Body,
    Headers,
    Payload,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunStatus {
    Running,
    Finished(RunSummary),
    Cancelled,
    /// The runner refused the request before sending anything.
    Rejected(String),
}

/// One finished request of a run, with its texts prepared for display.
pub struct RunRow {
    pub index: u32,
    pub outcome: Outcome,
    /// The response body, formatted and coloured when it is JSON.
    pub body: Option<Highlighted>,
    /// The request line, then the body that was sent, formatted and coloured when it is JSON.
    pub payload: Option<Highlighted>,
    /// The sent body on one line for the run log, or the URL when there was no body.
    pub payload_line: SharedString,
}

impl RunRow {
    fn new(index: u32, payload: Option<Payload>, outcome: Outcome) -> Self {
        let body = outcome
            .result
            .as_ref()
            .ok()
            .map(|response| display_text(&response.body, response.truncated));
        let payload_line = payload
            .as_ref()
            .map(|payload| match &payload.body {
                Some(body) => body.encoded.replace(['\r', '\n'], " "),
                None => payload.url.clone(),
            })
            .unwrap_or_default();
        let payload = payload.map(|payload| {
            let body = payload
                .body
                .as_ref()
                .map_or(b"".as_slice(), |body| body.encoded.as_bytes());
            display_text(body, false).with_heading(&format!(
                "{} {}",
                payload.method.as_str(),
                payload.url
            ))
        });
        Self {
            index,
            body,
            payload,
            payload_line: payload_line.into(),
            outcome,
        }
    }
}

/// The progress and results of the latest run of one endpoint.
pub struct RunRecord {
    pub total: u32,
    pub rows: Vec<RunRow>,
    pub status: RunStatus,
    /// The run log row shown in detail; `None` follows the latest row.
    selected: Option<usize>,
    cancel: CancellationToken,
    _task: Option<Task<()>>,
}

impl RunRecord {
    fn new(total: u32, status: RunStatus) -> Self {
        Self {
            total,
            rows: Vec::new(),
            status,
            selected: None,
            cancel: CancellationToken::new(),
            _task: None,
        }
    }

    pub fn is_running(&self) -> bool {
        self.status == RunStatus::Running
    }

    pub fn apply(&mut self, event: RunEvent) {
        match event {
            RunEvent::Started { total } => self.total = total,
            RunEvent::RequestFinished {
                index,
                payload,
                outcome,
            } => self.rows.push(RunRow::new(index, payload, outcome)),
            RunEvent::Finished { summary } => self.status = RunStatus::Finished(summary),
            RunEvent::Cancelled => self.status = RunStatus::Cancelled,
        }
    }

    /// The event channel closed. A run that has not reported its end was
    /// stopped from outside, so it counts as cancelled.
    fn closed(&mut self) {
        if self.is_running() {
            self.status = RunStatus::Cancelled;
        }
    }

    pub fn shown_row(&self) -> Option<&RunRow> {
        self.selected
            .and_then(|ix| self.rows.get(ix))
            .or(self.rows.last())
    }

    fn succeeded(&self) -> usize {
        self.rows.iter().filter(|r| r.outcome.is_success()).count()
    }
}

impl Drop for RunRecord {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub struct ResponsePanel {
    state: Entity<AppState>,
    runner: Result<Runner, String>,
    records: HashMap<EndpointId, RunRecord>,
    tab: DetailTab,
    _subscription: Subscription,
}

impl ResponsePanel {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        Self {
            _subscription: cx.observe(&state, |_, _, cx| cx.notify()),
            state,
            runner: Runner::new().map_err(|err| err.to_string()),
            records: HashMap::new(),
            tab: DetailTab::Body,
        }
    }

    pub fn is_running(&self, id: EndpointId) -> bool {
        self.records.get(&id).is_some_and(RunRecord::is_running)
    }

    /// Starts a run of `endpoint` unless one is already active. A request
    /// the runner refuses is shown in the panel instead.
    pub fn send(&mut self, endpoint: &Endpoint, cx: &mut Context<Self>) {
        let id = endpoint.id.0;
        if self.is_running(id) {
            return;
        }
        let request = RunRequest::from(endpoint);
        let total = request.run.count;
        let mut record = RunRecord::new(total, RunStatus::Running);
        let started = self
            .runner
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|runner| {
                runner
                    .run(request, record.cancel.clone())
                    .map_err(|err| err.to_string())
            });
        match started {
            Ok(events) => record._task = Some(Self::receive(id, events, cx)),
            Err(message) => record.status = RunStatus::Rejected(message),
        }
        self.records.insert(id, record);
        cx.notify();
    }

    fn receive(id: EndpointId, mut events: RunEvents, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let applied = this.update(cx, |this, cx| {
                    if let Some(record) = this.records.get_mut(&id) {
                        record.apply(event);
                        cx.notify();
                    }
                });
                if applied.is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                if let Some(record) = this.records.get_mut(&id) {
                    record.closed();
                    cx.notify();
                }
            })
            .ok();
        })
    }

    pub fn cancel(&mut self, id: EndpointId) {
        if let Some(record) = self.records.get(&id) {
            record.cancel.cancel();
        }
    }

    /// Drops an endpoint's results, cancelling its run.
    pub fn forget(&mut self, id: EndpointId, cx: &mut Context<Self>) {
        if self.records.remove(&id).is_some() {
            cx.notify();
        }
    }

    fn select_row(&mut self, id: EndpointId, ix: usize, cx: &mut Context<Self>) {
        if let Some(record) = self.records.get_mut(&id) {
            record.selected = Some(ix);
            cx.notify();
        }
    }

    fn header(&self, t: &Tokens, row: Option<&RunRow>) -> Div {
        let stat = |label: &'static str, value: Option<(String, Hsla)>| {
            let (value, color) = value.unwrap_or_else(|| ("—".into(), t.text_muted));
            h_flex()
                .gap(spacing::XS)
                .child(div().text_color(t.text_subtle).child(label))
                .child(div().text_color(color).child(value))
        };
        let outcome = row.map(|row| &row.outcome);
        let status = outcome.map(|outcome| match &outcome.result {
            Ok(response) => {
                let text = match response.reason() {
                    Some(reason) => format!("{} {reason}", response.status),
                    None => response.status.to_string(),
                };
                let color = if response.is_success() {
                    t.success
                } else {
                    t.error
                };
                (text, color)
            }
            Err(_) => ("Error".into(), t.error),
        });
        let time = outcome.map(|outcome| (format_duration(outcome.latency), t.text));
        let size = outcome
            .and_then(|outcome| outcome.result.as_ref().ok())
            .map(|response| (format_size(response.size), t.text));

        h_flex()
            .h(dim::BAR_HEIGHT)
            .flex_none()
            .px(spacing::XL)
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(t.border)
            .text_size(font_size::BASE)
            .child(div().text_color(t.text).child("Response"))
            .child(
                h_flex()
                    .gap(spacing::LG)
                    .items_center()
                    .child(stat("Status", status))
                    .child(stat("Time", time))
                    .child(stat("Size", size)),
            )
    }

    fn message(t: &Tokens, icon: impl IntoElement, title: String, detail: Option<String>) -> Div {
        v_flex()
            .flex_1()
            .min_h_0()
            .p(spacing::XL)
            .items_center()
            .justify_center()
            .gap(spacing::MD)
            .text_color(t.text_subtle)
            .child(icon)
            .child(
                div()
                    .text_size(font_size::MD)
                    .text_color(t.text_muted)
                    .child(title),
            )
            .when_some(detail, |this, detail| {
                this.child(
                    div()
                        .max_w(dim::MESSAGE_MAX_WIDTH)
                        .text_size(font_size::SM)
                        .text_center()
                        .child(detail),
                )
            })
    }

    fn icon(path: &'static str, color: Hsla) -> Icon {
        Icon::default()
            .path(path)
            .size(dim::ICON_EMPTY_STATE)
            .text_color(color)
    }

    fn detail(&self, t: &Tokens, row: &RunRow, cx: &Context<Self>) -> Div {
        let response = match &row.outcome.result {
            Ok(response) => response,
            Err(error) => {
                let (title, hint) = describe_error(error);
                return Self::message(
                    t,
                    Self::icon("icons/circle-x.svg", t.error),
                    title.into(),
                    Some(format!("{hint}\n\n{}", error.message)),
                )
                .when_some(row.payload.as_ref(), |this, payload| {
                    this.child(div().w_full().child(Self::text_block(
                        t,
                        "payload-on-error",
                        payload,
                    )))
                });
            }
        };
        let tab = |tab: DetailTab, label: String| {
            let active = self.tab == tab;
            div()
                .id(label.clone())
                .h_full()
                .flex()
                .items_center()
                .border_b_2()
                .border_color(if active { t.brand } else { t.bg_app })
                .cursor_pointer()
                .text_color(if active { t.text } else { t.text_muted })
                .when(!active, |this| this.hover(|s| s.text_color(t.text)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tab = tab;
                    cx.notify();
                }))
                .child(label)
        };
        let shown = match self.tab {
            DetailTab::Body => row.body.clone(),
            DetailTab::Payload => row.payload.clone(),
            DetailTab::Headers => None,
        };
        let content = match self.tab {
            DetailTab::Headers => Self::headers(t, &response.headers).into_any_element(),
            DetailTab::Body | DetailTab::Payload => match shown.as_ref() {
                Some(text) if !text.is_empty() => {
                    Self::text_block(t, "detail-text", text).into_any_element()
                }
                _ => div()
                    .p(spacing::MD)
                    .text_size(font_size::SM)
                    .text_color(t.text_subtle)
                    .child("Empty body")
                    .into_any_element(),
            },
        };

        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                h_flex()
                    .h(dim::BAR_HEIGHT)
                    .flex_none()
                    .px(spacing::XL)
                    .gap(spacing::XL)
                    .items_center()
                    .text_size(font_size::BASE)
                    .child(tab(DetailTab::Body, "Body".into()))
                    .child(tab(
                        DetailTab::Headers,
                        format!("Headers ({})", response.headers.len()),
                    ))
                    .child(tab(DetailTab::Payload, "Sent request".into()))
                    .child(div().flex_1())
                    .when_some(shown.map(|shown| shown.text), |this, text| {
                        this.child(
                            Button::new("copy-response")
                                .small()
                                .ghost()
                                .label("Copy")
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        text.to_string(),
                                    ));
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .id("response-detail")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(spacing::XL)
                    .pb(spacing::MD)
                    .child(content),
            )
    }

    fn text_block(t: &Tokens, id: &'static str, text: &Highlighted) -> Stateful<Div> {
        div()
            .id(id)
            .p(spacing::MD)
            .rounded(corner::SM)
            .bg(t.bg_raised)
            .font_family("monospace")
            .text_size(font_size::SM)
            .text_color(t.text)
            .child(text.element(t))
    }

    fn headers(t: &Tokens, headers: &[(String, String)]) -> Div {
        v_flex()
            .text_size(font_size::SM)
            .children(headers.iter().map(|(name, value)| {
                h_flex()
                    .py(spacing::XS)
                    .gap(spacing::LG)
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .w(dim::HEADER_NAME_WIDTH)
                            .flex_none()
                            .text_color(t.text_muted)
                            .child(name.clone()),
                    )
                    .child(div().flex_1().min_w_0().child(value.clone()))
            }))
    }

    fn batch_summary(t: &Tokens, record: &RunRecord) -> Div {
        let done = record.rows.len();
        let total = record.total.max(1) as usize;
        let failed = done - record.succeeded();
        let mut parts = vec![
            format!("{done} of {} sent", record.total),
            format!("{} succeeded", record.succeeded()),
            format!("{failed} failed"),
        ];
        let state = match &record.status {
            RunStatus::Running => "Running".to_owned(),
            RunStatus::Cancelled => "Cancelled".to_owned(),
            RunStatus::Rejected(_) => "Not sent".to_owned(),
            RunStatus::Finished(summary) => {
                if let Some(average) = summary.average_latency {
                    parts.push(format!("avg {}", format_duration(average)));
                }
                format!("Finished in {}", format_duration(summary.elapsed))
            }
        };
        let color = match record.status {
            RunStatus::Finished(_) => t.success,
            RunStatus::Cancelled => t.error,
            _ => t.send,
        };

        v_flex()
            .flex_none()
            .px(spacing::XL)
            .py(spacing::MD)
            .gap(spacing::SM)
            .child(
                h_flex()
                    .justify_between()
                    .text_size(font_size::SM)
                    .child(div().text_color(t.text_muted).child(parts.join(" · ")))
                    .child(div().text_color(color).child(state)),
            )
            .child(
                Progress::new("run-progress")
                    .xsmall()
                    .color(color)
                    .value(done as f32 * 100. / total as f32)
                    .accessibility_label("Run progress"),
            )
    }

    fn run_log(&self, t: &Tokens, id: EndpointId, record: &RunRecord, cx: &Context<Self>) -> Div {
        let shown = record
            .selected
            .unwrap_or(record.rows.len().saturating_sub(1));
        let cell = |width: Pixels, child: SharedString| div().w(width).flex_none().child(child);
        let rows = record.rows.iter().enumerate().map(|(ix, row)| {
            let (status, color) = match &row.outcome.result {
                Ok(response) if response.is_success() => (response.status.to_string(), t.success),
                Ok(response) => (response.status.to_string(), t.error),
                Err(error) => (describe_error(error).0.to_owned(), t.error),
            };
            let size = row
                .outcome
                .result
                .as_ref()
                .map(|response| format_size(response.size))
                .unwrap_or_default();
            let active = ix == shown;
            h_flex()
                .id(("run-row", ix))
                .h(dim::TREE_ROW_HEIGHT)
                .px(spacing::MD)
                .gap(spacing::MD)
                .items_center()
                .cursor_pointer()
                .when(active, |this| this.bg(t.bg_selected))
                .when(!active, |this| this.hover(|s| s.bg(t.bg_hover)))
                .on_click(cx.listener(move |this, _, _, cx| this.select_row(id, ix, cx)))
                .child(cell(dim::LOG_INDEX, row.index.to_string().into()).text_color(t.text_muted))
                .child(
                    cell(dim::LOG_STATUS, status.into())
                        .text_color(color)
                        .truncate(),
                )
                .child(cell(
                    dim::LOG_NUMBER,
                    format_duration(row.outcome.latency).into(),
                ))
                .child(cell(dim::LOG_NUMBER, size.into()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family("monospace")
                        .text_color(t.text_muted)
                        .child(row.payload_line.clone()),
                )
        });

        v_flex()
            .w(dim::RUN_LOG_WIDTH)
            .flex_none()
            .min_h_0()
            .border_r_1()
            .border_color(t.border)
            .text_size(font_size::SM)
            .child(
                h_flex()
                    .h(dim::TREE_ROW_HEIGHT)
                    .flex_none()
                    .px(spacing::MD)
                    .gap(spacing::MD)
                    .items_center()
                    .border_b_1()
                    .border_color(t.border)
                    .bg(t.bg_raised)
                    .text_color(t.text_muted)
                    .font_weight(FontWeight::MEDIUM)
                    .child(cell(dim::LOG_INDEX, "#".into()))
                    .child(cell(dim::LOG_STATUS, "Status".into()))
                    .child(cell(dim::LOG_NUMBER, "Time".into()))
                    .child(cell(dim::LOG_NUMBER, "Size".into()))
                    .child(div().flex_1().child("Payload")),
            )
            .child(
                v_flex()
                    .id("run-log")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}

impl Render for ResponsePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.tokens();
        let selected = self.state.read(cx).selected();
        let record = selected.and_then(|id| self.records.get(&id).map(|r| (id, r)));
        let panel = v_flex().size_full().bg(t.bg_app);
        let Some((id, record)) = record else {
            return panel.child(self.header(&t, None)).child(Self::message(
                &t,
                Self::icon("icons/send.svg", t.text_subtle),
                "Click Send to get a response".into(),
                None,
            ));
        };
        let row = record.shown_row();
        let panel = panel.child(self.header(&t, row));

        if let RunStatus::Rejected(message) = &record.status {
            return panel.child(Self::message(
                &t,
                Self::icon("icons/circle-alert.svg", t.error),
                "Request not sent".into(),
                Some(message.clone()),
            ));
        }
        if record.total > 1 {
            return panel.child(Self::batch_summary(&t, record)).child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .border_t_1()
                    .border_color(t.border)
                    .child(self.run_log(&t, id, record, cx))
                    .when_some(row, |this, row| this.child(self.detail(&t, row, cx))),
            );
        }
        match (row, &record.status) {
            (Some(row), _) => panel.child(self.detail(&t, row, cx)),
            (None, RunStatus::Running) => panel.child(Self::message(
                &t,
                Spinner::new().with_size(dim::ICON_EMPTY_STATE),
                "Sending request…".into(),
                None,
            )),
            _ => panel.child(Self::message(
                &t,
                Self::icon("icons/circle-x.svg", t.text_subtle),
                "Request cancelled".into(),
                None,
            )),
        }
    }
}

/// A short title for an error and a hint on what to check.
fn describe_error(error: &RequestError) -> (&'static str, &'static str) {
    let message = error.message.to_ascii_lowercase();
    match error.kind {
        ErrorKind::Body => (
            "Body not generated",
            "The request body could not be generated, so nothing was sent.",
        ),
        ErrorKind::Connect
            if ["certificate", "tls", "ssl", "handshake"]
                .iter()
                .any(|word| message.contains(word)) =>
        {
            (
                "TLS error",
                "The secure connection could not be set up. Check the server's certificate, or try http:// for a local server.",
            )
        }
        ErrorKind::Connect if message.contains("dns") || message.contains("resolve") => (
            "Host not found",
            "The host name could not be resolved. Check the URL.",
        ),
        ErrorKind::Connect => (
            "Could not connect",
            "Check the URL and that the server is running.",
        ),
        ErrorKind::Timeout => ("Timed out", "The server did not respond in time."),
        ErrorKind::Other => (
            "Request failed",
            "The connection failed while the request was in progress.",
        ),
    }
}

/// Formats and colours JSON (also JSON that was cut off) and otherwise
/// shows the bytes as text. At most [`MAX_SHOWN_BYTES`] of the body are shown.
fn display_text(bytes: &[u8], truncated: bool) -> Highlighted {
    let text = String::from_utf8_lossy(bytes);
    let mut end = text.len().min(MAX_SHOWN_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let shown = Highlighted::format(&text[..end]);
    if end < text.len() {
        shown.with_note("\n… (cut off; the panel shows the first 256 KB)")
    } else if truncated {
        shown.with_note("\n… (cut off; only the first 1 MB of the response was kept)")
    } else {
        shown
    }
}

fn format_duration(duration: Duration) -> String {
    let ms = duration.as_secs_f64() * 1000.;
    if ms < 1000. {
        format!("{} ms", ms.round())
    } else {
        format!("{:.2} s", ms / 1000.)
    }
}

fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.;
    let size = bytes as f64;
    if size < KB {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.1} KB", size / KB)
    } else {
        format!("{:.1} MB", size / (KB * KB))
    }
}

#[cfg(test)]
mod tests {
    // A glob import of the parent would bring in gpui's `test` macro, which
    // shadows the built-in `#[test]`.
    use std::time::Duration;

    use fakeman_core::{
        ErrorKind, Method, Outcome, Payload, RequestError, Response, RunEvent, RunSummary, SentBody,
    };
    use serde_json::Value;

    use super::{
        MAX_SHOWN_BYTES, RunRecord, RunStatus, describe_error, display_text, format_duration,
        format_size,
    };

    fn outcome(status: u16) -> Outcome {
        Outcome {
            latency: Duration::from_millis(12),
            result: Ok(Response {
                status,
                headers: Vec::new(),
                body: br#"{"b":1,"a":2}"#.to_vec(),
                size: 13,
                truncated: false,
            }),
        }
    }

    fn finished(index: u32, status: u16) -> RunEvent {
        RunEvent::RequestFinished {
            index,
            payload: Some(Payload {
                method: Method::Post,
                url: "http://localhost/users".into(),
                body: Some(SentBody {
                    value: Value::Null,
                    encoded: format!(r#"{{"firstname":"n{index}"}}"#),
                }),
            }),
            outcome: outcome(status),
        }
    }

    #[test]
    fn a_record_collects_rows_and_follows_the_latest() {
        let mut record = RunRecord::new(0, RunStatus::Running);
        record.apply(RunEvent::Started { total: 3 });
        record.apply(finished(1, 201));
        record.apply(finished(2, 500));
        assert_eq!(record.total, 3);
        assert_eq!(record.rows.len(), 2);
        assert_eq!(record.succeeded(), 1);
        assert_eq!(record.shown_row().map(|r| r.index), Some(2));
        record.selected = Some(0);
        assert_eq!(record.shown_row().map(|r| r.index), Some(1));
        assert_eq!(
            record.rows[0].payload_line.as_ref(),
            r#"{"firstname":"n1"}"#
        );
        assert!(record.is_running());
    }

    #[test]
    fn a_record_ends_on_finish_cancel_or_a_closed_channel() {
        let summary = RunSummary {
            total: 1,
            succeeded: 1,
            failed: 0,
            average_latency: None,
            elapsed: Duration::ZERO,
        };
        let mut record = RunRecord::new(1, RunStatus::Running);
        record.apply(RunEvent::Finished { summary });
        record.closed();
        assert_eq!(record.status, RunStatus::Finished(summary));

        let mut record = RunRecord::new(1, RunStatus::Running);
        record.apply(RunEvent::Cancelled);
        assert_eq!(record.status, RunStatus::Cancelled);

        let mut record = RunRecord::new(1, RunStatus::Running);
        record.closed();
        assert_eq!(record.status, RunStatus::Cancelled);
    }

    #[test]
    fn dropping_a_record_cancels_its_run() {
        let record = RunRecord::new(1, RunStatus::Running);
        let token = record.cancel.clone();
        drop(record);
        assert!(token.is_cancelled());
    }

    #[test]
    fn json_is_pretty_printed_in_order_and_other_text_is_kept() {
        assert_eq!(
            display_text(br#"{"b":1,"a":2}"#, false).text.as_ref(),
            "{\n  \"b\": 1,\n  \"a\": 2\n}"
        );
        assert_eq!(display_text(b"a=1&b=2", false).text.as_ref(), "a=1&b=2");
        let cut = display_text(b"{\"a\":[1,", true);
        assert!(cut.text.starts_with("{\n  \"a\": [\n    1,"));
        assert!(cut.text.ends_with("was kept)"));
        let big = "x".repeat(MAX_SHOWN_BYTES + 10);
        assert!(display_text(big.as_bytes(), false).text.len() < big.len() + 100);
    }

    #[test]
    fn errors_get_a_title_by_kind() {
        let error = |kind, message: &str| RequestError {
            kind,
            message: message.into(),
        };
        let title = |e| describe_error(&e).0;
        assert_eq!(
            title(error(ErrorKind::Connect, "tcp connect error: refused")),
            "Could not connect"
        );
        assert_eq!(
            title(error(ErrorKind::Connect, "invalid peer certificate")),
            "TLS error"
        );
        assert_eq!(title(error(ErrorKind::Timeout, "timed out")), "Timed out");
    }

    #[test]
    fn durations_and_sizes_are_short() {
        assert_eq!(format_duration(Duration::from_millis(84)), "84 ms");
        assert_eq!(format_duration(Duration::from_millis(4512)), "4.51 s");
        assert_eq!(format_size(312), "312 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(3 * 1024 * 1024), "3.0 MB");
    }
}
