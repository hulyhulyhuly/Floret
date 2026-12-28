//! The settings window: every [`AppConfig`] option, in pages (General,
//! Appearance, Editor, Desktop Tiles, Shortcuts, Storage). The Integrations page
//! is about the computer instead, see [`crate::integrations`].
//!
//! The Shortcuts page has the system-wide shortcuts and those of every command in
//! Floret's windows, each to be changed in its row (see [`super::shortcuts`]).
//! `Ctrl/Cmd+/` opens it directly ([`open_settings_window_at`]).
//!
//! Each change is saved at once through [`AppState::save_config`], which
//! also applies its side effects (locale, theme, launch at login, global
//! shortcuts, data folder). A page that differs from the defaults can be reset, after a
//! question.

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use floret_core::config::{
    AUTO_SAVE_DELAY_MS_RANGE, AppConfig, ColorTheme, FONT_SIZE_RANGE, MAX_OWN_COLORS,
    PAPER_TINT_RANGE, TAB_INDENT_SIZE_RANGE, TILE_OPACITY_RANGE, ThemePreference, UI_SCALE_RANGE,
    ui_scale_percent,
};
use floret_core::i18n::{Locale, TextKey};
use floret_core::model::ViewMode;
use floret_platform::hotkey::HotkeyAction;
use floret_platform::window_ext::WindowCapabilities;
use gpui_kit::component::button::{Button, ButtonVariant};
use gpui_kit::component::setting::{
    NumberFieldOptions, SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage,
    Settings, SettingsState,
};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::{
    App, AppContext as _, Axis, Context, Div, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, WeakEntity,
    Window, div, size,
};

use crate::actions::{FocusSearch, SETTINGS_CONTEXT, ShortcutGroup, ShortcutId};
use crate::assets::Lucide;
use crate::integrations::Integrations;
use crate::keymap::{self, Command};
use crate::state::{AppEvent, AppState, FloretAppGlobal, WindowSlot};
use crate::text::{AppText, active_locale, tr, tr_app, tr_app_fmt, tr_fmt, trash_name};
use crate::theme::ui_rems;
use crate::updates::Updates;
use crate::views::color_palette::{ColorTarget, PRESET_COLUMNS, Swatches};
use crate::views::font_picker::{
    FontSelect, FontSlot, font_field, load_installed_fonts, new_font_select, sync_font_select,
};
use crate::views::integrations::integrations_page;
use crate::views::question::Question;
use crate::views::shortcuts::ShortcutEditor;
use crate::views::updates::updates_group;
use crate::views::widgets::{blossom_badge, show_window_toast, title_bar};
use crate::views::{centered_window_options, open_in_slot, update_view_in};

/// A page of the settings window, in sidebar order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Appearance,
    Editor,
    Tiles,
    Shortcuts,
    Integrations,
    Storage,
}

impl SettingsPage {
    const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Editor,
        Self::Tiles,
        Self::Shortcuts,
        Self::Integrations,
        Self::Storage,
    ];

    /// Position in the sidebar, which is the page index `Settings` uses.
    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|page| *page == self)
            .unwrap_or_default()
    }

    fn title(self, cx: &App) -> &'static str {
        match self {
            Self::General => tr(cx, TextKey::SettingsGeneral),
            Self::Appearance => tr(cx, TextKey::SettingsAppearance),
            Self::Editor => tr(cx, TextKey::SettingsEditor),
            Self::Tiles => tr(cx, TextKey::SettingsTiles),
            Self::Shortcuts => tr(cx, TextKey::SettingsShortcuts),
            Self::Integrations => tr_app(cx, AppText::Integrations),
            Self::Storage => tr(cx, TextKey::SettingsStorage),
        }
    }

    /// Gives the settings on this page their defaults. What the user has made or chosen a
    /// place for stays: their own colors, and the folder of the notes.
    fn reset(self, config: &mut AppConfig) {
        let default = AppConfig::default();
        match self {
            Self::General => {
                config.locale = default.locale;
                config.launch_at_login = default.launch_at_login;
                config.close_to_tray = default.close_to_tray;
                config.board_view = default.board_view;
                config.check_for_updates = default.check_for_updates;
            }
            Self::Appearance => {
                config.color_theme = default.color_theme;
                config.theme = default.theme;
                config.ui_scale = default.ui_scale;
                config.ui_font_family = default.ui_font_family;
                config.editor_font_family = default.editor_font_family;
                config.font_size = default.font_size;
                config.default_note_color = default.default_note_color;
                config.paper_tint = default.paper_tint;
            }
            Self::Editor => {
                config.remember_view_mode = default.remember_view_mode;
                config.default_view_mode = default.default_view_mode;
                config.auto_save = default.auto_save;
                config.auto_save_delay_ms = default.auto_save_delay_ms;
                config.tab_indent_size = default.tab_indent_size;
                config.keep_line_breaks = default.keep_line_breaks;
                config.render_raw_html = default.render_raw_html;
            }
            Self::Tiles => {
                config.tile_render_markdown = default.tile_render_markdown;
                config.tile_double_click_to_edit = default.tile_double_click_to_edit;
                config.tile_opacity = default.tile_opacity;
                config.tile_snapping = default.tile_snapping;
                config.tile_docking = default.tile_docking;
                config.tile_links = default.tile_links;
                config.tile_link_resonance = default.tile_link_resonance;
            }
            Self::Shortcuts => keymap::reset(config),
            Self::Integrations | Self::Storage => {}
        }
    }

    /// Whether anything on this page is not as by default.
    fn is_changed(self, config: &AppConfig) -> bool {
        let mut after = config.clone();
        self.reset(&mut after);
        after != *config
    }

    fn ask_to_reset(self, window: &mut Window, cx: &mut App) {
        let page = self.title(cx);
        let question = Question {
            title: tr_app_fmt(cx, AppText::ResetPageConfirm, &[("page", &page)]).into(),
            description: tr_app(cx, AppText::ResetPageHint).into(),
            yes: tr_app(cx, AppText::ResetPage),
            yes_variant: ButtonVariant::Danger,
        };
        question.ask(window, cx, move |cx| {
            update_config(cx, |config| self.reset(config));
        });
    }

    /// A row that shows nothing. The button in the header of a page resets each row there by
    /// itself and at once, but this is the only one that knows how to: it asks, and resets
    /// the whole page.
    fn reset_row(self) -> SettingItem {
        SettingItem::render(|_, _, _| div()).on_reset(
            move |cx| read_config(cx, |config| self.is_changed(config)),
            move |window, cx| self.ask_to_reset(window, cx),
        )
    }
}

