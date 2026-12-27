//! Note and category commands that need a window (file dialogs, confirmation
//! dialogs, menus). Shared by the main window, tiles and quick notes.

use std::rc::Rc;

use floret_core::config::MAX_OWN_COLORS;
use floret_core::i18n::TextKey;
use floret_core::links::markdown_link;
use floret_core::markdown::task_progress;
use floret_core::model::{Note, NoteColor, NoteId};
use floret_platform::window_ext::WindowCapabilities;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable as _, Size, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, App, ClipboardItem, Context, Div, InteractiveElement as _, ParentElement as _, Pixels,
    SharedString, Styled as _, Window, div, px,
};

use crate::actions::{
    CopyMarkdown, DeleteActiveNote, DetachTile, ExportMarkdown, LinkToNote, OpenAsTile,
    ToggleAlwaysAtBottom, ToggleAlwaysOnTop, TogglePinNote,
};
use crate::assets::Lucide;
use crate::state::{AppEvent, AppState, FloretAppGlobal, TileLayer};
use crate::text::{AppText, active_locale, tr, tr_app, tr_app_fmt, tr_fmt, trash_name};
use crate::theme::ui_rems;
use crate::views::color_editor::open_color_editor;
use crate::views::color_palette::{ColorTarget, own_colors};
use crate::views::history::open_version_history;
use crate::views::question::Question;
use crate::views::text_prompt::TextPrompt;
use crate::views::widgets::{
    color_dot, export_file_name, folder_dialog, markdown_open_dialog, markdown_save_dialog,
};

fn update_state<T>(
    cx: &mut App,
    change: impl FnOnce(&mut AppState, &mut Context<AppState>) -> T,
) -> T {
    FloretAppGlobal::state(cx).update(cx, change)
}

/// Asks for confirmation, then moves the notes to the trash.
pub fn confirm_delete_notes(ids: Vec<NoteId>, window: &mut Window, cx: &mut App) {
    // Unsaved text may also rename a note, and it is to come back with it.
    update_state(cx, |state, cx| state.request_flush(cx));
    window.defer(cx, move |window, cx| ask_to_delete(ids, window, cx));
}

fn ask_to_delete(ids: Vec<NoteId>, window: &mut Window, cx: &mut App) {
    let trash = trash_name(active_locale(cx));
    let (title, hint) = if let [id] = ids[..] {
        let Some(note) = FloretAppGlobal::state(cx).read(cx).note(id) else {
            return;
        };
        let title = note.display_title(tr(cx, TextKey::Untitled));
        (
            tr_app_fmt(cx, AppText::DeleteNoteQuestion, &[("title", &title)]),
            AppText::DeletedNoteHint,
        )
    } else {
        (
            tr_app_fmt(cx, AppText::DeleteNotesQuestion, &[("count", &ids.len())]),
            AppText::DeletedNotesHint,
        )
    };
    let question = Question {
        title: title.into(),
        description: tr_app_fmt(cx, hint, &[("trash", &trash)]).into(),
        yes: tr(cx, TextKey::Delete),
        yes_variant: ButtonVariant::Danger,
    };
    question.ask(window, cx, move |cx| {
        update_state(cx, |state, cx| state.delete_notes(&ids, cx));
    });
}

/// Picks Markdown and text files, and imports them as new notes.
pub fn import_markdown(window: &mut Window, cx: &mut App) {
    let dialog = markdown_open_dialog(window, cx);
    cx.spawn(async move |cx| {
        let Some(files) = dialog.pick_files().await else {
            return;
        };
        let paths = files.iter().map(|file| file.path().to_path_buf()).collect();
        cx.update(|cx| crate::commands::open_files(paths, cx));
    })
    .detach();
}

/// Writes notes as Markdown to where the user says: a single one into a file, several into
/// a new folder. That includes text still unsaved in any editor (from the menu or the
/// shortcut alike).
pub fn export_notes(ids: Vec<NoteId>, window: &mut Window, cx: &mut App) {
    // Unsaved text may also rename a note: suggest a file name once the
    // editors have handled the request (deferred work runs after them).
    update_state(cx, |state, cx| state.request_flush(cx));
    window.defer(cx, move |window, cx| match ids[..] {
        [] => {}
        [id] => pick_export_file(id, window, cx),
        _ => pick_export_folder(ids, window, cx),
    });
}

