use fakeman_core::{
    BodyFormat, Endpoint, Field, GenContext, GeneratorDef, GeneratorRef, Header, Locale, ParamKind,
    build_body, categories, check_names, encode_body, generate, lookup,
};
use fakeman_store::EndpointId;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, Size,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState},
    radio::Radio,
    select::{
        SearchableVec, Select, SelectDelegate as _, SelectEvent, SelectGroup, SelectItem,
        SelectState,
    },
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Number, Value};

use crate::json_view::Highlighted;
use crate::mapping::generator_display;
use crate::state::AppState;
use crate::theme::{ActiveTokens as _, Tokens, corner, dim, font_size, spacing};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RequestTab {
    Body,
    Headers,
    Run,
}

#[derive(Clone)]
struct GeneratorOption(&'static GeneratorDef);

impl SelectItem for GeneratorOption {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        format!("{} · {}", self.0.key, self.0.label).into()
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(div().truncate().child(self.0.key).into_any_element())
    }

    fn value(&self) -> &Self::Value {
        &self.0.key
    }
}

type GeneratorOptions = SearchableVec<SelectGroup<GeneratorOption>>;

#[derive(Clone)]
struct LocaleOption(Locale);

impl SelectItem for LocaleOption {
    type Value = Locale;

    fn title(&self) -> SharedString {
        format!("{} · {}", self.0.label(), self.0.code()).into()
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(locale_label(self.0, false).into_any_element())
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        locale_label(self.0, true)
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

/// A locale's flag and name, with its code too when `with_code` is set.
fn locale_label(locale: Locale, with_code: bool) -> Div {
    h_flex()
        .min_w_0()
        .gap(spacing::SM)
        .items_center()
        .child(
            img(crate::assets::flag_path(locale))
                .flex_none()
                .w(dim::FLAG_WIDTH)
                .h(dim::FLAG_HEIGHT)
                .rounded(corner::XS),
        )
        .child(div().truncate().child(locale.label()))
        .when(with_code, |this| {
            this.child(div().opacity(0.6).child(locale.code()))
        })
}

type LocaleOptions = SearchableVec<LocaleOption>;

struct TextInput {
    entity: Entity<InputState>,
    _subscription: Subscription,
}

impl TextInput {
    fn new(
        value: impl Into<SharedString>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<RequestEditor>,
        change: impl Fn(&mut RequestEditor, EntityId, &str, &mut Context<RequestEditor>) + 'static,
    ) -> Self {
        let entity = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .placeholder(placeholder)
        });
        let subscription = cx.subscribe_in(
            &entity,
            window,
            move |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    change(this, input.entity_id(), &input.read(cx).value(), cx);
                }
            },
        );
        Self {
            entity,
            _subscription: subscription,
        }
    }

    fn render(&self) -> Input {
        Input::new(&self.entity)
            .with_size(Size::Small)
            .h(dim::CONTROL_HEIGHT)
    }
}

struct ParamInput {
    input: TextInput,
    label: &'static str,
    error: Option<&'static str>,
}

struct FieldRow {
    name: TextInput,
    picker: Entity<SelectState<GeneratorOptions>>,
    _picker_subscription: Subscription,
    params: Vec<ParamInput>,
    sample: Result<Value, String>,
}

impl FieldRow {
    fn id(&self) -> EntityId {
        self.name.entity.entity_id()
    }
}

struct HeaderRow {
    key: TextInput,
    value: TextInput,
}

pub struct RequestEditor {
    state: Entity<AppState>,
    endpoint: EndpointId,
    tab: RequestTab,
    fields: Vec<FieldRow>,
    headers: Vec<HeaderRow>,
    count: TextInput,
    delay: TextInput,
    count_error: Option<&'static str>,
    delay_error: Option<&'static str>,
    rng: GenContext,
    preview: Option<Result<Highlighted, String>>,
    locale: Entity<SelectState<LocaleOptions>>,
    _locale_subscription: Subscription,
    _state_observer: Subscription,
}