/// The headings of the groups on a page. The sidebar lists them below the page, too, which
/// is of use for the one on display. Those of all pages would not fit there.
#[derive(Clone, Copy)]
pub(crate) struct Headings {
    are_shown: bool,
}

impl Headings {
    pub(crate) fn group(self, title: &'static str) -> SettingGroup {
        let group = SettingGroup::new();
        if self.are_shown {
            group.title(title)
        } else {
            group
        }
    }
}

/// Opens the settings window, or focuses it on the page it shows.
pub fn open_settings_window(cx: &mut App) {
    open_settings(None, cx);
}

/// Opens the settings window on `page`, or focuses it and switches to `page`.
pub fn open_settings_window_at(page: SettingsPage, cx: &mut App) {
    open_settings(Some(page), cx);
}

fn open_settings(page: Option<SettingsPage>, cx: &mut App) {
    let open = FloretAppGlobal::state(cx).read(cx).windows.settings_window;
    if let (Some(page), Some(handle)) = (page, open) {
        update_view_in(handle, cx, |view: &mut SettingsView, window, cx| {
            view.show_page(page, window, cx);
        });
    }
    let options = centered_window_options(820., 600., size(620., 440.), cx);
    open_in_slot(WindowSlot::Settings, options, cx, move |window, cx| {
        window.set_window_title(tr(cx, TextKey::Settings));
        cx.new(|cx| SettingsView::new(page.unwrap_or(SettingsPage::General), window, cx))
    });
}

/// How wide the list of pages is, and the least that a page needs beside it to have the
/// keys of a shortcut on one line with its label, both at 100 % UI scale.
const SIDEBAR_WIDTH: f32 = 210.;
const SHORTCUT_ROW_WIDTH: f32 = 480.;

/// Value of the "follow the OS" language choice in the language dropdown.
const SYSTEM_LOCALE: &str = "system";
/// Instead of a [`view_mode_value`].
const LAST_VIEW_MODE: &str = "last";

