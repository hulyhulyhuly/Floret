//! What is next to the notes to find them: the search, the categories and the tags. The
//! list itself is in [`super::note_list`].
//!
//! However many categories and tags there are, most of the height is for the list. They
//! scroll in their part of it, and can be folded.

use floret_core::i18n::TextKey;
use floret_core::search::{SearchQuery, toggle_tag_in_query};
use floret_core::session::Session;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
    transparent_black,
};

use super::MainWindow;
use crate::assets::Lucide;
use crate::library::CategoryFilter;
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::{sidebar_muted, ui_rems};
use crate::views::dragged_notes::DraggedNotes;
use crate::views::note_actions;
use crate::views::roving::RovingFocus;

/// How much of the sidebar's height the categories and the tags take at most.
const CATEGORIES_SHARE: f32 = 0.28;
const TAGS_SHARE: f32 = 0.16;

/// A part of the sidebar that can be folded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Categories,
    Tags,
}

impl Section {
    const fn is_folded(self, session: &Session) -> bool {
        match self {
            Self::Categories => session.are_categories_folded,
            Self::Tags => session.are_tags_folded,
        }
    }

    const fn toggle(self, session: &mut Session) {
        match self {
            Self::Categories => session.are_categories_folded = !session.are_categories_folded,
            Self::Tags => session.are_tags_folded = !session.are_tags_folded,
        }
    }