pub fn export_all_notes(window: &mut Window, cx: &mut App) {
    let notes = FloretAppGlobal::state(cx).read(cx).notes();
    let ids = notes.iter().map(|note| note.id).collect();
    export_notes(ids, window, cx);
}

fn pick_export_file(id: NoteId, window: &mut Window, cx: &mut App) {
    let untitled = tr(cx, TextKey::Untitled);
    let note = FloretAppGlobal::state(cx).read(cx).note(id);
    let Some(title) = note.map(|note| note.display_title(untitled)) else {
        return;
    };
    let dialog = markdown_save_dialog(&export_file_name(&title), window, cx);
    cx.spawn(async move |cx| {
        let Some(file) = dialog.save_file().await else {
            return;
        };
        let path = file.path().to_path_buf();
        cx.update(|cx| {
            after_saving(cx, move |state, cx| {
                state.export_markdown_file(id, &path, cx);
            });
        });
    })
    .detach();
}

fn pick_export_folder(ids: Vec<NoteId>, window: &mut Window, cx: &mut App) {
    let dialog = folder_dialog(window);
    cx.spawn(async move |cx| {
        let Some(folder) = dialog.pick_folder().await else {
            return;
        };
        let into = folder.path().to_path_buf();
        cx.update(|cx| {
            after_saving(cx, move |state, cx| state.export_notes(ids, into, cx));
        });
    })
    .detach();
}

/// Has every editor save its text, for example what was typed while a dialog was open, and
/// goes on with `then`.
fn after_saving(cx: &mut App, then: impl FnOnce(&mut AppState, &mut Context<AppState>) + 'static) {
    update_state(cx, |state, cx| state.request_flush(cx));
    cx.defer(move |cx| update_state(cx, then));
}

/// Opens the note as a desktop tile, or closes its tile.
pub fn toggle_tile(id: NoteId, cx: &mut App) {
    if is_tile_open(id, cx) {
        crate::views::tile::close_tile_window(id, cx);
    } else {
        update_state(cx, |state, cx| {
            state.request(AppEvent::RequestOpenTile(id), cx);
        });
    }
}

fn is_tile_open(id: NoteId, cx: &App) -> bool {
    let state = FloretAppGlobal::state(cx).read(cx);
    state.windows.tile_windows.contains_key(&id)
}

/// Puts text on the clipboard and confirms with a toast.
pub fn copy_text(text: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    let message = tr(cx, TextKey::CopiedToClipboard);
    update_state(cx, |state, cx| state.toast(message, false, cx));
}

/// Puts the text of a note on the clipboard, also what is not saved yet.
pub fn copy_note(id: NoteId, cx: &mut App) {
    update_state(cx, |state, cx| state.request_flush(cx));
    cx.defer(move |cx| {
        let note = FloretAppGlobal::state(cx).read(cx).note(id);
        if let Some(text) = note.map(|note| note.body.clone()) {
            copy_text(&text, cx);
        }
    });
}

/// Puts a link to the note on the clipboard, to be pasted into another one.
pub fn copy_link(id: NoteId, cx: &mut App) {
    let state = FloretAppGlobal::state(cx).read(cx);
    if let Some(note) = state.note(id) {
        let title = note.display_title(tr(cx, TextKey::Untitled));
        copy_text(&markdown_link(id, &title), cx);
    }
}

/// Makes another note like this one, with what is not saved yet.
pub fn duplicate_note(id: NoteId, cx: &mut App) {
    after_saving(cx, move |state, cx| {
        state.duplicate_note(id, cx);
        state.want_active_note(cx);
    });
}

/// Lets the user choose what to link the note to, in the main window.
pub fn request_link_picker(id: NoteId, cx: &mut App) {
    // The menu that this is chosen from gives the focus back first, which the list of
    // notes needs.
    cx.defer(move |cx| {
        update_state(cx, |state, cx| {
            state.request(AppEvent::RequestLinkPicker(id), cx);
        });
    });
}

