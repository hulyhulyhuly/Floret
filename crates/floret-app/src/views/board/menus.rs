//! The menus of the board, of its cards, frames and lines, and what they ask for.

use floret_core::boards::FrameId;
use floret_core::model::NoteId;
use gpui_kit::component::Icon;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ClickEvent, Context, Entity, Window};

use super::changes::frame_around;
use super::drag::card_around;
use super::scene::Target;
use super::{BoardEvent, BoardView};
use crate::actions::PasteOnBoard;
use crate::assets::Lucide;
use crate::text::{AppText, tr_app};
use crate::views::note_actions::notes_menu;
use crate::views::text_prompt::TextPrompt;

/// A handler of a menu item that does something with the board.
pub(super) fn act(
    view: &Entity<BoardView>,
    does: impl Fn(&mut BoardView, &mut Window, &mut Context<BoardView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let view = view.downgrade();
    move |_, window, cx| {
        view.update(cx, |this, cx| does(this, window, cx)).ok();
    }
}

/// The menu for what the right button was pressed on.
pub(super) fn board_menu(
    menu: PopupMenu,
    view: &Entity<BoardView>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let (target, place) = view.read(cx).menu_target;
    match target {
        Target::Board => ground_items(menu, view, place, cx),
        Target::Card(note) | Target::CardCorner(note) | Target::Dot(note, _) => {
            card_items(menu, view, note, window, cx)
        }
        Target::Frame(frame) | Target::FrameCorner(frame) => frame_items(menu, view, frame, cx),
        Target::Line(from, to) => line_items(menu, view, (from, to), cx),
    }
}

fn ground_items(
    menu: PopupMenu,
    view: &Entity<BoardView>,
    place: (f32, f32),
    cx: &App,
) -> PopupMenu {
    let is_empty = view.read(cx).scene.cards.is_empty();
    menu.item(
        PopupMenuItem::new(tr_app(cx, AppText::NewNoteHere))
            .icon(Icon::new(Lucide::SquarePen))
            .on_click(act(view, move |this, _, cx| {
                this.new_note(card_around(place), None, cx);
            })),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::PasteOnBoard))
            .icon(Icon::new(Lucide::ClipboardPaste))
            .action(Box::new(PasteOnBoard))
            .on_click(act(view, move |this, _, cx| this.paste(place, cx))),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::AddNotesToBoard))
            .icon(Icon::new(Lucide::ListPlus))
            .on_click(act(view, |_, _, cx| cx.emit(BoardEvent::ChooseNotes))),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::AddListToBoard))
            .on_click(act(view, |this, _, cx| this.add_listed_notes(cx))),
    )
    .separator()
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::NewFrame))
            .icon(Icon::new(Lucide::SquareDashed))
            .on_click(act(view, move |this, window, cx| {
                this.add_frame(frame_around(place), window, cx);
            })),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::TidyUpBoard))
            .icon(Icon::new(Lucide::Network))
            .disabled(is_empty)
            .on_click(act(view, |this, _, cx| this.tidy_up(cx))),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::ZoomToFit))
            .icon(Icon::new(Lucide::Maximize))
            .disabled(is_empty)
            .on_click(act(view, |this, _, cx| this.fit(cx))),
    )
}

