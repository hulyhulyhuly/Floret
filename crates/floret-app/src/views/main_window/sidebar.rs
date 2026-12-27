//! What is next to the notes to find them: the search, the categories and the tags. The
//! list itself is in [`super::note_list`].

use floret_core::i18n::TextKey;
use floret_core::search::{SearchQuery, toggle_tag_in_query};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::MainWindow;
use crate::assets::Lucide;
use crate::library::CategoryFilter;
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::{sidebar_muted, ui_rems};
use crate::views::note_actions;

impl MainWindow {
    /// Shows a search query set elsewhere (a new note clears it). The field
    /// is only touched when the state's query moved, never compared with what
    /// it shows: that may be ahead while an input method composes text.
    pub(super) fn sync_search_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.app.read(cx).search_query();
        if query == self.search_synced {
            return;
        }
        self.search_synced = query.to_owned();
        let query = self.search_synced.clone();
        self.search
            .update(cx, |input, cx| input.set_value(query, window, cx));
    }

    fn toggle_tag_filter(&mut self, tag: &str, cx: &mut Context<Self>) {
        let current = self.app.read(cx).search_query().to_owned();
        let next = toggle_tag_in_query(&current, tag);
        // The search field follows the state; see `sync_search_input`.
        self.app
            .update(cx, |state, cx| state.set_search_query(&next, cx));
    }

    pub(super) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .min_h_0()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .child(
                div().flex_none().p_2().child(
                    Input::new(&self.search).small().cleanable(true).prefix(
                        Icon::new(IconName::Search)
                            .small()
                            .text_color(theme.muted_foreground),
                    ),
                ),
            )
            .child(self.render_categories(cx))
            .child(self.render_tags(cx))
            .child(div().flex_none().h(px(1.)).mx_2().bg(theme.sidebar_border))
            .child(self.render_note_list(cx))
    }

    fn render_categories(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let selected = state.category_filter().clone();
        let mut rows: Vec<(CategoryFilter, SharedString, Lucide)> = vec![
            (
                CategoryFilter::All,
                tr(cx, TextKey::AllNotes).into(),
                Lucide::StickyNote,
            ),
            (
                CategoryFilter::Uncategorized,
                tr(cx, TextKey::Uncategorized).into(),
                Lucide::Clipboard,
            ),
        ];
        rows.extend(state.categories().iter().map(|name| {
            (
                CategoryFilter::Named(name.as_str().to_owned()),
                SharedString::from(name.as_str().to_owned()),
                Lucide::Folder,
            )
        }));
        let counts: Vec<usize> = rows
            .iter()
            .map(|(filter, ..)| state.count_in(filter))
            .collect();
        let theme = cx.theme().clone();
        let muted = sidebar_muted(&theme);

        let header = h_flex()
            .px_3()
            .pt_2()
            .pb_1()
            .justify_between()
            .items_center()
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(muted)
                    .child(tr(cx, TextKey::Categories)),
            )
            .child(
                Button::new("category-add")
                    .icon(Lucide::FolderPlus)
                    .ghost()
                    .xsmall()
                    .tooltip(tr(cx, TextKey::NewCategory))
                    .on_click(|_, window, cx| note_actions::prompt_new_category(window, cx)),
            );

        let list =
            rows.into_iter()
                .zip(counts)
                .enumerate()
                .map(|(ix, ((filter, label, icon), count))| {
                    let is_selected = filter == selected;
                    let named = match &filter {
                        CategoryFilter::Named(name) => Some(name.clone()),
                        _ => None,
                    };
                    let row = h_flex()
                        .id(("category", ix))
                        .mx_1()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .rounded(theme.radius)
                        .cursor_pointer()
                        .text_sm()
                        .when(is_selected, |this| {
                            this.bg(theme.sidebar_accent)
                                .text_color(theme.sidebar_accent_foreground)
                        })
                        .hover(|this| this.bg(theme.list_hover))
                        .child(Icon::new(icon).small().text_color(muted))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .child(div().text_xs().text_color(muted).child(count.to_string()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let filter = filter.clone();
                            this.app
                                .update(cx, |state, cx| state.set_category_filter(filter, cx));
                        }));
                    match named {
                        Some(name) => row
                            .context_menu(move |menu, _, cx| {
                                let rename = name.clone();
                                let delete = name.clone();
                                menu.item(
                                    PopupMenuItem::new(tr(cx, TextKey::RenameCategory))
                                        .icon(Icon::new(Lucide::Pencil))
                                        .on_click(move |_, window, cx| {
                                            note_actions::prompt_rename_category(
                                                rename.clone(),
                                                window,
                                                cx,
                                            );
                                        }),
                                )
                                .item(
                                    PopupMenuItem::new(tr(cx, TextKey::DeleteCategory))
                                        .icon(Icon::new(Lucide::Trash))
                                        .danger()
                                        .on_click(move |_, window, cx| {
                                            note_actions::confirm_delete_category(
                                                delete.clone(),
                                                window,
                                                cx,
                                            );
                                        }),
                                )
                            })
                            .into_any_element(),
                        None => row.into_any_element(),
                    }
                });

        v_flex()
            .flex_none()
            .max_h(ui_rems(220.))
            .child(header)
            .child(
                v_flex()
                    .id("category-list")
                    .pb_2()
                    .gap_0p5()
                    .overflow_y_scrollbar()
                    .children(list),
            )
    }

    /// The `#tags` written in the notes, as search filters. They cannot be
    /// added here, so while there are none the section says how to get one.
    fn render_tags(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (tags, parsed_query) = {
            let state = self.app.read(cx);
            let parsed = SearchQuery::parse(state.search_query());
            (state.tags(), parsed)
        };
        let theme = cx.theme().clone();
        let muted = sidebar_muted(&theme);

        let header = h_flex().px_3().pt_2().pb_1().items_center().child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(muted)
                .child(tr_app(cx, AppText::Tags)),
        );

        let pills: Vec<_> = tags
            .into_iter()
            .enumerate()
            .map(|(ix, (tag, count))| {
                let active = parsed_query.has_tag_filter(&tag);
                let label = SharedString::from(format!("#{tag}"));
                let count_label = SharedString::from(count.to_string());
                let tip: SharedString = tr_app_fmt(
                    cx,
                    if active {
                        AppText::ClearTagFilter
                    } else {
                        AppText::FilterByTag
                    },
                    &[("tag", &tag)],
                )
                .into();
                h_flex()
                    .id(("tag", ix))
                    .max_w_full()
                    .px(ui_rems(7.))
                    .py(ui_rems(2.))
                    .gap_1()
                    .items_center()
                    .rounded_full()
                    .border_1()
                    .cursor_pointer()
                    .text_xs()
                    .when(active, |this| {
                        this.bg(theme.sidebar_accent)
                            .border_color(theme.sidebar_accent_foreground.opacity(0.35))
                            .text_color(theme.sidebar_accent_foreground)
                            .font_medium()
                            .hover(|this| this.bg(theme.sidebar_accent.opacity(0.85)))
                    })
                    .when(!active, |this| {
                        this.bg(theme.secondary)
                            .border_color(theme.border)
                            .text_color(theme.secondary_foreground)
                            .hover(|this| this.bg(theme.list_hover))
                    })
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .child(div().min_w_0().truncate().child(label))
                    .child(
                        div()
                            .flex_none()
                            .text_color(if active {
                                theme.sidebar_accent_foreground.opacity(0.75)
                            } else {
                                theme.muted_foreground
                            })
                            .child(count_label),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_tag_filter(&tag, cx);
                    }))
            })
            .collect();

        let content = if pills.is_empty() {
            div()
                .debug_selector(|| "tags-hint".into())
                .px_3()
                .pb_2()
                .text_xs()
                .text_color(muted)
                .child(tr_app(cx, AppText::TagsHint))
                .into_any_element()
        } else {
            v_flex()
                .id("tag-list")
                .overflow_y_scrollbar()
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .pb_2()
                        .gap_1()
                        .flex_wrap()
                        .children(pills),
                )
                .into_any_element()
        };
        v_flex()
            .flex_none()
            .max_h(ui_rems(136.))
            .child(div().flex_none().h(px(1.)).mx_2().bg(theme.sidebar_border))
            .child(header)
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::actions::FocusSearch;
    use crate::test_app::{TestApp, act_and_type, bounds, close, view};

    #[gpui_kit::test]
    fn without_tags_the_sidebar_says_how_to_get_one(cx: &mut TestAppContext) {
        let app = TestApp::start(&["plain"], cx);
        let window = app.open_main(cx);
        assert!(bounds(window, "tags-hint", cx).is_some());
        app.edit_elsewhere(app.notes[0], "now with a #tag", cx);
        assert!(bounds(window, "tags-hint", cx).is_none());
    }

    #[gpui_kit::test]
    fn the_search_field_follows_the_query(cx: &mut TestAppContext) {
        let app = TestApp::start(&["alpha", "beta"], cx);
        let window = app.open_main(cx);
        let search_of = |window, cx: &mut TestAppContext| {
            view::<MainWindow>(window, cx)
                .read_with(cx, |main, cx| main.search.read(cx).value().to_string())
        };
        let visible = |cx: &TestAppContext| {
            app.state
                .read_with(cx, |state, _| state.visible_notes().count())
        };
        act_and_type(window, FocusSearch, "alpha", cx);
        assert_eq!(visible(cx), 1);

        // The query outlives the window, so a new one must show it.
        close(window, cx);
        let window = app.open_main(cx);
        assert_eq!(search_of(window, cx), "alpha");

        // A new note clears the search so that it is visible.
        app.state.update(cx, |state, cx| {
            state.create_and_select_note(cx);
        });
        cx.run_until_parked();
        assert_eq!(search_of(window, cx), "");
        assert_eq!(visible(cx), 3);
    }
}