// ----- Menus -------------------------------------------------------------------

/// A menu item that does `act`, and shows the key that does the same to the note of the
/// window, which is that of `action`.
fn item(
    label: &'static str,
    icon: Lucide,
    action: impl Action,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    PopupMenuItem::new(label)
        .icon(Icon::new(icon))
        .action(Box::new(action))
        .on_click(move |_, window, cx| act(window, cx))
}

/// What can be done with notes: with one, or with several of them at once.
pub fn notes_menu(
    menu: PopupMenu,
    ids: Vec<NoteId>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    match ids[..] {
        [id] => note_menu(menu, id, window, cx),
        _ => several_notes_menu(menu, &ids.into(), window, cx),
    }
}

/// Everything that can be done with a note, wherever it is shown.
pub fn note_menu(
    menu: PopupMenu,
    id: NoteId,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    if FloretAppGlobal::state(cx).read(cx).note(id).is_none() {
        return menu;
    }
    let menu = menu.max_h(max_menu_height(window));
    let ids: Rc<[NoteId]> = [id].into();
    let tile_label = if is_tile_open(id, cx) {
        TextKey::CloseTile
    } else {
        TextKey::PinAsTile
    };
    let menu = menu.item(pin_item(&ids, cx)).item(item(
        tr(cx, tile_label),
        Lucide::StickyNote,
        OpenAsTile,
        move |_, cx| toggle_tile(id, cx),
    ));
    let menu = tile_items(menu, id, cx).separator();
    look_items(menu, &ids, window, cx)
        .submenu_with_icon(
            Some(Icon::new(Lucide::ListTodo)),
            tr_app(cx, AppText::Tasks),
            window,
            cx,
            move |menu, _, cx| task_items(menu, id, cx),
        )
        .separator()
        .item(item(
            tr_app(cx, AppText::LinkToNote),
            Lucide::Link,
            LinkToNote,
            move |_, cx| request_link_picker(id, cx),
        ))
        .item(
            PopupMenuItem::new(tr_app(cx, AppText::CopyLink))
                .on_click(move |_, _, cx| copy_link(id, cx)),
        )
        .separator()
        .item(item(
            tr(cx, TextKey::CopyMarkdown),
            Lucide::Copy,
            CopyMarkdown,
            move |_, cx| copy_note(id, cx),
        ))
        .item(
            PopupMenuItem::new(tr_app(cx, AppText::Duplicate))
                .icon(Icon::new(Lucide::CopyPlus))
                .on_click(move |_, _, cx| duplicate_note(id, cx)),
        )
        .item(item(
            tr(cx, TextKey::ExportMarkdown),
            Lucide::Upload,
            ExportMarkdown,
            move |window, cx| export_notes(vec![id], window, cx),
        ))
        .item(
            PopupMenuItem::new(tr_app(cx, AppText::VersionHistory))
                .icon(Icon::new(Lucide::RotateCcwClock))
                .on_click(move |_, window, cx| {
                    open_version_history(id, window, cx);
                }),
        )
        .separator()
        .item(
            item(
                tr(cx, TextKey::DeleteNote),
                Lucide::Trash,
                DeleteActiveNote,
                move |window, cx| confirm_delete_notes(vec![id], window, cx),
            )
            .danger(),
        )
}

fn several_notes_menu(
    menu: PopupMenu,
    ids: &Rc<[NoteId]>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let delete = tr_app_fmt(cx, AppText::DeleteNotes, &[("count", &ids.len())]);
    let (exported, deleted) = (Rc::clone(ids), Rc::clone(ids));
    let menu = menu.item(pin_item(ids, cx)).separator();
    look_items(menu, ids, window, cx)
        .separator()
        .item(
            PopupMenuItem::new(tr(cx, TextKey::ExportMarkdown))
                .icon(Icon::new(Lucide::Upload))
                .on_click(move |_, window, cx| export_notes(exported.to_vec(), window, cx)),
        )
        .separator()
        .item(
            PopupMenuItem::new(delete)
                .icon(Icon::new(Lucide::Trash))
                .danger()
                .on_click(move |_, window, cx| {
                    confirm_delete_notes(deleted.to_vec(), window, cx);
                }),
        )
}