    fn keys(self, window: &mut MainWindow) -> &mut RovingFocus {
        match self {
            Self::Categories => &mut window.category_keys,
            Self::Tags => &mut window.tag_keys,
        }
    }
}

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

    fn set_category(&mut self, filter: CategoryFilter, cx: &mut Context<Self>) {
        self.app
            .update(cx, |state, cx| state.set_category_filter(filter, cx));
    }

    pub(super) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let line = || div().flex_none().h(px(1.)).mx_2().bg(theme.sidebar_border);
        v_flex()
            .size_full()
            .min_h_0()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .capture_key_down(cx.listener(Self::on_search_key))
                    .child(
                        Input::new(&self.search).small().cleanable(true).prefix(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(theme.muted_foreground),
                        ),
                    ),
            )
            .child(self.render_categories(cx))
            .child(line())
            .child(self.render_tags(cx))
            .child(line())
            .child(self.render_note_list(cx))
    }

    fn on_search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key == "down" && !keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.go_to_list(window, cx);
        }
    }

    /// The name of a section, which folds it.
    fn render_section_name(&self, section: Section, cx: &mut Context<Self>) -> Button {
        let (id, name) = match section {
            Section::Categories => ("fold-categories", tr(cx, TextKey::Categories)),
            Section::Tags => ("fold-tags", tr_app(cx, AppText::Tags)),
        };
        let (icon, hint) = if section.is_folded(self.app.read(cx).session()) {
            (Lucide::ChevronRight, AppText::ShowSection)
        } else {
            (Lucide::ChevronDown, AppText::HideSection)
        };
        Button::new(id)
            .icon(icon)
            .label(name)
            .ghost()
            .xsmall()
            .font_semibold()
            .text_color(sidebar_muted(cx.theme()))
            .tooltip(tr_app(cx, hint))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.app.update(cx, |state, cx| {
                    state.rearrange(|session| section.toggle(session), cx);
                });
            }))
    }

    /// Lets the arrow keys go through the rows of a section.
    fn on_section_key(
        section: Section,
        cx: &Context<Self>,
    ) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event, window, cx| {
            if section.keys(this).on_key_down(event, window, cx).is_some() {
                cx.stop_propagation();
                cx.notify();
            }
        })
    }

    fn render_categories(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let is_folded = Section::Categories.is_folded(state.session());
        // What is chosen can be seen all the same.
        let chosen: Option<SharedString> = match state.category_filter() {
            CategoryFilter::Uncategorized => Some(tr(cx, TextKey::Uncategorized).into()),
            CategoryFilter::Named(name) => Some(name.clone().into()),
            CategoryFilter::All => None,
        };
        let header = h_flex()
            .flex_none()
            .pl_1()
            .pr_3()
            .py_1()
            .gap_1()
            .items_center()
            .child(self.render_section_name(Section::Categories, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .children(chosen.filter(|_| is_folded)),
            )
            .child(
                Button::new("category-add")
                    .icon(Lucide::FolderPlus)
                    .ghost()
                    .xsmall()
                    .tooltip(tr(cx, TextKey::NewCategory))
                    .on_click(|_, window, cx| note_actions::prompt_new_category(window, cx)),
            );
        v_flex()
            .debug_selector(|| "categories".into())
            .flex_none()
            .max_h(relative(CATEGORIES_SHARE))
            .child(header)
            .when(!is_folded, |this| this.child(self.render_category_list(cx)))
    }

    fn render_category_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let selected = state.category_filter().clone();
        let named = state.categories().iter().map(|name| {
            let name = name.as_str();
            (
                CategoryFilter::Named(name.to_owned()),
                SharedString::from(name.to_owned()),
                Lucide::Folder,
            )
        });
        let rows: Vec<_> = [
            (
                CategoryFilter::All,
                tr(cx, TextKey::AllNotes).into(),
                Lucide::Files,
            ),
            (
                CategoryFilter::Uncategorized,
                tr(cx, TextKey::Uncategorized).into(),
                Lucide::Inbox,
            ),
        ]
        .into_iter()
        .chain(named)
        .map(|(filter, label, icon)| {
            let count = state.count_in(&filter);
            (filter, label, icon, count)
        })
        .collect();
        let handles = self.category_keys.handles(rows.len(), cx);
        let theme = cx.theme().clone();
        let muted = sidebar_muted(&theme);

        let rows = rows.into_iter().zip(handles).enumerate();
        let rows = rows.map(|(ix, ((filter, label, icon, count), focus))| {
            let is_selected = filter == selected;
            let ring = theme.ring;
            // Where notes can be dropped.
            let category = filter.as_query().map(str::to_owned);
            let named = category.clone().filter(|name| !name.is_empty());
            let row = h_flex()
                .id(("category", ix))
                .debug_selector(move || format!("category-{ix}"))
                .track_focus(&focus)
                .mx_1()
                .px_2()
                .py_0p5()
                .gap_2()
                .items_center()
                .rounded(theme.radius)
                .border_1()
                .border_color(transparent_black())
                .focus_visible(|this| this.border_color(ring))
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
                    this.set_category(filter.clone(), cx);
                }))
                .when_some(category, |this, category| {
                    this.drag_over::<DraggedNotes>(|style, _, _, cx| {
                        style.bg(cx.theme().drop_target)
                    })
                    .on_drop(cx.listener(
                        move |this, dragged: &DraggedNotes, _, cx| {
                            this.app.update(cx, |state, cx| {
                                state.file_notes(&dragged.ids, &category, cx);
                            });
                        },
                    ))
                });
            match named {
                Some(name) => row
                    .context_menu(move |menu, _, cx| category_menu(menu, &name, cx))
                    .into_any_element(),
                None => row.into_any_element(),
            }
        });
        v_flex()
            .id("category-list")
            .pb_1()
            .overflow_y_scrollbar()
            .on_key_down(Self::on_section_key(Section::Categories, cx))
            .children(rows)
    }

    /// The `#tags` written in the notes, as search filters. They cannot be
    /// added here, so while there are none the section says how to get one.
    fn render_tags(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let is_folded = Section::Tags.is_folded(state.session());
        let has_tags = state.tags().next().is_some();
        let header = h_flex()
            .flex_none()
            .px_1()
            .py_1()
            .child(self.render_section_name(Section::Tags, cx));
        let section = v_flex()
            .debug_selector(|| "tags".into())
            .flex_none()
            .max_h(relative(TAGS_SHARE))
            .child(header);
        if is_folded {
            section
        } else if has_tags {
            section.child(self.render_tag_list(cx))
        } else {
            section.child(
                div()
                    .debug_selector(|| "tags-hint".into())
                    .px_3()
                    .pb_2()
                    .text_xs()
                    .text_color(sidebar_muted(cx.theme()))
                    .child(tr_app(cx, AppText::TagsHint)),
            )
        }
    }

    fn render_tag_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let query = SearchQuery::parse(state.search_query());
        let tags = state.tags().map(|(tag, count)| (tag.to_owned(), count));
        let tags: Vec<_> = tags.collect();
        let handles = self.tag_keys.handles(tags.len(), cx);
        let theme = cx.theme().clone();

        let pills = tags.into_iter().zip(handles).enumerate();
        let pills = pills.map(|(ix, ((tag, count), focus))| {
            let is_active = query.has_tag_filter(&tag);
            let label = SharedString::from(format!("#{tag}"));
            let hint = if is_active {
                AppText::ClearTagFilter
            } else {
                AppText::FilterByTag
            };
            let hint: SharedString = tr_app_fmt(cx, hint, &[("tag", &tag)]).into();
            let count_color = if is_active {
                theme.sidebar_accent_foreground.opacity(0.75)
            } else {
                theme.muted_foreground
            };
            let ring = theme.ring;
            h_flex()
                .id(("tag", ix))
                .debug_selector(move || format!("tag-{ix}"))
                .track_focus(&focus)
                .max_w_full()
                .px(ui_rems(7.))
                .gap_1()
                .items_center()
                .rounded_full()
                .border_1()
                .cursor_pointer()
                .text_xs()
                .when(is_active, |this| {
                    this.bg(theme.sidebar_accent)
                        .border_color(theme.sidebar_accent_foreground.opacity(0.35))
                        .text_color(theme.sidebar_accent_foreground)
                        .font_medium()
                        .hover(|this| this.bg(theme.sidebar_accent.opacity(0.85)))
                })
                .when(!is_active, |this| {
                    this.bg(theme.secondary)
                        .border_color(theme.border)
                        .text_color(theme.secondary_foreground)
                        .hover(|this| this.bg(theme.list_hover))
                })
                .focus_visible(|this| this.border_color(ring))
                .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
                .child(div().min_w_0().truncate().child(label))
                .child(
                    div()
                        .flex_none()
                        .text_color(count_color)
                        .child(count.to_string()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_tag_filter(&tag, cx)))
        });
        v_flex()
            .id("tag-list")
            .overflow_y_scrollbar()
            .on_key_down(Self::on_section_key(Section::Tags, cx))
            .child(
                h_flex()
                    .w_full()
                    .px_2()
                    .pb_2()
                    .gap_1()
                    .flex_wrap()
                    .children(pills),
            )
    }
}