/// What can be done to the card, and then to its note. If it is one of several that are
/// selected, it is about all of them.
fn card_items(
    menu: PopupMenu,
    view: &Entity<BoardView>,
    note: NoteId,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let this = view.read(cx);
    let is_one_of_several = this.is_one_of_several(Target::Card(note));
    let notes = if is_one_of_several {
        this.selected_notes().to_vec()
    } else {
        vec![note]
    };
    let is_whole = this.are_whole(&notes);
    let missing_links = this.missing_links(note, cx);
    let shares_window = this.app.read(cx).tile_group(note).is_some();
    let fitted = notes.clone();
    let show_whole = PopupMenuItem::new(tr_app(cx, AppText::ShowWholeCard))
        .icon(Icon::new(Lucide::Scaling))
        .checked(is_whole)
        .on_click(act(view, move |this, _, cx| {
            this.toggle_whole_cards(&fitted, cx);
        }));
    let several = |menu: PopupMenu| {
        menu.item(
            PopupMenuItem::new(tr_app(cx, AppText::TidyUpBoard))
                .icon(Icon::new(Lucide::Network))
                .on_click(act(view, |this, _, cx| this.tidy_up(cx))),
        )
    };
    let single = |menu: PopupMenu| {
        menu.item(
            PopupMenuItem::new(tr_app(cx, AppText::EditCard))
                .icon(Icon::new(Lucide::PencilLine))
                .on_click(act(view, move |this, _, cx| this.edit_note(note, cx))),
        )
        .item(
            PopupMenuItem::new(tr_app(cx, AppText::OpenInEditor))
                .icon(Icon::new(Lucide::AppWindow))
                .on_click(act(view, move |_, _, cx| {
                    cx.emit(BoardEvent::OpenNote(note));
                })),
        )
        .when(missing_links > 0, |menu| {
            menu.item(
                PopupMenuItem::new(tr_app(cx, AppText::AddLinkedToBoard))
                    .icon(Icon::new(Lucide::Waypoints))
                    .on_click(act(view, move |this, _, cx| this.add_linked(note, cx))),
            )
        })
        .when(shares_window, |menu| {
            menu.item(
                PopupMenuItem::new(tr_app(cx, AppText::TilesToFrame))
                    .icon(Icon::new(Lucide::Rows2))
                    .on_click(act(view, move |this, window, cx| {
                        this.frame_tile_window(note, window, cx);
                    })),
            )
        })
    };
    let menu = if is_one_of_several {
        several(menu)
    } else {
        single(menu)
    };
    let menu = menu
        .item(show_whole)
        .item(
            PopupMenuItem::new(tr_app(cx, AppText::FrameSelection))
                .icon(Icon::new(Lucide::SquareDashed))
                .on_click(act(view, |this, window, cx| {
                    this.frame_selection(window, cx);
                })),
        )
        .item(
            PopupMenuItem::new(tr_app(cx, AppText::TakeOffBoard))
                .icon(Icon::new(Lucide::Close))
                .on_click(act(view, |this, _, cx| this.remove_selection(cx))),
        );
    notes_menu(menu.separator(), notes, window, cx)
}

fn frame_items(menu: PopupMenu, view: &Entity<BoardView>, frame: FrameId, cx: &App) -> PopupMenu {
    let is_empty = view.read(cx).notes_in(frame).is_empty();
    menu.item(
        PopupMenuItem::new(tr_app(cx, AppText::RenameFrame))
            .icon(Icon::new(Lucide::Pencil))
            .on_click(act(view, move |this, window, cx| {
                this.prompt_frame_title(frame, window, cx);
            })),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::TidyUpBoard))
            .icon(Icon::new(Lucide::Network))
            .disabled(is_empty)
            .on_click(act(view, |this, _, cx| this.tidy_up(cx))),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::FrameToTiles))
            .icon(Icon::new(Lucide::Rows2))
            .disabled(is_empty)
            .on_click(act(view, move |this, _, cx| {
                this.open_in_one_window(frame, cx);
            })),
    )
    .separator()
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::RemoveFrame))
            .icon(Icon::new(Lucide::Close))
            .on_click(act(view, |this, _, cx| this.remove_selection(cx))),
    )
}

fn line_items(
    menu: PopupMenu,
    view: &Entity<BoardView>,
    line: (NoteId, NoteId),
    cx: &App,
) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(tr_app(cx, AppText::EditLinkLabel))
            .icon(Icon::new(Lucide::Pencil))
            .on_click(act(view, move |this, window, cx| {
                this.prompt_link_label(line, window, cx);
            })),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::RemoveLink))
            .icon(Icon::new(Lucide::Close))
            .on_click(act(view, |this, _, cx| this.remove_selection(cx))),
    )
}

impl BoardView {
    pub(super) fn prompt_frame_title(
        &mut self,
        frame: FrameId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(initial) = self.scene.frame(frame).map(|frame| frame.title.clone()) else {
            return;
        };
        let prompt = TextPrompt {
            title: tr_app(cx, AppText::FrameTitle).into(),
            placeholder: "",
            ok: tr_app(cx, AppText::Save),
            initial,
            may_be_blank: true,
        };
        let view = cx.entity().downgrade();
        prompt.ask(window, cx, move |title, cx| {
            let rename = |this: &mut Self, cx: &mut Context<Self>| {
                this.change_name(|board| board.rename_frame(frame, title), cx)
            };
            // With the view gone, there is no frame to rename any more.
            view.update(cx, rename).unwrap_or(Ok(()))
        });
    }

    pub(super) fn prompt_link_label(
        &mut self,
        line: (NoteId, NoteId),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.scene.line(line).map(|line| line.link.clone()) else {
            return;
        };
        let prompt = TextPrompt {
            title: tr_app(cx, AppText::EditLinkLabel)
                .trim_end_matches('…')
                .into(),
            placeholder: tr_app(cx, AppText::LinkLabel),
            ok: tr_app(cx, AppText::Save),
            initial: link.label.clone().unwrap_or_default(),
            may_be_blank: true,
        };
        let app = self.app.clone();
        prompt.ask(window, cx, move |label, cx| {
            app.update(cx, |state, cx| state.label_link(&link, label, cx))
        });
    }
}