fn pin_item(ids: &Rc<[NoteId]>, cx: &App) -> PopupMenuItem {
    let ids = Rc::clone(ids);
    let (label, icon) = if FloretAppGlobal::state(cx).read(cx).are_pinned(&ids) {
        (TextKey::Unpin, Lucide::PinOff)
    } else {
        (TextKey::Pin, Lucide::Pin)
    };
    item(tr(cx, label), icon, TogglePinNote, move |_, cx| {
        update_state(cx, |state, cx| state.toggle_notes_pinned(&ids, cx));
    })
}

/// What becomes of the window of the note's tile. All of that needs one.
fn tile_items(menu: PopupMenu, id: NoteId, cx: &App) -> PopupMenu {
    let state = FloretAppGlobal::state(cx).read(cx);
    let is_open = is_tile_open(id, cx);
    let frame = state.tile_frame(id);
    let layer = frame.map_or(TileLayer::Normal, |frame| frame.layer);
    let layer_item =
        |label: &'static str, action: Box<dyn Action>, its_layer: TileLayer, next: TileLayer| {
            PopupMenuItem::new(label)
                .action(action)
                .checked(is_open && layer == its_layer)
                .disabled(!is_open)
                .on_click(move |_, _, cx| {
                    update_state(cx, |state, cx| state.set_tile_layer(id, next, cx));
                })
        };
    // Tile layers only where the platform can keep them (see TileLayer).
    let capabilities = WindowCapabilities::current();
    menu.when(state.tile_group(id).is_some(), |menu| {
        menu.item(item(
            tr_app(cx, AppText::DetachTile),
            Lucide::SquareArrowOutUpRight,
            DetachTile,
            move |_, cx| update_state(cx, |state, cx| state.detach_tile(id, None, cx)),
        ))
    })
    .when(capabilities.always_on_top, |menu| {
        menu.item(layer_item(
            tr(cx, TextKey::AlwaysOnTop),
            Box::new(ToggleAlwaysOnTop),
            TileLayer::AlwaysOnTop,
            layer.toggle_on_top(),
        ))
    })
    .when(capabilities.desktop_layer, |menu| {
        menu.item(layer_item(
            tr_app(cx, AppText::AlwaysAtBottom),
            Box::new(ToggleAlwaysAtBottom),
            TileLayer::Desktop,
            layer.toggle_desktop(),
        ))
    })
}

/// The colors and the categories, each in a menu of their own.
fn look_items(
    menu: PopupMenu,
    ids: &Rc<[NoteId]>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let (colored, filed) = (Rc::clone(ids), Rc::clone(ids));
    menu.submenu_with_icon(
        Some(Icon::new(Lucide::Palette)),
        tr(cx, TextKey::ColorLabel),
        window,
        cx,
        move |menu, window, cx| color_items(menu, &colored, window, cx),
    )
    .submenu_with_icon(
        Some(Icon::new(Lucide::Folder)),
        tr(cx, TextKey::MoveToCategory),
        window,
        cx,
        move |menu, window, cx| category_items(menu, &filed, window, cx),
    )
}

/// What can be done with the tasks of a note without going to their lines.
fn task_items(menu: PopupMenu, id: NoteId, cx: &App) -> PopupMenu {
    let menu = menu.item(
        PopupMenuItem::new(tr_app(cx, AppText::AddTaskMenu))
            .icon(Icon::new(Lucide::Plus))
            .on_click(move |_, window, cx| prompt_new_task(id, window, cx)),
    );
    done_task_items(menu, id, cx)
}

/// Whether there is something to do for [`done_task_items`].
pub fn has_done_tasks(id: NoteId, cx: &App) -> bool {
    let note = FloretAppGlobal::state(cx).read(cx).note(id);
    note.is_some_and(|note| task_progress(&note.body).done > 0)
}

