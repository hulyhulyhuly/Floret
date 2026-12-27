//! How callouts look, and the headings of the parts of a note that can be folded.

use gpui_kit::base::TextSelection;
use gpui_kit::component::text::MarkdownNode;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, Empty, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use super::SectionToggleHandler;
use super::sections::{Heading, SectionKind};
use crate::assets::Lucide;
use crate::text::{AppText, tr_app};

/// The kinds of callouts. These are the five of GitHub; whatever else Obsidian has looks like
/// one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AlertKind {
    pub const ALL: [Self; 5] = [
        Self::Note,
        Self::Tip,
        Self::Important,
        Self::Warning,
        Self::Caution,
    ];

    /// The marker name (`[!NOTE]` matches case-insensitively).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Tip => "tip",
            Self::Important => "important",
            Self::Warning => "warning",
            Self::Caution => "caution",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|kind| kind.name().eq_ignore_ascii_case(name))
    }

    /// The one that comes closest to a name that only Obsidian has.
    pub fn from_other_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "abstract" | "summary" | "tldr" | "info" | "todo" | "example" | "quote" | "cite" => {
                Self::Note
            }
            "hint" | "success" | "check" | "done" => Self::Tip,
            "question" | "help" | "faq" => Self::Important,
            "attention" => Self::Warning,
            "danger" | "error" | "failure" | "fail" | "missing" | "bug" => Self::Caution,
            _ => return None,
        })
    }

    /// The marker name of the box for one that has a heading of its own.
    pub const fn box_name(self) -> &'static str {
        match self {
            Self::Note => "box-note",
            Self::Tip => "box-tip",
            Self::Important => "box-important",
            Self::Warning => "box-warning",
            Self::Caution => "box-caution",
        }
    }

    const fn title(self) -> AppText {
        match self {
            Self::Note => AppText::AlertNote,
            Self::Tip => AppText::AlertTip,
            Self::Important => AppText::AlertImportant,
            Self::Warning => AppText::AlertWarning,
            Self::Caution => AppText::AlertCaution,
        }
    }

    const fn icon(self) -> Lucide {
        match self {
            Self::Note => Lucide::Info,
            Self::Tip => Lucide::Lightbulb,
            Self::Important => Lucide::MessageSquareWarning,
            Self::Warning => Lucide::TriangleAlert,
            Self::Caution => Lucide::OctagonAlert,
        }
    }

    /// Read at render time so theme switches need no re-parse.
    fn accent(self, cx: &App) -> Hsla {
        let colors = &cx.theme().colors;
        match self {
            Self::Note => colors.info,
            Self::Tip => colors.success,
            Self::Important => colors.magenta,
            Self::Warning => colors.warning,
            Self::Caution => colors.danger,
        }
    }
}

/// The box around a callout.
pub(super) fn callout_box(kind: AlertKind, cx: &App) -> Div {
    let accent = kind.accent(cx);
    v_flex()
        .w_full()
        .gap_1()
        .py_2()
        .px_3()
        .border_l_4()
        .border_color(accent)
        .bg(accent.opacity(0.08))
        .rounded_r(cx.theme().radius)
}

/// The box around one without a title, which is called after its kind.
pub(super) fn alert_box(kind: AlertKind, cx: &App) -> Div {
    callout_box(kind, cx).child(
        h_flex()
            .gap_1p5()
            .items_center()
            .text_color(kind.accent(cx))
            .font_semibold()
            .child(Icon::new(kind.icon()).small())
            .child(tr_app(cx, kind.title())),
    )
}

/// The heading of a part of a note that can be folded, or of a callout with a title. Without
/// `on_toggle`, it is only to be looked at.
pub(super) fn render_heading(
    node: &MarkdownNode,
    on_toggle: Option<&SectionToggleHandler>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Some(Heading { kind, section }) = node.data::<Heading>().copied() else {
        return Empty.into_any_element();
    };
    let (color, icon, name) = match kind {
        SectionKind::Details => (cx.theme().foreground, None, AppText::Details),
        SectionKind::Callout(kind) => (kind.accent(cx), Some(kind.icon()), kind.title()),
    };
    let title = match node.as_text() {
        "" => SharedString::new_static(tr_app(cx, name)),
        title => SharedString::new(title),
    };
    // On the first line of the title, however many it has.
    let line_height = window.line_height();
    let on_first_line = |icon: Lucide| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(line_height)
            .child(Icon::new(icon).small())
    };
    let arrow = section.map(|(_, is_open)| {
        on_first_line(if is_open {
            Lucide::ChevronDown
        } else {
            Lucide::ChevronRight
        })
    });
    // Where others have it: in front of `<details>`, and behind the title of a callout.
    let (before, after) = match icon {
        Some(icon) => (Some(on_first_line(icon)), arrow),
        None => (arrow, None),
    };
    let heading = div()
        .flex()
        .w_full()
        .gap_1p5()
        .items_start()
        .text_color(color)
        .font_semibold()
        .children(before)
        .child(div().min_w_0().child(title))
        .children(after);
    let (Some((index, _)), Some(on_toggle)) = (section, on_toggle.cloned()) else {
        return heading.into_any_element();
    };
    heading
        .id(("section", index))
        .debug_selector(move || format!("section-{index}"))
        .cursor_pointer()
        .hover(|this| this.opacity(0.7))
        .on_click(move |_, window, cx| {
            TextSelection::end(window, cx);
            cx.stop_propagation();
            on_toggle(index, window, cx);
        })
        .into_any_element()
}
