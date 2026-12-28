//! What the app remembers of the last time; see [`Session`].
//!
//! It is written some time after something has changed, and when the app ends. Nobody is
//! told if that fails: there is nothing to be done about it, and little is lost.

use std::time::Duration;

use floret_core::config::AppConfig;
use floret_core::model::ViewMode;
use floret_core::session::Session;
use gpui_kit::Context;

use super::{AppState, ToastAction};
use crate::text::AppText;

const SAVE_DELAY: Duration = Duration::from_secs(2);
/// How long the user has a new tile to themselves before they are told about it.
const OFFER_DELAY: Duration = Duration::from_secs(1);

/// The view to begin with.
pub(super) fn first_view(config: &AppConfig, session: &Session) -> ViewMode {
    let last = session.view_mode.filter(|_| config.remember_view_mode);
    last.unwrap_or(config.default_view_mode)
}

impl AppState {
    pub const fn session(&self) -> &Session {
        &self.session
    }

    /// Changes what is remembered. What shows it is not told.
    pub fn remember(&mut self, change: impl FnOnce(&mut Session), cx: &mut Context<Self>) {
        let before = self.session.clone();
        change(&mut self.session);
        if self.session != before {
            self.schedule_session_save(cx);
        }
    }

    /// [`Self::remember`] for something that the main window shows at once.
    pub fn rearrange(&mut self, change: impl FnOnce(&mut Session), cx: &mut Context<Self>) {
        self.remember(change, cx);
        cx.notify();
    }

    pub fn show_sidebar(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.rearrange(|session| session.is_sidebar_hidden = !is_shown, cx);
    }

    pub(super) fn remember_what_is_shown(&mut self, cx: &mut Context<Self>) {
        let view_mode = Some(self.view_mode);
        let shows_board = self.shows_board;
        let active_note = self.active_note_id;
        self.remember(
            |session| {
                session.view_mode = view_mode;
                session.shows_board = shows_board;
                session.active_note = active_note;
            },
            cx,
        );
    }

    /// After a tile was opened, offers once to start Floret with the computer. Without that,
    /// no tile comes back before somebody starts it.
    pub fn offer_autostart(&mut self, cx: &mut Context<Self>) {
        if self.session.knows_autostart || self.config.launch_at_login {
            return;
        }
        self.remember(|session| session.knows_autostart = true, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(OFFER_DELAY).await;
            this.update(cx, |state, cx| {
                let message = state.text(AppText::OfferAutostart);
                Self::toast_with_action(message, ToastAction::LaunchAtLogin, cx);
            })
            .ok();
        })
        .detach();
    }

    /// For tests that are not about that offer. It would be in their way.
    #[cfg(test)]
    pub fn skip_autostart_offer(&mut self) {
        self.session.knows_autostart = true;
    }

    fn schedule_session_save(&mut self, cx: &mut Context<Self>) {
        self.session_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |state, cx| {
                if state.is_migrating() {
                    // The file may be on its way to another folder.
                    state.schedule_session_save(cx);
                } else {
                    state.save_session();
                }
            })
            .ok();
        }));
    }

    /// Writes what has changed since the last time.
    pub(super) fn save_session(&mut self) {
        if self.session_save.take().is_none() {
            return;
        }
        if let Err(error) = self.session.save(&self.dirs.session_file()) {
            tracing::warn!(%error, "did not save what is open");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use floret_core::storage::AppDirs;
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::state::AppEvent;
    use crate::test_app::TestApp;

    #[test]
    fn the_first_view_is_the_last_one_unless_the_user_wants_another() {
        let mut config = AppConfig {
            default_view_mode: ViewMode::Edit,
            ..AppConfig::default()
        };
        let mut session = Session::default();
        assert_eq!(first_view(&config, &session), ViewMode::Edit);
        session.view_mode = Some(ViewMode::Preview);
        assert_eq!(first_view(&config, &session), ViewMode::Preview);
        config.remember_view_mode = false;
        assert_eq!(first_view(&config, &session), ViewMode::Edit);
    }

    #[gpui_kit::test]
    fn what_was_open_is_written_when_things_have_come_to_rest(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two"], cx);
        let file = app
            .state
            .read_with(cx, |state, _| state.dirs().session_file());
        app.state.update(cx, |state, cx| {
            state.set_active_note(Some(app.notes[0]), cx);
            state.set_view_mode(ViewMode::Preview, cx);
        });
        assert!(!file.exists());
        app.wait(SAVE_DELAY, cx);
        let session = Session::load(&file);
        assert_eq!(session.active_note, Some(app.notes[0]));
        assert_eq!(session.view_mode, Some(ViewMode::Preview));

        // At the end, nobody waits.
        app.state.update(cx, |state, cx| {
            state.set_active_note(Some(app.notes[1]), cx);
            state.prepare_to_quit();
        });
        assert_eq!(Session::load(&file).active_note, Some(app.notes[1]));
    }

    #[gpui_kit::test]
    fn the_first_tile_leads_to_an_offer_to_start_with_the_computer(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two"], cx);
        app.state
            .update(cx, |state, _| state.session.knows_autostart = false);
        let offers = Rc::new(Cell::new(0));
        let _subscription = cx.update(|cx| {
            let offers = Rc::clone(&offers);
            cx.subscribe(&app.state, move |_, event: &AppEvent, _| {
                if let AppEvent::Toast(toast) = event
                    && toast.action == Some(ToastAction::LaunchAtLogin)
                {
                    offers.update(|count| count + 1);
                }
            })
        });
        cx.update(|cx| crate::views::tile::restore_tile_window(app.notes[0], cx));
        app.wait(OFFER_DELAY, cx);
        assert_eq!(offers.get(), 0, "nobody has opened that one");
        for note in &app.notes {
            app.open_tile(*note, cx);
            app.wait(OFFER_DELAY, cx);
            assert_eq!(offers.get(), 1);
        }
    }

    #[gpui_kit::test]
    fn the_app_begins_where_it_ended(cx: &mut TestAppContext) {
        let app = TestApp::start(&["one", "two"], cx);
        let started = |cx: &mut TestAppContext| {
            let (dirs, config) = app.state.read_with(cx, |state, _| {
                (state.dirs().clone(), state.config().clone())
            });
            let library = crate::state::open_library(&config, &dirs).expect("open");
            let locale = floret_core::i18n::Locale::English;
            AppState::new(dirs, config, locale, library)
        };
        assert_eq!(started(cx).active_note_id(), Some(app.notes[1]));
        let save = |session: &Session, dirs: &AppDirs| {
            session.save(&dirs.session_file()).expect("save");
        };
        let dirs = app.state.read_with(cx, |state, _| state.dirs().clone());
        let mut session = Session {
            active_note: Some(app.notes[0]),
            view_mode: Some(ViewMode::Edit),
            shows_board: true,
            ..Session::default()
        };
        save(&session, &dirs);
        let state = started(cx);
        assert_eq!(state.active_note_id(), Some(app.notes[0]));
        assert_eq!(state.view_mode(), ViewMode::Edit);
        assert!(state.shows_board());

        // One that is gone.
        session.active_note = Some(floret_core::model::NoteId::new());
        save(&session, &dirs);
        assert_eq!(started(cx).active_note_id(), Some(app.notes[1]));
    }
}