/// What can be done with the tasks that are done.
pub fn done_task_items(menu: PopupMenu, id: NoteId, cx: &App) -> PopupMenu {
    let is_disabled = !has_done_tasks(id, cx);
    let item = |text, icon, act: fn(&mut AppState, NoteId, &mut Context<AppState>)| {
        PopupMenuItem::new(tr_app(cx, text))
            .icon(Icon::new(icon))
            .disabled(is_disabled)
            .on_click(move |_, _, cx| update_state(cx, |state, cx| act(state, id, cx)))
    };
    menu.item(item(
        AppText::ClearDoneTasks,
        Lucide::ListX,
        AppState::clear_done_tasks,
    ))
    .item(item(
        AppText::UntickTasks,
        Lucide::ListRestart,
        AppState::untick_tasks,
    ))
}

/// Asks for a task to be added to a note, wherever that is shown.
fn prompt_new_task(id: NoteId, window: &mut Window, cx: &mut App) {
    let prompt = TextPrompt {
        title: tr_app(cx, AppText::AddTask).into(),
        placeholder: tr_app(cx, AppText::NewTask),
        ok: tr(cx, TextKey::Create),
        initial: String::new(),
        may_be_blank: false,
    };
    prompt.ask(window, cx, move |text, cx| {
        update_state(cx, |state, cx| {
            state.add_task(id, None, text.to_owned(), cx);
        });
        Ok(())
    });
}

/// The note's category as a button that opens the menu to change it, for the
/// header of a window. Where room is short the name is cut off, down to the
/// icon, so a long one cannot push the controls after it out of the window.
/// How wide it gets otherwise is the caller's to limit.
pub fn category_button(note: &Note, size: Size, cx: &App) -> Div {
    let ids: Rc<[NoteId]> = [note.id].into();
    let label: SharedString = if note.category.is_empty() {
        tr(cx, TextKey::Uncategorized).into()
    } else {
        note.category.clone().into()
    };
    div()
        .debug_selector(|| "note-category".into())
        .min_w(ui_rems(28.))
        .child(
            Button::new("note-category")
                .icon(Lucide::Folder)
                .label(label)
                .ghost()
                .with_size(size)
                .tooltip(tr(cx, TextKey::MoveToCategory))
                .dropdown_menu(move |menu, window, cx| category_items(menu, &ids, window, cx)),
        )
}

/// How high the menu can get in `window`, for one that scrolls if that is not
/// enough: menus keep 8 px off the window's edges and have a border.
fn max_menu_height(window: &Window) -> Pixels {
    window.viewport_size().height - px(18.)
}