pub struct SettingsView {
    app: Entity<AppState>,
    /// The page on display; owned here so other windows can switch it.
    settings_state: Entity<SettingsState>,
    /// The page that was on display when it last changed.
    shown_page: usize,
    shortcuts: Entity<ShortcutEditor>,
    /// Tile opacity in percent.
    opacity: Entity<SliderState>,
    /// UI scale in percent.
    ui_scale: Entity<SliderState>,
    /// Paper tint in percent.
    paper_tint: Entity<SliderState>,
    ui_font: FontSelect,
    editor_font: FontSelect,
    /// The installed font families, once listed (see
    /// [`load_installed_fonts`]).
    installed_fonts: Option<Arc<[String]>>,
    cleaning_images: bool,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    fn new(page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let app = FloretAppGlobal::state(cx);
        let settings_state = cx.new(|cx| {
            let mut state = SettingsState::new(window, cx);
            state.set_selected_index(page_index(page), cx);
            state
        });
        let shortcuts = ShortcutEditor::new(window, cx);
        let percent = whole_percent(app.read(cx).config().tile_opacity);
        let opacity = cx.new(|_| {
            SliderState::new()
                .min(whole_percent(*TILE_OPACITY_RANGE.start()))
                .max(whole_percent(*TILE_OPACITY_RANGE.end()))
                .step(5.)
                .default_value(percent)
        });
        let tint_percent = whole_percent(app.read(cx).config().paper_tint);
        let paper_tint = cx.new(|_| {
            SliderState::new()
                .min(whole_percent(*PAPER_TINT_RANGE.start()))
                .max(whole_percent(*PAPER_TINT_RANGE.end()))
                .step(5.)
                .default_value(tint_percent)
        });
        let scale_percent = f32::from(ui_scale_percent(app.read(cx).config().ui_scale));
        let ui_scale = cx.new(|_| {
            SliderState::new()
                .min(f32::from(ui_scale_percent(*UI_SCALE_RANGE.start())))
                .max(f32::from(ui_scale_percent(*UI_SCALE_RANGE.end())))
                .step(5.)
                .default_value(scale_percent)
        });
        let (ui_font, ui_font_subscription) =
            new_font_select(FontSlot::Interface, None, window, cx);
        let (editor_font, editor_font_subscription) =
            new_font_select(FontSlot::Editor, None, window, cx);
        let subscriptions = vec![
            cx.observe(&app, |_, _, cx| cx.notify()),
            cx.observe(&Updates::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&Integrations::global(cx), |_, _, cx| cx.notify()),
            // It draws the rows of the shortcuts.
            cx.observe(&shortcuts, |_, _, cx| cx.notify()),
            cx.observe(&settings_state, |this, state, cx| {
                let page = state.read(cx).selected_index().page_ix;
                if page != std::mem::replace(&mut this.shown_page, page) {
                    page_opened(page, cx);
                }
            }),
            cx.subscribe_in(&app, window, Self::on_app_event),
            // Dragging previews the number; the tiles change on release.
            cx.subscribe(&opacity, |_, _, event: &SliderEvent, cx| match event {
                SliderEvent::Release(value) => {
                    let opacity = value.end() / 100.;
                    update_config(cx, |config| config.tile_opacity = opacity);
                }
                SliderEvent::Change(_) => cx.notify(),
            }),
            cx.subscribe(&paper_tint, |_, _, event: &SliderEvent, cx| match event {
                SliderEvent::Release(value) => {
                    let tint = value.end() / 100.;
                    update_config(cx, |config| config.paper_tint = tint);
                }
                SliderEvent::Change(_) => cx.notify(),
            }),
            // The same for the UI scale: rescaling every window while the
            // thumb moves would pull the slider away from the pointer.
            cx.subscribe(&ui_scale, |_, _, event: &SliderEvent, cx| match event {
                SliderEvent::Release(value) => {
                    let scale = value.end() / 100.;
                    update_config(cx, |config| config.ui_scale = scale);
                }
                SliderEvent::Change(_) => cx.notify(),
            }),
            ui_font_subscription,
            editor_font_subscription,
        ];

        let load_fonts = load_installed_fonts(cx);
        cx.spawn_in(window, async move |this, cx| {
            let fonts = load_fonts.await;
            this.update_in(cx, |this, window, cx| {
                this.installed_fonts = Some(fonts);
                this.sync_font_selects(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        page_opened(page.index(), cx);
        // To type right away what one looks for. The field is there from the first frame on.
        window.defer(cx, {
            let settings_state = settings_state.clone();
            move |window, cx| focus_search(&settings_state, window, cx)
        });

        Self {
            app,
            settings_state,
            shown_page: page.index(),
            shortcuts,
            opacity,
            ui_scale,
            paper_tint,
            ui_font,
            editor_font,
            installed_fonts: None,
            cleaning_images: false,
            _subscriptions: subscriptions,
        }
    }

    /// Shows the configured fonts (and the current locale's labels) in the
    /// font pickers.
    fn sync_font_selects(&self, window: &mut Window, cx: &mut App) {
        let installed = self.installed_fonts.as_deref();
        sync_font_select(&self.ui_font, FontSlot::Interface, installed, window, cx);
        sync_font_select(&self.editor_font, FontSlot::Editor, installed, window, cx);
    }

    fn on_app_event(
        &mut self,
        _: &Entity<AppState>,
        event: &AppEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AppEvent::ConfigChanged => {
                window.set_window_title(tr(cx, TextKey::Settings));
                // A page reset can change the opacity behind the slider, and
                // keyboard zoom the UI scale.
                let config = self.app.read(cx).config();
                let opacity = whole_percent(config.tile_opacity);
                let tint = whole_percent(config.paper_tint);
                let scale = f32::from(ui_scale_percent(config.ui_scale));
                sync_slider(&self.opacity, opacity, window, cx);
                sync_slider(&self.paper_tint, tint, window, cx);
                sync_slider(&self.ui_scale, scale, window, cx);
                self.sync_font_selects(window, cx);
            }
            AppEvent::Toast(toast) if window.is_window_active() => {
                show_window_toast(toast.clone(), window, cx);
            }
            _ => {}
        }
    }

    fn show_page(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_state.update(cx, |state, cx| {
            // What was searched for may hide the page.
            state.set_query("", window, cx);
            state.set_selected_index(page_index(page), cx);
        });
    }

    // ----- Storage actions -----------------------------------------------

    fn choose_data_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title(tr_app(cx, AppText::MigrateDataDirectory));
        cx.spawn_in(window, async move |_, cx| {
            let Some(folder) = dialog.pick_folder().await else {
                return;
            };
            let target = folder.path().to_path_buf();
            cx.update(|window, cx| confirm_migration(target, window, cx))
                .ok();
        })
        .detach();
    }

    fn clean_images(&mut self, cx: &mut Context<Self>) {
        // Deleting images while the folder is being copied would fail the
        // copy; the button is disabled then, this guards the action too.
        if self.cleaning_images || self.app.read(cx).is_migrating() {
            return;
        }
        self.cleaning_images = true;
        cx.notify();
        // Unsaved text may reference a freshly pasted image.
        self.app.update(cx, |state, cx| state.request_flush(cx));
        let store = self.app.read(cx).shared_store();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { store.clean_unused_images() })
                .await;
            this.update(cx, |this, cx| {
                this.cleaning_images = false;
                let (message, is_error) = match result {
                    Ok(count) => (
                        tr_fmt(cx, TextKey::CleanUnusedImagesDone, &[("count", &count)]),
                        false,
                    ),
                    Err(error) => (
                        tr_app_fmt(cx, AppText::CleanImagesFailed, &[("error", &error)]),
                        true,
                    ),
                };
                this.app
                    .update(cx, |state, cx| state.toast(message, is_error, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ----- Pages ---------------------------------------------------------

    fn general_page(title: &'static str, headings: Headings, cx: &App) -> SettingPage {
        let mut languages: Vec<(SharedString, SharedString)> =
            vec![(SYSTEM_LOCALE.into(), tr(cx, TextKey::LanguageSystem).into())];
        languages.extend(
            Locale::ALL
                .into_iter()
                .map(|locale| (locale.tag().into(), locale.native_name().into())),
        );
        let tray = crate::platform_runtime::tray_active(cx);

        SettingPage::new(title)
            .icon(Icon::new(Lucide::Settings2))
            .group(
                SettingGroup::new()
                    .item(
                        SettingItem::new(
                            tr(cx, TextKey::Language),
                            SettingField::dropdown(
                                languages,
                                |cx| {
                                    read_config(cx, |c| {
                                        c.locale.map_or(SYSTEM_LOCALE, Locale::tag).into()
                                    })
                                },
                                |value, cx| {
                                    update_config(cx, |c| {
                                        c.locale = if value == SYSTEM_LOCALE {
                                            None
                                        } else {
                                            Locale::from_tag(&value)
                                        };
                                    });
                                },
                            ),
                        )
                        .description(tr_app(cx, AppText::LanguageHint)),
                    )
                    .item(
                        switch_item(
                            tr(cx, TextKey::LaunchAtLogin),
                            |c| c.launch_at_login,
                            |c, v| c.launch_at_login = v,
                        )
                        .description(tr_app(cx, AppText::LaunchAtLoginHint)),
                    )
                    .item(
                        switch_item(
                            tr(cx, TextKey::CloseToTray),
                            |c| c.close_to_tray,
                            |c, v| c.close_to_tray = v,
                        )
                        .description(tr_app(
                            cx,
                            if tray {
                                AppText::CloseToTrayHint
                            } else {
                                AppText::NoTrayHint
                            },
                        ))
                        .disabled(!tray),
                    )
                    .item(
                        switch_item(
                            tr_app(cx, AppText::BoardView),
                            |c| c.board_view,
                            |c, v| c.board_view = v,
                        )
                        .description(tr_app(cx, AppText::BoardViewHint)),
                    ),
            )
            .group(updates_group(headings, cx))
    }

    fn appearance_page(&self, title: &'static str, cx: &App) -> SettingPage {
        let themes = ColorTheme::ALL.map(|theme| (theme.name().into(), theme.name().into()));
        let modes: Vec<(SharedString, SharedString)> = ThemePreference::ALL
            .into_iter()
            .map(|theme| (theme_value(theme).into(), tr(cx, theme.into()).into()))
            .collect();
        let ui_scale = self.ui_scale.clone();
        let paper_tint = self.paper_tint.clone();
        let fonts_loading = self.installed_fonts.is_none();
        SettingPage::new(title)
            .icon(Icon::new(Lucide::Palette))
            .group(
                SettingGroup::new()
                    .item(
                        SettingItem::new(
                            tr(cx, TextKey::Theme),
                            SettingField::dropdown(
                                themes.to_vec(),
                                |cx| read_config(cx, |c| c.color_theme.name().into()),
                                |value, cx| {
                                    if let Some(theme) = ColorTheme::ALL
                                        .into_iter()
                                        .find(|theme| theme.name() == value.as_ref())
                                    {
                                        update_config(cx, |c| c.color_theme = theme);
                                    }
                                },
                            ),
                        )
                        .description(tr_app(cx, AppText::ThemeHint)),
                    )
                    .item(SettingItem::new(
                        tr_app(cx, AppText::ColorMode),
                        SettingField::dropdown(
                            modes,
                            |cx| read_config(cx, |c| theme_value(c.theme).into()),
                            |value, cx| {
                                if let Some(theme) = ThemePreference::ALL
                                    .into_iter()
                                    .find(|theme| theme_value(*theme) == value.as_ref())
                                {
                                    update_config(cx, |c| c.theme = theme);
                                }
                            },
                        ),
                    ))
                    .item(
                        SettingItem::new(
                            tr_app(cx, AppText::UiScale),
                            SettingField::render(move |_, _, cx| percent_slider(&ui_scale, cx)),
                        )
                        .layout(WIDE_FIELD)
                        .description(tr_app(cx, AppText::UiScaleHint)),
                    )
                    .item(font_item(
                        FontSlot::Interface,
                        &self.ui_font,
                        fonts_loading,
                        cx,
                    ))
                    .item(font_item(
                        FontSlot::Editor,
                        &self.editor_font,
                        fonts_loading,
                        cx,
                    ))
                    .item(number_item(
                        tr(cx, TextKey::FontSize),
                        NumberFieldOptions {
                            min: f64::from(*FONT_SIZE_RANGE.start()),
                            max: f64::from(*FONT_SIZE_RANGE.end()),
                            step: 1.,
                        },
                        |c| f64::from(c.font_size),
                        |c, v| c.font_size = v.round() as u16,
                    ))
                    .item(SettingItem::new(
                        tr(cx, TextKey::DefaultNoteColor),
                        SettingField::render(|_, _, cx| default_note_color(cx)),
                    ))
                    .item(
                        SettingItem::new(
                            tr_app(cx, AppText::PaperTint),
                            SettingField::render(move |_, _, cx| percent_slider(&paper_tint, cx)),
                        )
                        .layout(WIDE_FIELD)
                        .description(tr_app(cx, AppText::PaperTintHint)),
                    ),
            )
    }

    fn editor_page(&self, title: &'static str, cx: &App) -> SettingPage {
        let auto_save = self.app.read(cx).config().auto_save;
        let mut modes: Vec<(SharedString, SharedString)> = vec![(
            LAST_VIEW_MODE.into(),
            tr_app(cx, AppText::LastViewMode).into(),
        )];
        modes.extend(
            ViewMode::ALL
                .into_iter()
                .map(|mode| (view_mode_value(mode).into(), tr(cx, mode.into()).into())),
        );
        SettingPage::new(title)
            .icon(Icon::new(Lucide::PencilLine))
            .group(
                SettingGroup::new()
                    .item(SettingItem::new(
                        tr(cx, TextKey::DefaultViewMode),
                        SettingField::dropdown(
                            modes,
                            |cx| {
                                read_config(cx, |c| {
                                    if c.remember_view_mode {
                                        LAST_VIEW_MODE.into()
                                    } else {
                                        view_mode_value(c.default_view_mode).into()
                                    }
                                })
                            },
                            |value, cx| {
                                let mode = ViewMode::ALL
                                    .into_iter()
                                    .find(|mode| view_mode_value(*mode) == value.as_ref());
                                update_config(cx, |c| {
                                    c.remember_view_mode = mode.is_none();
                                    c.default_view_mode = mode.unwrap_or_default();
                                });
                            },
                        ),
                    ))
                    .item(switch_item(
                        tr(cx, TextKey::AutoSave),
                        |c| c.auto_save,
                        |c, v| c.auto_save = v,
                    ))
                    .item(
                        number_item(
                            tr(cx, TextKey::AutoSaveDelay),
                            NumberFieldOptions {
                                min: *AUTO_SAVE_DELAY_MS_RANGE.start() as f64,
                                max: *AUTO_SAVE_DELAY_MS_RANGE.end() as f64,
                                step: 50.,
                            },
                            |c| c.auto_save_delay_ms as f64,
                            |c, v| c.auto_save_delay_ms = v.round() as u64,
                        )
                        .disabled(!auto_save),
                    )
                    .item(number_item(
                        tr(cx, TextKey::TabIndentSize),
                        NumberFieldOptions {
                            min: f64::from(*TAB_INDENT_SIZE_RANGE.start()),
                            max: f64::from(*TAB_INDENT_SIZE_RANGE.end()),
                            step: 1.,
                        },
                        |c| f64::from(c.tab_indent_size),
                        |c, v| c.tab_indent_size = v.round() as u8,
                    ))
                    .item(
                        switch_item(
                            tr_app(cx, AppText::KeepLineBreaks),
                            |c| c.keep_line_breaks,
                            |c, v| c.keep_line_breaks = v,
                        )
                        .description(tr_app(cx, AppText::KeepLineBreaksHint)),
                    )
                    .item(switch_item(
                        tr(cx, TextKey::RenderRawHtml),
                        |c| c.render_raw_html,
                        |c, v| c.render_raw_html = v,
                    )),
            )
    }

    fn tiles_page(&self, title: &'static str, headings: Headings, cx: &App) -> SettingPage {
        let capabilities = WindowCapabilities::current();
        let slider = self.opacity.clone();
        let group = SettingGroup::new()
            .item(switch_item(
                tr(cx, TextKey::TileRenderMarkdown),
                |c| c.tile_render_markdown,
                |c, v| c.tile_render_markdown = v,
            ))
            .item(switch_item(
                tr(cx, TextKey::TileDoubleClickToEdit),
                |c| c.tile_double_click_to_edit,
                |c, v| c.tile_double_click_to_edit = v,
            ))
            .item(
                SettingItem::new(
                    tr(cx, TextKey::TileOpacity),
                    SettingField::render(move |_, _, cx| percent_slider(&slider, cx)),
                )
                .layout(WIDE_FIELD)
                .description(tr_app(cx, AppText::TileOpacityHint)),
            );
        let has_links = self.app.read(cx).config().tile_links;
        let links = headings
            .group(tr_app(cx, AppText::Links))
            .item(
                switch_item(
                    tr_app(cx, AppText::TileLinks),
                    |c| c.tile_links,
                    |c, v| c.tile_links = v,
                )
                .description(tr_app(cx, AppText::TileLinksHint)),
            )
            .item(
                switch_item(
                    tr_app(cx, AppText::TileLinkResonance),
                    |c| c.tile_link_resonance,
                    |c, v| c.tile_link_resonance = v,
                )
                .description(tr_app(cx, AppText::TileLinkResonanceHint))
                .disabled(!has_links),
            );
        let arranging = headings
            .group(tr_app(cx, AppText::ArrangingTiles))
            .item(
                switch_item(
                    tr_app(cx, AppText::TileSnapping),
                    |c| c.tile_snapping,
                    |c, v| c.tile_snapping = v,
                )
                .description(tr_app(cx, AppText::TileSnappingHint)),
            )
            .item(
                switch_item(
                    tr_app(cx, AppText::TileDocking),
                    |c| c.tile_docking,
                    |c, v| c.tile_docking = v,
                )
                .description(tr_app(cx, AppText::TileDockingHint)),
            );
        let page = SettingPage::new(title)
            .icon(Icon::new(Lucide::StickyNote))
            .group(group)
            .groups(capabilities.placement.then_some(arranging))
            .group(links);
        if capabilities.always_on_top || capabilities.desktop_layer {
            page
        } else {
            page.description(tr_app(cx, AppText::TileLayersUnavailable))
        }
    }

    fn shortcuts_page(
        &self,
        title: &'static str,
        headings: Headings,
        window: &Window,
        cx: &App,
    ) -> SettingPage {
        let hint = if crate::platform_runtime::hotkeys_available(cx) {
            AppText::ShortcutsHint
        } else {
            AppText::ShortcutsUnavailable
        };
        let row_width = ui_rems(SIDEBAR_WIDTH + SHORTCUT_ROW_WIDTH);
        let has_room = window.viewport_size().width >= row_width.to_pixels(cx.theme().font_size);
        let row = |command: Command| {
            let editor = self.shortcuts.clone();
            let field = SettingField::render(move |options, window, cx| {
                let layout = options.layout();
                editor.update(cx, |editor, cx| {
                    editor.render_row(command, layout, window, cx)
                })
            });
            SettingItem::new(command.label(cx), field)
                .keywords(command.keys_in_words(cx))
                .layout(if has_room {
                    Axis::Horizontal
                } else {
                    WIDE_FIELD
                })
        };
        let global = HotkeyAction::ALL.map(|action| row(Command::Global(action)));
        let global = headings
            .group(tr_app(cx, AppText::GlobalShortcuts))
            .description(tr_app(cx, hint))
            .items(global);
        let page = SettingPage::new(title)
            .icon(Icon::new(Lucide::Keyboard))
            .description(tr_app(cx, AppText::InAppShortcutsHint))
            .group(global);
        let has_boards = read_config(cx, |config| config.board_view);
        let groups = ShortcutGroup::ALL.into_iter();
        let groups = groups.filter(|group| has_boards || *group != ShortcutGroup::Board);
        groups.fold(page, |page, group| {
            let rows = ShortcutId::ALL
                .iter()
                .filter(|id| id.shortcut().is_available(has_boards))
                .filter(|id| id.shortcut().scope.group() == group)
                .map(|id| row(Command::InApp(*id)));
            // The titles alone are too quiet to tell the groups of a long
            // list apart.
            page.group(
                headings
                    .group(group.title(cx))
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .items(rows),
            )
        })
    }

    /// Offers to move everything into the folder next to the program, if it is elsewhere.
    fn own_place_item(&self, cx: &App) -> Option<SettingItem> {
        let state = self.app.read(cx);
        let path = state.own_place()?.config_dir.display();
        let hint = tr_app_fmt(cx, AppText::MoveToOwnPlaceHint, &[("path", &path)]);
        let is_busy = state.is_migrating() || self.cleaning_images;
        let button = SettingField::render(move |_, _, cx| {
            Button::new("move-to-own-place")
                .debug_selector(|| "move-to-own-place".into())
                .icon(Lucide::FolderInput)
                .label(tr_app(cx, AppText::MoveNow))
                .outline()
                .small()
                .disabled(is_busy)
                .on_click(|_, window, cx| confirm_move_to_own_place(window, cx))
        });
        let item = SettingItem::new(tr_app(cx, AppText::MoveToOwnPlace), button);
        Some(item.description(hint))
    }

    fn storage_page(&self, title: &'static str, cx: &mut Context<Self>) -> SettingPage {
        let data_dir = self.app.read(cx).store().data_dir().to_path_buf();
        let shown_dir: SharedString = data_dir.display().to_string().into();
        let cleaning = self.cleaning_images;
        let migration = self.app.read(cx).migration_target().map(Path::to_path_buf);
        let migrating = migration.is_some();
        let migrate_description = match &migration {
            Some(target) => tr_app_fmt(cx, AppText::MigratingData, &[("path", &target.display())]),
            None => tr_app(cx, AppText::MigrateDataHint).to_owned(),
        };
        let view = cx.entity().downgrade();
        let migrate_view = view.clone();

        SettingPage::new(title)
            .icon(Icon::new(Lucide::HardDrive))
            .group(
                SettingGroup::new()
                    .item(
                        SettingItem::new(
                            tr(cx, TextKey::DataDirectory),
                            SettingField::render(move |_, _, cx| {
                                let dir = data_dir.clone();
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(shown_dir.clone()),
                                    )
                                    .child(
                                        Button::new("open-data-folder")
                                            .icon(Lucide::FolderOpen)
                                            .label(tr(cx, TextKey::OpenDataFolder))
                                            .outline()
                                            .small()
                                            .on_click(move |_, _, cx| cx.open_with_system(&dir)),
                                    )
                            }),
                        )
                        .layout(WIDE_FIELD)
                        .description(tr_app(cx, AppText::DataDirectoryHint)),
                    )
                    .items(self.own_place_item(cx))
                    .item(
                        SettingItem::new(
                            tr_app(cx, AppText::MigrateDataDirectory),
                            SettingField::render(move |_, _, cx| {
                                let view = migrate_view.clone();
                                Button::new("migrate-data")
                                    .icon(Lucide::FolderInput)
                                    .label(tr_app(cx, AppText::ChooseFolder))
                                    .outline()
                                    .small()
                                    .loading(migrating)
                                    .disabled(migrating || cleaning)
                                    .on_click(move |_, window, cx| {
                                        update_view(&view, cx, |this, cx| {
                                            this.choose_data_folder(window, cx);
                                        });
                                    })
                            }),
                        )
                        .description(migrate_description),
                    )
                    .item(
                        SettingItem::new(
                            tr(cx, TextKey::CleanUnusedImages),
                            SettingField::render(move |_, _, cx| {
                                let view = view.clone();
                                Button::new("clean-images")
                                    .icon(Lucide::Eraser)
                                    .label(tr_app(cx, AppText::CleanNow))
                                    .outline()
                                    .small()
                                    .loading(cleaning)
                                    .disabled(migrating)
                                    .on_click(move |_, _, cx| {
                                        update_view(&view, cx, |this, cx| this.clean_images(cx));
                                    })
                            }),
                        )
                        .description(tr_app_fmt(
                            cx,
                            AppText::CleanUnusedImagesHint,
                            &[("trash", &trash_name(active_locale(cx)))],
                        )),
                    ),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let pages: Vec<SettingPage> = SettingsPage::ALL
            .into_iter()
            .map(|page| {
                let title = page.title(cx);
                let headings = Headings {
                    are_shown: page.index() == self.shown_page,
                };
                let content = match page {
                    SettingsPage::General => Self::general_page(title, headings, cx),
                    SettingsPage::Appearance => self.appearance_page(title, cx),
                    SettingsPage::Editor => self.editor_page(title, cx),
                    SettingsPage::Tiles => self.tiles_page(title, headings, cx),
                    SettingsPage::Shortcuts => self.shortcuts_page(title, headings, window, cx),
                    SettingsPage::Integrations => integrations_page(title, headings, cx),
                    SettingsPage::Storage => self.storage_page(title, cx),
                };
                content.group(SettingGroup::new().item(page.reset_row()))
            })
            .collect();
        v_flex()
            .size_full()
            .key_context(SETTINGS_CONTEXT)
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                focus_search(&this.settings_state, window, cx);
            }))
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                title_bar().child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(blossom_badge(cx))
                        .child(div().font_semibold().child(tr(cx, TextKey::Settings))),
                ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Settings::new("floret-settings")
                        .state(&self.settings_state)
                        .sidebar_width(ui_rems(SIDEBAR_WIDTH).to_pixels(theme.font_size))
                        .pages(pages),
                ),
            )
    }
}

fn focus_search(settings: &Entity<SettingsState>, window: &mut Window, cx: &mut App) {
    window.focus(&settings.focus_handle(cx), cx);
}

/// Pages whose content is not Floret's own find out about it when it is seen.
fn page_opened(page: usize, cx: &mut App) {
    if page == SettingsPage::Integrations.index() {
        Integrations::global(cx).update(cx, Integrations::look);
    }
}

// ----- Migration ---------------------------------------------------------

/// Asks before copying the data folder to `target`.
fn confirm_migration(target: PathBuf, window: &mut Window, cx: &mut App) {
    let hint = tr_app(cx, AppText::MigrateDataHint);
    let question = Question {
        title: tr(cx, TextKey::MigrateDataConfirm).into(),
        description: format!("{}\n\n{hint}", target.display()).into(),
        yes: tr_app(cx, AppText::MigrateDataDirectory),
        yes_variant: ButtonVariant::Primary,
    };
    question.ask(window, cx, move |cx| {
        // Copies in the background; the page shows the progress and
        // the app switches folders (and reopens tiles) when done.
        FloretAppGlobal::state(cx).update(cx, |state, cx| {
            state.start_data_dir_migration(target, cx);
        });
    });
}

fn confirm_move_to_own_place(window: &mut Window, cx: &mut App) {
    let state = FloretAppGlobal::state(cx).read(cx);
    let Some(place) = state.own_place() else {
        return;
    };
    let (from, to) = (
        state.dirs().config_dir.display(),
        place.config_dir.display(),
    );
    let trash = trash_name(state.locale());
    let args: [(&str, &dyn Display); 3] = [("from", &from), ("to", &to), ("trash", &trash)];
    let mut description = tr_app_fmt(cx, AppText::MoveToOwnPlaceDetails, &args);
    if state.has_chosen_folder() {
        let folder = state.store().data_dir().display();
        let stay = tr_app_fmt(cx, AppText::NotesStayInChosenFolder, &[("path", &folder)]);
        description.push_str("\n\n");
        description.push_str(&stay);
    }
    let question = Question {
        title: tr_app(cx, AppText::MoveToOwnPlaceConfirm).into(),
        description: description.into(),
        yes: tr_app(cx, AppText::MoveToOwnPlace),
        yes_variant: ButtonVariant::Primary,
    };
    question.ask(window, cx, |cx| {
        let state = FloretAppGlobal::state(cx);
        state.update(cx, |state, cx| state.start_move_to_own_place(cx));
    });
}

fn page_index(page: SettingsPage) -> SelectIndex {
    SelectIndex {
        page_ix: page.index(),
        group_ix: None,
    }
}

// ----- Config helpers ----------------------------------------------------

fn read_config<T>(cx: &App, read: impl FnOnce(&AppConfig) -> T) -> T {
    read(FloretAppGlobal::state(cx).read(cx).config())
}

/// Applies `change` to the config and saves it.
fn update_config(cx: &mut App, change: impl FnOnce(&mut AppConfig)) {
    FloretAppGlobal::state(cx).update(cx, |state, cx| state.change_config(change, cx));
}

fn update_view(
    view: &WeakEntity<SettingsView>,
    cx: &mut App,
    update: impl FnOnce(&mut SettingsView, &mut Context<SettingsView>),
) {
    view.update(cx, update).ok();
}

pub(crate) fn switch_item(
    title: &'static str,
    get: fn(&AppConfig) -> bool,
    set: fn(&mut AppConfig, bool),
) -> SettingItem {
    SettingItem::new(
        title,
        SettingField::switch(
            move |cx| read_config(cx, get),
            move |value, cx| update_config(cx, |c| set(c, value)),
        ),
    )
}

/// Where a wide field goes: under the description of its row. A long one takes
/// 60 % of the row, and beside it the field would end outside a window that is
/// narrow, or that was open while the UI scale was raised.
pub(crate) const WIDE_FIELD: Axis = Axis::Vertical;

/// A font picker row.
fn font_item(slot: FontSlot, select: &FontSelect, loading: bool, cx: &App) -> SettingItem {
    let (title, hint) = match slot {
        FontSlot::Interface => (AppText::UiFont, AppText::UiFontHint),
        FontSlot::Editor => (AppText::EditorFont, AppText::EditorFontHint),
    };
    let select = select.clone();
    SettingItem::new(
        tr_app(cx, title),
        SettingField::render(move |_, _, cx| font_field(&select, slot, loading, cx)),
    )
    .layout(WIDE_FIELD)
    .description(tr_app(cx, hint))
}

/// A number field; the setter receives values already clamped to `options`.
fn number_item(
    title: &'static str,
    options: NumberFieldOptions,
    get: fn(&AppConfig) -> f64,
    set: fn(&mut AppConfig, f64),
) -> SettingItem {
    SettingItem::new(
        title,
        SettingField::number_input(
            options,
            move |cx| read_config(cx, get),
            move |value, cx| update_config(cx, |c| set(c, value)),
        ),
    )
}

/// The palette for the color of new notes.
fn default_note_color(cx: &App) -> Div {
    let target = ColorTarget::NewNotes;
    let current = target.color(cx).unwrap_or_default();
    let swatches = Swatches::new(current, 14., move |choice, window, cx| {
        target.choose(choice, window, cx);
    });
    v_flex()
        .child(swatches.presets(cx))
        .child(swatches.own(PRESET_COLUMNS, MAX_OWN_COLORS, cx))
}

fn whole_percent(share: f32) -> f32 {
    (share * 100.).round()
}

/// Moves `slider` to `value` when a change made elsewhere (a page reset,
/// keyboard zoom) left it behind.
fn sync_slider(slider: &Entity<SliderState>, value: f32, window: &mut Window, cx: &mut App) {
    if (slider.read(cx).value().end() - value).abs() > f32::EPSILON {
        slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
    }
}

/// A slider with its value in percent beside it.
fn percent_slider(slider: &Entity<SliderState>, cx: &App) -> Div {
    let percent = slider.read(cx).value().end().round();
    h_flex()
        .w(ui_rems(240.))
        .max_w_full()
        .gap_3()
        .items_center()
        .child(div().flex_1().child(Slider::new(slider)))
        .child(
            div()
                .debug_selector(|| "percent".into())
                .w(ui_rems(44.))
                .text_sm()
                .text_right()
                .child(format!("{percent}%")),
        )
}

const fn theme_value(theme: ThemePreference) -> &'static str {
    match theme {
        ThemePreference::System => "system",
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
    }
}

const fn view_mode_value(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Edit => "edit",
        ViewMode::Split => "split",
        ViewMode::Preview => "preview",
    }
}