impl RequestEditor {
    pub fn new(
        state: Entity<AppState>,
        draft: &Endpoint,
        tab: RequestTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let count = TextInput::new(
            draft.run.count.to_string(),
            "Send count",
            window,
            cx,
            |this, _, text, cx| {
                let count = text.trim().parse::<u32>().ok().filter(|n| *n > 0);
                this.count_error = count
                    .is_none()
                    .then_some("Enter a whole number from 1 to 4,294,967,295.");
                if let Some(count) = count {
                    this.edit(cx, |draft| draft.run.count = count);
                }
                cx.notify();
            },
        );
        let delay = TextInput::new(
            draft.run.delay_ms.to_string(),
            "Delay in milliseconds",
            window,
            cx,
            |this, _, text, cx| {
                // SQLite stores delays as signed 64-bit integers.
                let delay = text
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| i64::try_from(*n).is_ok());
                this.delay_error = delay
                    .is_none()
                    .then_some("Enter a whole number from 0 to 9,223,372,036,854,775,807.");
                if let Some(delay) = delay {
                    this.edit(cx, |draft| draft.run.delay_ms = delay);
                }
                cx.notify();
            },
        );
        let options = SearchableVec::new(Locale::ALL.map(LocaleOption).to_vec());
        let selected = options.position(&draft.locale);
        let locale = cx.new(|cx| SelectState::new(options, selected, window, cx).searchable(true));
        let locale_subscription = cx.subscribe_in(
            &locale,
            window,
            |this, _, event: &SelectEvent<LocaleOptions>, _, cx| {
                if let SelectEvent::Confirm(Some(locale)) = event {
                    this.set_locale(*locale, cx);
                }
            },
        );
        let mut this = Self {
            locale,
            _locale_subscription: locale_subscription,
            _state_observer: cx.observe(&state, |_, _, cx| cx.notify()),
            state,
            endpoint: draft.id.0,
            tab,
            fields: Vec::new(),
            headers: Vec::new(),
            count,
            delay,
            count_error: None,
            delay_error: None,
            rng: GenContext::new().with_locale(draft.locale),
            preview: None,
        };
        this.fields = draft
            .fields
            .iter()
            .map(|field| this.field_row(field, window, cx))
            .collect();
        this.headers = draft
            .headers
            .iter()
            .map(|header| Self::header_row(header, window, cx))
            .collect();
        this
    }

    pub fn show(&mut self, tab: RequestTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    fn edit(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Endpoint)) {
        self.state.update(cx, |state, cx| {
            if state.edit_draft(self.endpoint, change) {
                state.schedule_save(cx);
                cx.notify();
            }
        });
    }

    fn draft<'a>(&self, cx: &'a App) -> Option<&'a Endpoint> {
        self.state
            .read(cx)
            .draft()
            .filter(|draft| draft.id.0 == self.endpoint)
    }

    fn field_index(&self, id: EntityId) -> Option<usize> {
        self.fields.iter().position(|row| row.id() == id)
    }

    fn header_index(&self, id: EntityId) -> Option<usize> {
        self.headers
            .iter()
            .position(|row| row.key.entity.entity_id() == id)
    }

    fn field_row(
        &mut self,
        field: &Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FieldRow {
        let name = TextInput::new(
            field.name.clone(),
            "Field name",
            window,
            cx,
            |this, id, text, cx| {
                if let Some(ix) = this.field_index(id) {
                    this.edit(cx, |draft| draft.fields[ix].name = text.to_owned());
                    this.body_changed(cx);
                }
            },
        );
        let id = name.entity.entity_id();
        let options = SearchableVec::new(
            categories()
                .into_iter()
                .map(|group| {
                    SelectGroup::new(group.name)
                        .items(group.generators.into_iter().map(GeneratorOption))
                })
                .collect::<Vec<_>>(),
        );
        let selected = lookup(&field.generator.key)
            .ok()
            .and_then(|def| options.position(&def.key));
        let picker = cx.new(|cx| SelectState::new(options, selected, window, cx).searchable(true));
        let subscription = cx.subscribe_in(
            &picker,
            window,
            move |this, _, event: &SelectEvent<GeneratorOptions>, window, cx| {
                let SelectEvent::Confirm(Some(key)) = event else {
                    return;
                };
                this.choose_generator(id, key, window, cx);
            },
        );

        FieldRow {
            name,
            picker,
            _picker_subscription: subscription,
            params: Self::parameter_inputs(id, &field.generator, window, cx),
            sample: generate(&field.generator, &mut self.rng).map_err(|error| error.to_string()),
        }
    }

    fn parameter_inputs(
        id: EntityId,
        generator: &GeneratorRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<ParamInput> {
        let Ok(def) = lookup(&generator.key) else {
            return Vec::new();
        };
        def.params
            .iter()
            .map(|param| {
                let text = generator
                    .params
                    .get(param.name)
                    .filter(|value| !value.is_null())
                    .cloned()
                    .unwrap_or_else(|| param.kind.default_value());
                let text = text
                    .as_str()
                    .map_or_else(|| text.to_string(), str::to_owned);
                let input = TextInput::new(
                    text,
                    param.label,
                    window,
                    cx,
                    move |this, input_id, text, cx| {
                        this.change_parameter(id, input_id, param, text, cx);
                    },
                );
                ParamInput {
                    input,
                    label: param.label,
                    error: None,
                }
            })
            .collect()
    }

    fn change_parameter(
        &mut self,
        id: EntityId,
        input_id: EntityId,
        param: &fakeman_core::ParamDef,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.field_index(id) else {
            return;
        };
        let Some(input) = self.fields[ix]
            .params
            .iter_mut()
            .find(|p| p.input.entity.entity_id() == input_id)
        else {
            return;
        };
        let parsed = parse_parameter(param.kind, text);
        input.error = parsed.as_ref().err().copied();
        if let Ok(value) = parsed {
            self.edit(cx, |draft| {
                let params = &mut draft.fields[ix].generator.params;
                if !params.is_object() {
                    *params = Value::Object(Default::default());
                }
                params[param.name] = value;
            });
            self.reroll(ix, cx);
        }
        self.body_changed(cx);
    }

    fn choose_generator(
        &mut self,
        id: EntityId,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.field_index(id) else {
            return;
        };
        if self
            .draft(cx)
            .is_none_or(|draft| draft.fields[ix].generator.key == key)
        {
            return;
        }
        let generator = GeneratorRef::new(key);
        self.fields[ix].params = Self::parameter_inputs(id, &generator, window, cx);
        self.edit(cx, |draft| draft.fields[ix].generator = generator);
        self.reroll(ix, cx);
        self.body_changed(cx);
    }

    fn add_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = Field {
            name: String::new(),
            generator: GeneratorRef::new("static.string"),
            enabled: true,
        };
        let row = self.field_row(&field, window, cx);
        row.name
            .entity
            .update(cx, |input, cx| input.focus(window, cx));
        self.fields.push(row);
        self.edit(cx, |draft| draft.fields.push(field));
        self.body_changed(cx);
    }

    fn move_field(&mut self, id: EntityId, offset: isize, cx: &mut Context<Self>) {
        let Some(ix) = self.field_index(id) else {
            return;
        };
        let Some(target) = ix
            .checked_add_signed(offset)
            .filter(|target| *target < self.fields.len())
        else {
            return;
        };
        self.fields.swap(ix, target);
        self.edit(cx, |draft| draft.fields.swap(ix, target));
        self.body_changed(cx);
    }

    fn reroll(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(generator) = self.draft(cx).map(|draft| &draft.fields[ix].generator) {
            self.fields[ix].sample =
                generate(generator, &mut self.rng).map_err(|error| error.to_string());
        }
        cx.notify();
    }

    /// Switches the locale for generated data and refreshes every sample.
    fn set_locale(&mut self, locale: Locale, cx: &mut Context<Self>) {
        if self.draft(cx).is_none_or(|draft| draft.locale == locale) {
            return;
        }
        self.edit(cx, |draft| draft.locale = locale);
        self.rng.locale = locale;
        for ix in 0..self.fields.len() {
            self.reroll(ix, cx);
        }
        self.body_changed(cx);
    }

    fn body_changed(&mut self, cx: &mut Context<Self>) {
        if self.preview.is_some() {
            self.refresh_preview(cx);
        }
        cx.notify();
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.draft(cx) else {
            return;
        };
        let result = (|| {
            for (row, field) in self
                .fields
                .iter()
                .zip(&draft.fields)
                .filter(|(_, field)| field.enabled)
            {
                if let Some(param) = row.params.iter().find(|param| param.error.is_some()) {
                    return Err(format!(
                        "Fix {} for field `{}` to preview the body.",
                        param.label, field.name
                    ));
                }
            }
            let body = build_body(&draft.fields, draft.body_format, &mut self.rng)
                .map_err(|error| error.to_string())?;
            match draft.body_format {
                BodyFormat::Json => serde_json::to_string(&body)
                    .map(|text| Highlighted::format(&text))
                    .map_err(|error| error.to_string()),
                BodyFormat::FormUrlEncoded => encode_body(&body, draft.body_format)
                    .map(Highlighted::plain)
                    .map_err(|error| error.to_string()),
            }
        })();
        self.preview = Some(result);
        cx.notify();
    }

    fn header_row(header: &Header, window: &mut Window, cx: &mut Context<Self>) -> HeaderRow {
        let key = TextInput::new(
            header.key.clone(),
            "Header name",
            window,
            cx,
            |this, id, text, cx| {
                if let Some(ix) = this.header_index(id) {
                    this.edit(cx, |draft| draft.headers[ix].key = text.to_owned());
                }
            },
        );
        let id = key.entity.entity_id();
        let value = TextInput::new(
            header.value.clone(),
            "Header value",
            window,
            cx,
            move |this, _, text, cx| {
                if let Some(ix) = this.header_index(id) {
                    this.edit(cx, |draft| draft.headers[ix].value = text.to_owned());
                }
            },
        );
        HeaderRow { key, value }
    }

    fn add_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let header = Header {
            key: String::new(),
            value: String::new(),
            enabled: true,
        };
        let row = Self::header_row(&header, window, cx);
        row.key
            .entity
            .update(cx, |input, cx| input.focus(window, cx));
        self.headers.push(row);
        self.edit(cx, |draft| draft.headers.push(header));
    }
}

