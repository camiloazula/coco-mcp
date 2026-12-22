//! The sheet's rows: what the page documents, which files are written, and
//! where.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};
use mcp_docs::Options;

use super::ExportDocs;
use super::parts::secondary_button;
use crate::theme::tokens;
use crate::views::muted;

/// The sections the page can document, in page order (the instructions and
/// the capabilities sit under the title, then the lists), with how each is
/// read and changed in [`Options`].
type Pick = (
    &'static str,
    &'static str,
    fn(&Options) -> bool,
    fn(&mut Options, bool),
);

const SECTIONS: [Pick; 6] = [
    (
        "docs-instructions",
        "Instructions",
        |o| o.sections.instructions,
        |o, on| o.sections.instructions = on,
    ),
    (
        "docs-capabilities",
        "Capabilities",
        |o| o.sections.capabilities,
        |o, on| o.sections.capabilities = on,
    ),
    (
        "docs-tools",
        "Tools",
        |o| o.sections.tools,
        |o, on| o.sections.tools = on,
    ),
    (
        "docs-resources",
        "Resources",
        |o| o.sections.resources,
        |o, on| o.sections.resources = on,
    ),
    (
        "docs-templates",
        "Templates",
        |o| o.sections.templates,
        |o, on| o.sections.templates = on,
    ),
    (
        "docs-prompts",
        "Prompts",
        |o| o.sections.prompts,
        |o, on| o.sections.prompts = on,
    ),
];

const FORMATS: [Pick; 3] = [
    (
        "docs-html",
        "HTML page",
        |o| o.formats.html,
        |o, on| o.formats.html = on,
    ),
    (
        "docs-markdown",
        "Markdown",
        |o| o.formats.markdown,
        |o, on| o.formats.markdown = on,
    ),
    (
        "docs-spec",
        "JSON spec",
        |o| o.formats.spec,
        |o, on| o.formats.spec = on,
    ),
];

impl ExportDocs {
    /// A row: the title and its description at the left, the control under
    /// them when it is wide, as the chips are.
    fn row(
        &self,
        title: &'static str,
        description: impl Into<SharedString>,
        control: AnyElement,
        cx: &App,
    ) -> AnyElement {
        let t = *tokens(cx);
        v_flex()
            .py(px(12.))
            .gap(px(8.))
            .border_b_1()
            .border_color(t.hair)
            .child(
                v_flex()
                    .gap(px(3.))
                    .child(div().text_size(px(13.)).child(title))
                    .child(muted(cx, 12., description).whitespace_normal()),
            )
            .child(control)
            .into_any_element()
    }

    /// A chip that turns `pick` on or off.
    fn chip(&self, pick: &Pick, cx: &mut Context<Self>) -> AnyElement {
        let t = *tokens(cx);
        let (id, label, get, set) = *pick;
        let on = get(&self.options);
        h_flex()
            .id(id)
            .h(px(26.))
            .px(px(10.))
            .gap(px(6.))
            .rounded(px(13.))
            .border_1()
            .border_color(if on { t.accent } else { t.hair })
            .text_size(px(12.))
            .text_color(if on { t.accent } else { t.muted })
            .hover(move |s| s.text_color(if on { t.accent } else { t.fg }))
            .cursor_pointer()
            // A check when on and a plus when off: the slot is always
            // filled, so a chip keeps its width when it is toggled.
            .child(Icon::new(if on { IconName::Check } else { IconName::Plus }).with_size(px(12.)))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |o| set(o, !on))))
            .test_support()
            .into_any_element()
    }

    /// What the page documents.
    pub(super) fn include_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let chips: Vec<AnyElement> = SECTIONS.iter().map(|p| self.chip(p, cx)).collect();
        self.row(
            "Include",
            "What the page documents. A list the server has nothing in is left out.",
            h_flex()
                .flex_wrap()
                .gap(px(8.))
                .children(chips)
                .into_any_element(),
            cx,
        )
    }

    /// Which formats are written.
    pub(super) fn formats_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let chips: Vec<AnyElement> = FORMATS.iter().map(|p| self.chip(p, cx)).collect();
        self.row(
            "Formats",
            "The HTML page (index.html) needs nothing fetched, so it opens offline or from \
             any static host. Markdown (README.md) reads on GitHub and in wikis. The JSON \
             spec (spec.json) is the snapshot, which diff can compare.",
            h_flex().gap(px(8.)).children(chips).into_any_element(),
            cx,
        )
    }

    /// Where the files go, which of them are already there, and the button
    /// that opens the folder picker.
    pub(super) fn folder_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *tokens(cx);
        let names = self.options.formats.file_names();
        let writes = if names.is_empty() {
            "Choose a format to write.".to_owned()
        } else {
            let listed: Vec<String> = names
                .iter()
                .map(|name| {
                    if self.replaced.contains(name) {
                        format!("{name} (replaces)")
                    } else {
                        (*name).to_owned()
                    }
                })
                .collect();
            format!(
                "Writes {}. Nothing else in the folder is touched.",
                listed.join(" · ")
            )
        };
        let path = h_flex()
            .gap(px(10.))
            .child(
                div()
                    .id("docs-folder")
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(3.))
                    .bg(t.field)
                    .border_1()
                    .border_color(t.hair)
                    .font_family(crate::theme::mono(cx))
                    .text_size(px(12.))
                    .child(div().truncate().child(self.folder.display().to_string()))
                    .test_support(),
            )
            .child(
                secondary_button(cx, "docs-choose-folder", "Choose…")
                    .flex_none()
                    .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx)))
                    .test_support(),
            );
        let replacing = !self.replaced.is_empty();
        self.row(
            "Folder",
            "Remembered for this server. Point it at a docs/ folder to publish on GitHub Pages.",
            v_flex()
                .gap(px(6.))
                .child(path)
                .child(
                    div()
                        .id("docs-writes")
                        .text_size(px(12.))
                        .text_color(if replacing { t.fg } else { t.muted })
                        .whitespace_normal()
                        .child(writes)
                        .test_support(),
                )
                .into_any_element(),
            cx,
        )
    }
}