#[cfg(test)]
mod tests {
    use floret_core::config::{HotkeyConfig, ShortcutKeys};
    use floret_core::model::{NoteColor, Rgb};
    use floret_core::storage::AppDirs;
    use gpui_kit::{AnyWindowHandle, TestAppContext, VisualTestContext, px};

    use super::*;
    use crate::test_app::{TestApp, bounds, press, resize};

    fn open(app: &TestApp, page: SettingsPage, cx: &mut TestAppContext) -> AnyWindowHandle {
        cx.update(|cx| open_settings_window_at(page, cx));
        cx.run_until_parked();
        let window = app
            .state
            .read_with(cx, |state, _| state.windows.settings_window);
        window.expect("the settings opened")
    }

    #[gpui_kit::test]
    fn a_setting_can_be_searched_for(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = open(&app, SettingsPage::General, cx);
        resize(window, size(px(820.), px(20_000.)), cx);
        let look_for = |text: &str, cx: &mut TestAppContext| {
            cx.dispatch_action(window, FocusSearch);
            VisualTestContext::from_window(window, cx).simulate_keystrokes("secondary-a");
            VisualTestContext::from_window(window, cx).simulate_input(text);
            cx.run_until_parked();
        };
        let is_shown = |selector, cx: &mut TestAppContext| bounds(window, selector, cx).is_some();
        // By what it is called, on another page.
        look_for("link to a note", cx);
        assert!(is_shown("shortcut-MainLink", cx));
        assert!(!is_shown("shortcut-MainSearch", cx));
        // By its key.
        let key = Command::InApp(ShortcutId::MainSearch);
        let key = cx.update(|cx| key.keys_in_words(cx).remove(0));
        look_for(&key.to_lowercase(), cx);
        assert!(is_shown("shortcut-MainSearch", cx));
        assert!(!is_shown("shortcut-MainLink", cx));
        look_for("nothing is called that", cx);
        assert!(is_shown("settings-no-results", cx));

        // Whoever comes for a page sees it.
        open(&app, SettingsPage::Shortcuts, cx);
        assert!(is_shown("shortcut-MainLink", cx) && is_shown("shortcut-MainSearch", cx));
    }

