//! Notes that are made of what comes from other programs: pasted, or dropped as files.

use std::path::PathBuf;

use floret_core::model::NoteId;
use gpui_kit::{Context, ExternalPaths, Focusable as _, Window};

use super::BoardView;
use crate::actions::PasteOnBoard;
use crate::text::{AppText, tr_app, tr_app_fmt};
use crate::views::clipboard::{Copied, copied};

impl BoardView {
    /// Where the pointer is on the board, or else the middle of what is in sight.
    pub(super) fn on_paste(
        &mut self,
        _: &PasteOnBoard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewport = self.viewport(cx);
        let pointer = window.mouse_position();
        let near = if self.bounds.contains(&pointer) {
            viewport.to_board(pointer)
        } else {
            viewport.in_sight().center()
        };
        self.paste(near, cx);
    }

    /// Makes a note of what is on the clipboard, with a card as close to `near` as there is
    /// room.
    pub(super) fn paste(&mut self, near: (f32, f32), cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        let body = match item.as_ref().and_then(copied) {
            Some(Copied::Text(text)) => text.replace("\r\n", "\n"),
            Some(Copied::Image(bytes, ext)) => {
                let path = self
                    .app
                    .update(cx, |state, cx| state.save_pasted_image(&bytes, ext, cx));
                let Some(path) = path else {
                    return;
                };
                format!("![]({path})")
            }
            Some(Copied::UnknownImage) => {
                let reason = tr_app(cx, AppText::ImageFormatUnsupported);
                let message = tr_app_fmt(cx, AppText::ImageSaveFailed, &[("error", &reason)]);
                self.app
                    .update(cx, |state, cx| state.toast(message, true, cx));
                return;
            }
            Some(Copied::Files(files)) => {
                self.add_files(files, near, cx);
                return;
            }
            None => {
                let message = tr_app(cx, AppText::NothingToPaste);
                self.app
                    .update(cx, |state, cx| state.toast(message, false, cx));
                return;
            }
        };
        let note = self
            .app
            .update(cx, |state, cx| state.create_note_of(&body, cx));
        if let Some(note) = note {
            self.add_new_notes(&[note], near, cx);
        }
    }

    pub(super) fn on_files_dropped(
        &mut self,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let near = self.viewport(cx).to_board(window.mouse_position());
        window.focus(&self.focus_handle(cx), cx);
        self.add_files(files.paths().to_vec(), near, cx);
    }

    /// Makes a note of every file.
    fn add_files(&self, files: Vec<PathBuf>, near: (f32, f32), cx: &mut Context<Self>) {
        let imported = self
            .app
            .update(cx, |state, cx| state.import_files(files, cx));
        cx.spawn(async move |this, cx| {
            let notes = imported.await;
            this.update(cx, |this, cx| this.add_new_notes(&notes, near, cx))
                .ok();
        })
        .detach();
    }

    /// Puts notes on the board that have only just been made. An image can be seen as a whole
    /// from the start.
    fn add_new_notes(&mut self, notes: &[NoteId], near: (f32, f32), cx: &mut Context<Self>) {
        self.store_moves(cx);
        let steps = self.app.read(cx).board_steps();
        self.add_notes_near(notes, near, cx);
        let state = self.app.read(cx);
        let images: Vec<_> = notes
            .iter()
            .copied()
            .filter(|note| {
                let note = state.note(*note);
                note.is_some_and(|note| is_only_an_image(&note.body))
            })
            .collect();
        self.show_whole_cards(&images, steps, cx);
    }
}

/// Whether a note shows an image and nothing else.
fn is_only_an_image(body: &str) -> bool {
    let body = body.trim();
    body.starts_with("![") && body.ends_with(')') && !body.contains(['\n', ' '])
}