fn parse_parameter(kind: ParamKind, text: &str) -> Result<Value, &'static str> {
    match kind {
        ParamKind::Int { .. } => text
            .trim()
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| "Enter a whole number."),
        ParamKind::Number { .. } => serde_json::from_str::<Number>(text)
            .map(Value::Number)
            .map_err(|_| "Enter a finite JSON number."),
        ParamKind::Bool { .. } => text
            .trim()
            .parse::<bool>()
            .map(Value::Bool)
            .map_err(|_| "Enter true or false."),
        ParamKind::String { .. } | ParamKind::DateTime { .. } => Ok(Value::from(text)),
    }
}

impl Render for RequestEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.tokens();
        let Some(draft) = self.draft(cx) else {
            return div();
        };
        match self.tab {
            RequestTab::Body => self.body(&t, draft, cx),
            RequestTab::Headers => self.headers(&t, draft, cx),
            RequestTab::Run => self.run(&t, draft),
        }
    }
}

impl RequestEditor {
    fn body(&self, t: &Tokens, draft: &Endpoint, cx: &Context<Self>) -> Div {
        let format = |format, label: &'static str| {
            Radio::new(label)
                .label(label)
                .checked(draft.body_format == format)
                .on_click(cx.listener(move |this, _: &bool, _, cx| {
                    this.edit(cx, |draft| draft.body_format = format);
                    this.body_changed(cx);
                }))
        };
        let formats = h_flex()
            .justify_between()
            .gap(spacing::LG)
            .child(
                h_flex()
                    .gap(spacing::LG)
                    .child(format(BodyFormat::Json, "JSON"))
                    .child(format(BodyFormat::FormUrlEncoded, "Form URL encoded")),
            )
            .child(
                h_flex()
                    .gap(spacing::SM)
                    .items_center()
                    .child(
                        div()
                            .text_size(font_size::SM)
                            .text_color(t.text_muted)
                            .child("Data language"),
                    )
                    .child(
                        Select::new(&self.locale)
                            .small()
                            .w(dim::LOCALE_PICKER_WIDTH)
                            .accessibility_label("Data language")
                            .search_placeholder("Search languages")
                            .menu_width(dim::PICKER_MENU_WIDTH),
                    ),
            );
        let rows: Vec<_> = self
            .fields
            .iter()
            .zip(&draft.fields)
            .enumerate()
            .map(|(ix, (row, field))| self.render_field(t, ix, row, field, cx))
            .collect();
        let names_error = check_names(&draft.fields, draft.body_format).err();
        v_flex()
            .gap(spacing::LG)
            .child(formats)
            .child(
                table(t)
                    .child(table_heading(
                        t,
                        ["Field name", "Generator", "Sample"],
                        true,
                    ))
                    .children(rows),
            )
            .when_some(names_error, |view, error| {
                view.child(error_text(t, error.to_string()))
            })
            .child(
                h_flex()
                    .gap(spacing::SM)
                    .child(
                        Button::new("add-field")
                            .small()
                            .label("Add field")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_field(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("toggle-preview")
                            .small()
                            .label(if self.preview.is_some() {
                                "Hide preview"
                            } else {
                                "Preview body"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.preview.take().is_some() {
                                    cx.notify();
                                } else {
                                    this.refresh_preview(cx);
                                }
                            })),
                    ),
            )
            .when_some(self.preview.as_ref(), |view, preview| {
                view.child(self.render_preview(t, preview, cx))
            })
    }

    fn render_field(
        &self,
        t: &Tokens,
        ix: usize,
        row: &FieldRow,
        field: &Field,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = row.id();
        let invalid_input = row.params.iter().any(|param| param.error.is_some());
        let sample = row.sample.as_ref().ok().filter(|_| !invalid_input);
        let sample_text = sample.map_or_else(|| "—".into(), Value::to_string);
        let line = table_line()
            .child(toggle_column(
                Checkbox::new("enabled")
                    .accessibility_label("Enable field")
                    .checked(field.enabled)
                    .on_click(cx.listener(move |this, enabled: &bool, _, cx| {
                        if let Some(ix) = this.field_index(id) {
                            this.edit(cx, |draft| draft.fields[ix].enabled = *enabled);
                            this.body_changed(cx);
                        }
                    })),
            ))
            .child(column(row.name.render().w_full()))
            .child(column(
                Select::new(&row.picker)
                    .small()
                    .w_full()
                    .accessibility_label("Generator")
                    .placeholder(generator_display(&field.generator).into_owned())
                    .search_placeholder("Search generators")
                    .menu_width(dim::PICKER_MENU_WIDTH),
            ))
            .child(column(
                div()
                    .id("sample")
                    .w_full()
                    .truncate()
                    .text_color(if field.enabled { t.text } else { t.text_muted })
                    .font_family("monospace")
                    .tooltip({
                        let sample_text = sample_text.clone();
                        move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(sample_text.clone())
                                .build(window, cx)
                        }
                    })
                    .child(sample_text),
            ))
            .child(
                actions_column()
                    .child(
                        icon_button("reroll", "icons/dices.svg", "Re-roll sample")
                            .disabled(sample.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ix) = this.field_index(id) {
                                    this.reroll(ix, cx);
                                }
                            })),
                    )
                    .child(
                        icon_button("move-up", "icons/arrow-up.svg", "Move field up")
                            .disabled(ix == 0)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.move_field(id, -1, cx)),
                            ),
                    )
                    .child(
                        icon_button("move-down", "icons/arrow-down.svg", "Move field down")
                            .disabled(ix + 1 == self.fields.len())
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.move_field(id, 1, cx)),
                            ),
                    )
                    .child(
                        icon_button("remove", "icons/trash.svg", "Remove field").on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(ix) = this.field_index(id) {
                                    this.fields.remove(ix);
                                    this.edit(cx, |draft| {
                                        draft.fields.remove(ix);
                                    });
                                    this.body_changed(cx);
                                }
                            }),
                        ),
                    ),
            );
        v_flex()
            .id(("field", id))
            .border_b_1()
            .border_color(t.border)
            .child(line)
            .when(!row.params.is_empty(), |view| {
                view.child(
                    h_flex()
                        .flex_wrap()
                        .items_start()
                        .gap(spacing::MD)
                        .pl(dim::CHECK_COLUMN)
                        .pr(spacing::MD)
                        .pb(spacing::MD)
                        .children(row.params.iter().map(|param| {
                            setting(t, param.label, param.input.render(), param.error)
                        })),
                )
            })
            .when(!invalid_input, |view| {
                view.when_some(row.sample.as_ref().err(), |view, error| {
                    view.child(
                        error_text(t, error.clone())
                            .pl(dim::CHECK_COLUMN)
                            .pb(spacing::MD),
                    )
                })
            })
    }

    fn render_preview(
        &self,
        t: &Tokens,
        preview: &Result<Highlighted, String>,
        cx: &Context<Self>,
    ) -> Div {
        let controls = h_flex()
            .justify_between()
            .gap(spacing::SM)
            .child(
                div()
                    .text_size(font_size::BASE)
                    .font_weight(FontWeight::MEDIUM)
                    .child("Body preview"),
            )
            .child(
                h_flex()
                    .gap(spacing::XS)
                    .child(
                        Button::new("refresh-preview")
                            .small()
                            .label("Regenerate")
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_preview(cx))),
                    )
                    .child(
                        Button::new("copy-preview")
                            .small()
                            .label("Copy")
                            .disabled(preview.is_err())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(Ok(text)) = &this.preview {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        text.text.to_string(),
                                    ));
                                }
                            })),
                    ),
            );
        let content = match preview {
            Ok(text) => div()
                .font_family("monospace")
                .text_size(font_size::BASE)
                .child(text.element(t)),
            Err(error) => error_text(t, error.clone()),
        };
        v_flex()
            .gap(spacing::MD)
            .p(spacing::MD)
            .rounded(corner::SM)
            .border_1()
            .border_color(t.border)
            .bg(t.bg_raised)
            .child(controls)
            .child(
                div()
                    .id("preview-content")
                    .overflow_x_scroll()
                    .child(content.whitespace_nowrap()),
            )
    }

    fn headers(&self, t: &Tokens, draft: &Endpoint, cx: &Context<Self>) -> Div {
        let rows: Vec<_> = self
            .headers
            .iter()
            .zip(&draft.headers)
            .map(|(row, header)| {
                let id = row.key.entity.entity_id();
                table_line()
                    .id(("header", id))
                    .border_b_1()
                    .border_color(t.border)
                    .child(toggle_column(
                        Checkbox::new("enabled")
                            .accessibility_label("Enable header")
                            .checked(header.enabled)
                            .on_click(cx.listener(move |this, enabled: &bool, _, cx| {
                                if let Some(ix) = this.header_index(id) {
                                    this.edit(cx, |draft| draft.headers[ix].enabled = *enabled);
                                }
                            })),
                    ))
                    .child(column(row.key.render().w_full()))
                    .child(column(row.value.render().w_full()))
                    .child(actions_column().child(
                        icon_button("remove-header", "icons/trash.svg", "Remove header").on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(ix) = this.header_index(id) {
                                    this.headers.remove(ix);
                                    this.edit(cx, |draft| {
                                        draft.headers.remove(ix);
                                    });
                                }
                            }),
                        ),
                    ))
            })
            .collect();
        v_flex()
            .gap(spacing::LG)
            .child(
                table(t)
                    .child(table_heading(t, ["Header name", "Value"], false))
                    .children(rows),
            )
            .child(
                div().child(
                    Button::new("add-header")
                        .small()
                        .label("Add header")
                        .on_click(cx.listener(|this, _, window, cx| this.add_header(window, cx))),
                ),
            )
    }

    fn run(&self, t: &Tokens, draft: &Endpoint) -> Div {
        let delay_disabled = draft.run.count == 1 && self.count_error.is_none();
        v_flex()
            .gap(spacing::LG)
            .child(setting(
                t,
                "Send count",
                self.count.render(),
                self.count_error,
            ))
            .child(setting(
                t,
                "Delay between requests (ms)",
                self.delay.render().disabled(delay_disabled),
                self.delay_error.filter(|_| !delay_disabled),
            ))
    }
}