    #[gpui_kit::test]
    fn a_page_is_only_reset_when_the_user_means_it(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = open(&app, SettingsPage::Tiles, cx);
        let change = |cx: &mut TestAppContext| {
            app.state.update(cx, |state, cx| {
                state.change_config(|config| config.tile_opacity = 0.5, cx);
            });
        };
        let opacity = |cx: &TestAppContext| {
            app.state
                .read_with(cx, |state, _| state.config().tile_opacity)
        };
        change(cx);
        for (key, expected) in [
            ("escape", 0.5),
            ("enter", AppConfig::default().tile_opacity),
        ] {
            window
                .update(cx, |_, window, cx| {
                    SettingsPage::Tiles.ask_to_reset(window, cx);
                })
                .expect("the window");
            cx.run_until_parked();
            assert_eq!(opacity(cx), 0.5);
            press(window, key, cx);
            cx.run_until_parked();
            assert_eq!(opacity(cx), expected, "after {key}");
        }
    }

    #[test]
    fn each_setting_is_reset_with_the_page_it_is_on() {
        // All of them, so that the compiler reminds of new ones.
        let mut config = AppConfig {
            schema_version: AppConfig::default().schema_version,
            locale: Some(Locale::TraditionalChinese),
            theme: ThemePreference::Dark,
            color_theme: ColorTheme::KohakuGems,
            launch_at_login: true,
            default_note_color: NoteColor::PRESETS[3],
            own_colors: vec![Rgb::from_u32(0x01_02_03)],
            paper_tint: 0.5,
            hotkeys: HotkeyConfig {
                new_note: None,
                toggle_notes: None,
                toggle_main: Some("CmdOrCtrl+Alt+M".into()),
            },
            shortcuts: vec![ShortcutKeys {
                command: ShortcutId::Bold.name().into(),
                keys: Vec::new(),
            }],
            close_to_tray: false,
            check_for_updates: false,
            remember_view_mode: false,
            default_view_mode: ViewMode::Edit,
            font_size: 20,
            tab_indent_size: 4,
            auto_save: false,
            auto_save_delay_ms: 1000,
            tile_render_markdown: false,
            tile_double_click_to_edit: false,
            tile_opacity: 0.5,
            tile_links: false,
            tile_link_resonance: false,
            tile_snapping: false,
            tile_docking: false,
            board_view: false,
            render_raw_html: false,
            keep_line_breaks: false,
            data_dir_override: Some("notes".into()),
            ui_scale: 1.5,
            ui_font_family: Some("Serif".into()),
            editor_font_family: Some("Mono".into()),
        };
        let expected = AppConfig {
            own_colors: config.own_colors.clone(),
            data_dir_override: config.data_dir_override.clone(),
            ..AppConfig::default()
        };
        for page in SettingsPage::ALL {
            let has_settings = !matches!(page, SettingsPage::Integrations | SettingsPage::Storage);
            assert_eq!(page.is_changed(&config), has_settings, "{page:?}");
            page.reset(&mut config);
            assert!(!page.is_changed(&config), "{page:?}");
        }
        assert_eq!(config, expected);
    }