fn category_menu(menu: PopupMenu, name: &str, cx: &App) -> PopupMenu {
    let (rename, delete) = (name.to_owned(), name.to_owned());
    menu.item(
        PopupMenuItem::new(tr(cx, TextKey::RenameCategory))
            .icon(Icon::new(Lucide::Pencil))
            .on_click(move |_, window, cx| {
                note_actions::prompt_rename_category(rename.clone(), window, cx);
            }),
    )
    .item(
        PopupMenuItem::new(tr(cx, TextKey::DeleteCategory))
            .icon(Icon::new(Lucide::Trash))
            .danger()
            .on_click(move |_, window, cx| {
                note_actions::confirm_delete_category(delete.clone(), window, cx);
            }),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, size};

    use super::*;
    use crate::actions::FocusSearch;
    use crate::test_app::{TestApp, act_and_type, bounds, click, close, drag, press, resize, view};
    use crate::views::main_window::layout::MIN_SIZE;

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

    #[gpui_kit::test]
    fn most_of_the_height_is_for_the_notes(cx: &mut TestAppContext) {
        let tags: Vec<_> = (0..40).map(|n| format!("#a-rather-long-tag-{n}")).collect();
        let app = TestApp::start(&["one", "two", "three", &tags.join(" ")], cx);
        app.state.update(cx, |state, cx| {
            for n in 0..20 {
                let name = format!("Category {n}");
                state.create_category(&name, cx).expect("a category");
            }
        });
        let window = app.open_main(cx);
        for (scale, height) in [(1., MIN_SIZE.height), (1., 720.), (1.5, 720.), (2., 1000.)] {
            app.zoom(scale, cx);
            resize(window, size(px(1200.), px(height)), cx);
            let sidebar = bounds(window, "sidebar", cx).expect("drawn");
            let list = bounds(window, "note-list", cx).expect("drawn");
            let share = list.size.height / sidebar.size.height;
            assert!(share > 0.4, "{share} of {height} at {scale}");
            assert_eq!(list.bottom(), sidebar.bottom());
        }
    }

    #[gpui_kit::test]
    fn sections_stay_folded(cx: &mut TestAppContext) {
        let app = TestApp::start(&["with a #tag"], cx);
        let window = app.open_main(cx);
        let is_shown = |window, part, cx: &mut TestAppContext| bounds(window, part, cx).is_some();
        for (section, row) in [("categories", "category-0"), ("tags", "tag-0")] {
            assert!(is_shown(window, row, cx));
            let name = bounds(window, section, cx).expect("drawn");
            click(window, name.origin + gpui_kit::point(px(30.), px(14.)), cx);
            cx.run_until_parked();
            assert!(!is_shown(window, row, cx), "{section}");
        }
        close(window, cx);
        let window = app.open_main(cx);
        assert!(is_shown(window, "categories", cx));
        assert!(!is_shown(window, "category-0", cx) && !is_shown(window, "tag-0", cx));
    }

    #[gpui_kit::test]
    fn notes_can_be_dragged_into_a_category(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two"], cx);
        app.state.update(cx, |state, cx| {
            state.create_category("Work", cx).expect("a category");
        });
        let window = app.open_main(cx);
        let row: &'static str = format!("row-{}", app.notes[0]).leak();
        let drop_on = |category, cx: &mut TestAppContext| {
            let from = bounds(window, row, cx).expect("drawn").center();
            let to = bounds(window, category, cx).expect("drawn").center();
            drag(window, from, to, cx);
            app.on_disk(app.notes[0]).category
        };
        assert_eq!(drop_on("category-2", cx), "Work");
        assert_eq!(
            drop_on("category-0", cx),
            "Work",
            "all notes are no category"
        );
        assert_eq!(drop_on("category-1", cx), "");
        assert_eq!(app.active(cx), app.notes[1], "nobody has clicked on it");
    }

    #[gpui_kit::test]
    fn keys_choose_a_category_and_a_tag(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one #a", "two #b"], cx);
        app.state.update(cx, |state, cx| {
            state.file_notes(&[app.notes[0]], "Work", cx);
        });
        let window = app.open_main(cx);
        let press_all = |keys: &[&str], cx: &mut TestAppContext| {
            for key in keys {
                press(window, key, cx);
                cx.run_until_parked();
            }
            app.state.read_with(cx, |state, _| {
                (
                    state.category_filter().clone(),
                    state.search_query().to_owned(),
                )
            })
        };
        cx.dispatch_action(window, FocusSearch);
        // The name of the section, the button to add one, and the rows.
        let work = CategoryFilter::Named("Work".to_owned());
        let (category, _) = press_all(&["tab", "tab", "tab", "down", "down", "enter"], cx);
        assert_eq!(category, work);
        let (category, query) = press_all(&["tab", "tab", "right", "space"], cx);
        assert_eq!((category, query.as_str()), (work, "#b"));
        // Tab leads to where one was.
        let (category, _) = press_all(&["shift-tab", "shift-tab", "home", "enter"], cx);
        assert_eq!(category, CategoryFilter::All);
    }
}