/// What all of these notes have in common, if they do.
fn common<T: PartialEq>(ids: &[NoteId], cx: &App, read: impl Fn(&Note) -> T) -> Option<T> {
    let state = FloretAppGlobal::state(cx).read(cx);
    let mut values = ids.iter().filter_map(|id| state.note(*id)).map(read);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

/// The ready-made colors, those the user made and a way to make another one.
fn color_items(menu: PopupMenu, ids: &Rc<[NoteId]>, window: &Window, cx: &App) -> PopupMenu {
    let current = common(ids, cx, |note| note.color);
    let item = |color: NoteColor| {
        let name: SharedString = match color {
            NoteColor::Custom(code) => code.to_string().into(),
            preset => tr(cx, preset.into()).into(),
        };
        let (label, ids) = (name.clone(), Rc::clone(ids));
        PopupMenuItem::element(move |_, cx| {
            h_flex()
                .gap_2()
                .child(color_dot(color, ui_rems(10.), cx))
                .child(label.clone())
        })
        .accessibility_label(name)
        .checked(current == Some(color))
        .on_click(move |_, _, cx| {
            update_state(cx, |state, cx| state.color_notes(&ids, color, cx));
        })
    };
    let menu = menu.scrollable(true).max_h(max_menu_height(window));
    let menu = NoteColor::PRESETS
        .into_iter()
        .fold(menu, |menu, color| menu.item(item(color)))
        .separator();
    let menu = own_colors(current.unwrap_or_default(), MAX_OWN_COLORS, cx)
        .into_iter()
        .fold(menu, |menu, own| menu.item(item(NoteColor::Custom(own))));
    // The colors are tried out on the note while one is made, which has to be a single one.
    let [id] = ids[..] else {
        return menu;
    };
    menu.item(
        PopupMenuItem::new(tr_app(cx, AppText::CustomColorMenu))
            .icon(Icon::new(Lucide::Palette))
            .on_click(move |_, window, cx| {
                open_color_editor(ColorTarget::Note(id), window, cx);
            }),
    )
}

/// "Uncategorized" and every category, the one that the notes are in checked, then a way
/// to add one.
fn category_items(menu: PopupMenu, ids: &Rc<[NoteId]>, window: &Window, cx: &App) -> PopupMenu {
    let current = common(ids, cx, |note| note.category.clone());
    let item = |label: SharedString, name: String| {
        let ids = Rc::clone(ids);
        PopupMenuItem::new(label)
            .checked(current.as_ref() == Some(&name))
            .on_click(move |_, _, cx| {
                update_state(cx, |state, cx| state.file_notes(&ids, &name, cx));
            })
    };
    let menu = menu
        .scrollable(true)
        .max_h(max_menu_height(window))
        .item(item(tr(cx, TextKey::Uncategorized).into(), String::new()))
        .separator();
    let categories = FloretAppGlobal::state(cx).read(cx).categories();
    let new = Rc::clone(ids);
    categories
        .iter()
        .map(|name| name.as_str().to_owned())
        .fold(menu, |menu, name| {
            menu.item(item(name.clone().into(), name))
        })
        .separator()
        .item(
            PopupMenuItem::new(tr_app(cx, AppText::NewCategoryMenu))
                .icon(Icon::new(Lucide::FolderPlus))
                .on_click(move |_, window, cx| {
                    prompt_category_for_notes(Rc::clone(&new), window, cx);
                }),
        )
}

// ----- Categories --------------------------------------------------------------

/// Asks for a name and files the notes under that category, creating it if
/// there is none by that name.
pub fn prompt_category_for_notes(ids: Rc<[NoteId]>, window: &mut Window, cx: &mut App) {
    new_category_prompt(cx).ask(window, cx, move |name, cx| {
        update_state(cx, |state, cx| state.file_notes_under(&ids, name, cx))
    });
}

fn new_category_prompt(cx: &App) -> TextPrompt {
    TextPrompt {
        title: tr(cx, TextKey::NewCategory).into(),
        placeholder: tr(cx, TextKey::CategoryNamePlaceholder),
        ok: tr(cx, TextKey::Create),
        initial: String::new(),
        may_be_blank: false,
    }
}

/// Asks for a name and creates a category.
pub fn prompt_new_category(window: &mut Window, cx: &mut App) {
    new_category_prompt(cx).ask(window, cx, |name, cx| {
        update_state(cx, |state, cx| state.create_category(name, cx)).map(drop)
    });
}

/// Asks for a new name and renames `old`.
pub fn prompt_rename_category(old: String, window: &mut Window, cx: &mut App) {
    let prompt = TextPrompt {
        title: tr(cx, TextKey::RenameCategory).into(),
        ok: tr(cx, TextKey::Rename),
        initial: old.clone(),
        ..new_category_prompt(cx)
    };
    prompt.ask(window, cx, move |new, cx| {
        update_state(cx, |state, cx| state.rename_category(&old, new, cx))
    });
}

/// Asks for confirmation, then deletes the category (its notes become
/// uncategorized).
pub fn confirm_delete_category(name: String, window: &mut Window, cx: &mut App) {
    let question = Question {
        title: tr(cx, TextKey::DeleteCategory).into(),
        description: tr_fmt(cx, TextKey::DeleteCategoryConfirm, &[("name", &name)]).into(),
        yes: tr(cx, TextKey::Delete),
        yes_variant: ButtonVariant::Danger,
    };
    question.ask(window, cx, move |cx| {
        update_state(cx, |state, cx| state.delete_category(&name, cx));
    });
}