fn setting(t: &Tokens, label: &'static str, input: Input, error: Option<&'static str>) -> Div {
    v_flex()
        .w(dim::EDITOR_SETTING_WIDTH)
        .max_w_full()
        .gap(spacing::XS)
        .child(
            div()
                .text_size(font_size::SM)
                .text_color(t.text_muted)
                .child(label),
        )
        .child(input.w_full())
        .when_some(error, |view, error| view.child(error_text(t, error)))
}

fn error_text(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(font_size::SM)
        .text_color(t.error)
        .child(text.into())
}

fn icon_button(id: &'static str, icon: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(Icon::default().path(icon))
        .accessibility_label(label)
        .tooltip(label)
}

fn table(t: &Tokens) -> Div {
    v_flex()
        .border_t_1()
        .border_x_1()
        .border_color(t.border)
        .rounded(corner::SM)
}

fn table_line() -> Div {
    h_flex()
        .min_h(dim::ROW_HEIGHT)
        .gap(spacing::SM)
        .pr(spacing::XS)
}

fn toggle_column(child: impl IntoElement) -> Div {
    h_flex()
        .w(dim::CHECK_COLUMN)
        .flex_none()
        .justify_center()
        .child(child)
}

fn column(child: impl IntoElement) -> Div {
    div().flex_1().min_w_0().child(child)
}

fn actions_column() -> Div {
    h_flex()
        .w(dim::CONTROL_HEIGHT * 4.)
        .flex_none()
        .justify_end()
}

fn table_heading<const N: usize>(
    t: &Tokens,
    labels: [&'static str; N],
    field_actions: bool,
) -> Div {
    table_line()
        .border_b_1()
        .border_color(t.border)
        .bg(t.bg_raised)
        .text_size(font_size::SM)
        .text_color(t.text_muted)
        .font_weight(FontWeight::MEDIUM)
        .child(toggle_column(div()))
        .children(labels.into_iter().map(column))
        .child(actions_column().when(field_actions, |view| view.pr(spacing::SM).child("Actions")))
}

#[cfg(test)]
mod tests {
    use super::{ParamKind, Value, parse_parameter};

    #[test]
    fn numeric_parameters_preserve_large_integers() {
        let value = parse_parameter(ParamKind::Number { default: 0.0 }, "9007199254740993");
        assert_eq!(value, Ok(Value::from(9_007_199_254_740_993_i64)));
    }

    #[test]
    fn numeric_parameters_reject_non_finite_values() {
        assert!(parse_parameter(ParamKind::Number { default: 0.0 }, "1e309").is_err());
    }
}