    /// The UI scale is set in this very window, which keeps its size while the
    /// controls in it grow.
    #[gpui_kit::test]
    fn fields_stay_in_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        app.state.update(cx, |state, _| {
            let folder = r"C:\Users\Somebody\AppData\Local\Programs\Floret\data";
            state.set_own_place(Some(AppDirs::together_in(folder)));
        });
        for (page, selectors) in [
            (SettingsPage::Appearance, &["percent", "font-reset"][..]),
            (SettingsPage::Tiles, &["percent"][..]),
            (SettingsPage::Storage, &["move-to-own-place"][..]),
            // The rows with the most keys, and the one with the longest.
            (
                SettingsPage::Shortcuts,
                &[
                    "shortcut-QuickNoteClose",
                    "shortcut-ZoomIn",
                    "shortcut-TileMoveForward",
                ][..],
            ),
        ] {
            cx.update(|cx| open_settings_window_at(page, cx));
            cx.run_until_parked();
            let window = app
                .state
                .read_with(cx, |state, _| state.windows.settings_window)
                .expect("the settings opened");
            for scale in [1., 1.25, 1.5, 2.] {
                app.zoom(scale, cx);
                for width in [px(620.), px(700.), px(820.)] {
                    // High enough to draw every row.
                    resize(window, size(width, px(20_000.)), cx);
                    for selector in selectors {
                        let last = bounds(window, selector, cx).expect("drawn");
                        assert!(
                            last.right() < width,
                            "{selector} at {scale}: {last:?} in {width:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn dropdown_values_are_distinct() {
        let themes: Vec<_> = ThemePreference::ALL.map(theme_value).into();
        let modes: Vec<_> = ViewMode::ALL.map(view_mode_value).into();
        for values in [themes, modes] {
            let mut sorted = values.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), values.len());
        }
        // "system" must not parse as a shipped locale.
        assert_eq!(Locale::from_tag(SYSTEM_LOCALE), None);
    }

    #[test]
    fn pages_are_indexed_in_sidebar_order() {
        for (index, page) in SettingsPage::ALL.into_iter().enumerate() {
            assert_eq!(page.index(), index);
        }
        assert_eq!(page_index(SettingsPage::Shortcuts).page_ix, 4);
    }

    #[test]
    fn shares_are_shown_in_whole_percent() {
        assert_eq!(whole_percent(0.4), 40.);
        assert_eq!(whole_percent(1.0), 100.);
        assert_eq!(whole_percent(0.85), 85.);
    }
}
