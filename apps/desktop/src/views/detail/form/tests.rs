use gpui_kit::component::{IndexPath, Root};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, Render, TestAppContext, Window, WindowHandle,
};
use serde_json::{Value, json};

use super::ToolForm;

/// A window's whole content: one form, on whichever tab it is.
struct FormWindow(Entity<ToolForm>);

impl Render for FormWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |form, cx| form.render_fields(window, cx))
    }
}

/// A form in a window, driven as a person does.
struct Driver<'a> {
    window: WindowHandle<Root>,
    form: Entity<ToolForm>,
    cx: &'a mut TestAppContext,
}

impl<'a> Driver<'a> {
    fn new(schema: &Value, cx: &'a mut TestAppContext) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::install(cx).unwrap();
        });
        let mut form = None;
        let window = cx.add_window(|window, cx| {
            let made = cx.new(|cx| ToolForm::new(schema, window, cx));
            form = Some(made.clone());
            let view = cx.new(|_| FormWindow(made));
            Root::new(view, window, cx)
        });
        Self {
            window,
            form: form.unwrap(),
            cx,
        }
    }

    fn click(&mut self, id: &'static str) {
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.click(id, cx);
                window.render_frame(cx);
            })
            .unwrap();
    }

    fn type_in(&mut self, id: &'static str, text: &str) {
        self.click(id);
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.input(text, cx);
                window.render_frame(cx);
            })
            .unwrap();
    }

    fn draw(&mut self) {
        self.cx
            .update_window(self.window.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
    }

    fn show_raw(&mut self, is_raw: bool) {
        let form = self.form.clone();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                form.update(cx, |form, cx| form.set_raw_mode(is_raw, window, cx));
            })
            .unwrap();
    }

    fn choose(&mut self, path: &str, option: usize) {
        let form = self.form.clone();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.render_frame(cx);
                let made = (Vec::new(), None);
                let select =
                    form.update(cx, |form, cx| form.fields.select_at(path, made, window, cx));
                let chosen = Some(IndexPath::new(option));
                select.update(cx, |select, cx| {
                    select.set_selected_index(chosen, window, cx);
                });
                window.render_frame(cx);
            })
            .unwrap();
    }

    fn load(&mut self, value: &Value) {
        let form = self.form.clone();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                form.update(cx, |form, cx| form.load_value(value, window, cx));
            })
            .unwrap();
    }

    fn arguments(&mut self) -> Value {
        self.form.update(self.cx, |form, cx| form.current_json(cx))
    }
}

#[gpui_kit::test]
fn an_optional_field_of_an_item_is_set_and_cleared(cx: &mut TestAppContext) {
    let schema = json!({"type": "object", "required": ["rows"], "properties": {
        "rows": {"type": "array", "minItems": 1, "items": {
            "type": "object", "properties": {"note": {"type": "string"}}
        }}
    }});
    let mut form = Driver::new(&schema, cx);
    assert_eq!(form.arguments(), json!({"rows": [{}]}));
    form.click("set$.rows[0].note");
    assert_eq!(form.arguments(), json!({"rows": [{"note": ""}]}));
    form.click("clear$.rows[0].note");
    assert_eq!(form.arguments(), json!({"rows": [{}]}));
}

#[gpui_kit::test]
fn a_number_stays_when_the_form_is_drawn_again(cx: &mut TestAppContext) {
    let schema = json!({"type": "object", "required": ["count", "is_on"], "properties": {
        "count": {"type": "integer"}, "is_on": {"type": "boolean"}
    }});
    let mut form = Driver::new(&schema, cx);
    form.type_in("$.count", "42");
    form.click("$.is_on");
    assert_eq!(form.arguments(), json!({"count": 42, "is_on": true}));

    let replayed = json!({"count": 0, "is_on": false});
    form.load(&replayed);
    form.draw();
    assert_eq!(form.arguments(), replayed, "a replayed zero is a value");

    form.show_raw(true);
    form.show_raw(false);
    form.draw();
    assert_eq!(form.arguments(), replayed, "the Raw tab hands it back");
}

#[gpui_kit::test]
fn a_number_nobody_chose_is_asked_for(cx: &mut TestAppContext) {
    let schema = json!({"type": "object", "required": ["count"], "properties": {
        "count": {"type": "integer", "minimum": 1}
    }});
    let mut form = Driver::new(&schema, cx);
    form.draw();
    let sent = form
        .form
        .update(form.cx, |form, cx| form.validated_json(cx).is_some());
    assert!(!sent, "nothing was typed");
}

#[gpui_kit::test]
fn a_name_with_a_dot_or_a_bracket_is_one_field(cx: &mut TestAppContext) {
    let schema = json!({"type": "object", "required": ["dry.run", "a"], "properties": {
        "dry.run": {"type": "boolean"},
        "a": {"type": "object", "required": ["b"], "properties": {"b": {"type": "string"}}},
        "tags[]": {"type": "array", "items": {"type": "string"}, "default": []}
    }});
    let mut form = Driver::new(&schema, cx);
    form.click("$[\"dry.run\"]");
    form.click("set$[\"tags[]\"]");
    form.click("add$[\"tags[]\"]");
    let filled = json!({"dry.run": true, "a": {"b": ""}, "tags[]": [""]});
    assert_eq!(form.arguments(), filled);
}

#[gpui_kit::test]
fn the_alternative_chosen_is_the_one_sent(cx: &mut TestAppContext) {
    let schema = json!({"type": "object", "required": ["at", "is_on"], "properties": {
        "at": {"oneOf": [
            {"type": "object", "required": ["city"], "properties": {"city": {"type": "string"}}},
            {"type": "object", "required": ["zip"], "properties": {"zip": {"type": "string"}}}
        ]},
        "is_on": {"type": "boolean"}
    }});
    let mut form = Driver::new(&schema, cx);
    form.click("$.is_on");
    form.choose("$.at|", 1);
    assert_eq!(form.arguments(), json!({"at": {"zip": ""}, "is_on": true}));
    form.click("$.is_on");
    assert_eq!(form.arguments(), json!({"at": {"zip": ""}, "is_on": false}));
}

#[gpui_kit::test]
fn a_replay_the_form_cannot_hold_is_shown_raw(cx: &mut TestAppContext) {
    let schema = json!({"type": "object", "properties": {
        "city": {"type": "string"}, "days": {"type": "number"}
    }});
    let mut form = Driver::new(&schema, cx);
    for sent in [
        json!({"city": "Oslo", "units": "metric"}),
        json!({"city": 7}),
    ] {
        form.load(&sent);
        assert_eq!(form.arguments(), sent);
    }
    form.load(&json!({"city": "Oslo", "days": 5}));
    let is_raw = form.form.read_with(form.cx, |form, _| form.raw_mode);
    assert!(!is_raw, "the form holds all of it");
}
