//! Notes on a board: a card for each of them, and lines for the links between them.
//! [`AppConfig::board_view`](floret_core::config::AppConfig::board_view) switches it off.
//!
//! A board is another view of notes that are there anyway. A card shows its note, and a
//! line is a link that a note has. The board only says where things are
//! ([`floret_core::boards`]). So whatever is done to a note here is seen on its tile as
//! well, and nothing is lost with a board.
//!
//! What is drawn ([`picture`]) hears nothing of the pointer. One surface on top of it
//! does, and asks the [`Scene`] what is there ([`drag`]), and the texts of the cards what in
//! them ([`spots`]). What can be done to the board is in [`changes`], [`fitting`] and
//! [`pasting`], and the ways there are keys (below), the [`header`] and [`menus`].
//!
//! The [main window](crate::views::main_window) shows the board, and next to it the note
//! that is being edited.

mod cards;
mod changes;
mod curve;
mod drag;
mod fitting;
mod header;
mod menus;
mod pasting;
mod picture;
mod scaled;
mod scene;
mod spots;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
mod viewport;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use floret_core::boards::{Area, Board, BoardId, Camera, MAX_ZOOM, MIN_ZOOM};
use floret_core::model::NoteId;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Point, Render, Size, Styled as _, Subscription, Task,
    Window, div,
};

use self::cards::CardText;
use self::drag::Drag;
use self::fitting::Fitting;
use self::scene::{Moves, Scene, Selection, Target};
use self::spots::CardSpot;
use self::viewport::Viewport;
use crate::actions::{
    AddNotesToBoard, BOARD_CONTEXT, ClearSelection, FitBoard, FrameSelection, MagnifyBoard,
    MoveSelection, NaturalBoardSize, OpenSelection, RedoBoardChange, RemoveSelection, SelectAll,
    SelectNextCard, SelectPreviousCard, ShrinkBoard, UndoBoardChange,
};
use crate::open_board::HistoryStep;
use crate::state::{AppState, FloretAppGlobal};
use crate::theme::current_ui_scale;
use crate::views::step_around;

/// How long the board has to be at rest until it is stored what is in sight, and where the
/// arrow keys have moved things.
const SAVE_DELAY: Duration = Duration::from_millis(600);
/// Things that are moved go to places that are a multiple of this, in pixels of the board.
const GRID: f32 = 10.;
/// How far the arrow keys go in one step, and with Shift.
const STEP: f32 = GRID;
const FAR_STEP: f32 = 10. * GRID;
/// By how much one press of a button or a key zooms.
const ZOOM_STEP: f32 = 1.25;

/// What the board cannot do by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoardEvent {
    /// Edit this note next to the board.
    EditNote(NoteId),
    /// Show this note instead of the board.
    OpenNote(NoteId),
    /// Let the user choose which notes to add.
    ChooseNotes,
}

/// Where the user has looked last.
#[derive(Debug, Clone, Copy, Default)]
struct Look {
    camera: Camera,
    /// How large the board was in the window when it was last seen like this.
    room: Size<Pixels>,
}

pub(crate) struct BoardView {
    app: Entity<AppState>,
    /// The board that all of this belongs to.
    board: Option<BoardId>,
    /// What is in sight. That is somewhere else than `look` while there is too little room
    /// for the selected card there.
    camera: Camera,
    look: Look,
    /// The zoom that the user has asked for. That of the camera is the closest one there
    /// is, so many small steps would get nowhere with it.
    zoom: f32,
    /// Where the board is in the window, as far as it has been drawn.
    bounds: Bounds<Pixels>,
    /// Nobody has looked at the board yet. All of it comes into sight as soon as it is
    /// known how much room there is.
    is_unseen: bool,
    scene: Scene,
    cards: HashMap<NoteId, CardText>,
    selection: Selection,
    /// What is under the pointer while no button is held, and in the text of a card.
    hover: Target,
    hovered_spot: Option<CardSpot>,
    drag: Option<Drag>,
    /// What the last click has done something with.
    used_spot: Option<CardSpot>,
    /// Where things are on their way to another place, which is not stored yet.
    moves: Moves,
    /// The cards whose notes are being measured, and how many changes there were to the board
    /// before those that belong together with their new sizes.
    fittings: Vec<Fitting>,
    steps_before_fitting: usize,
    /// How high cards are that follow their notes, as far as that has been worked out.
    heights: HashMap<NoteId, f32>,
    /// What the menu was opened for, and at which point of the board.
    menu_target: (Target, (f32, f32)),
    focus_handle: FocusHandle,
    camera_save: Option<Task<()>>,
    moves_save: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<BoardEvent> for BoardView {}

impl Focusable for BoardView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BoardView {
    /// Shows the board that is open; see [`AppState::open_board`].
    pub fn new(cx: &mut Context<Self>) -> Self {
        let app = FloretAppGlobal::state(cx);
        let subscriptions = vec![
            cx.observe(&app, |this, _, cx| this.sync(cx)),
            cx.on_release(|this, cx| this.close(cx)),
            cx.on_app_quit(|this, cx| {
                this.save(cx);
                async {}
            }),
        ];
        let mut this = Self {
            app,
            board: None,
            camera: Camera::default(),
            look: Look::default(),
            zoom: 1.,
            bounds: Bounds::default(),
            is_unseen: false,
            scene: Scene::default(),
            cards: HashMap::new(),
            selection: Selection::default(),
            hover: Target::Board,
            hovered_spot: None,
            drag: None,
            used_spot: None,
            moves: Moves::default(),
            fittings: Vec::new(),
            steps_before_fitting: 0,
            heights: HashMap::new(),
            menu_target: (Target::Board, (0., 0.)),
            focus_handle: cx.focus_handle(),
            camera_save: None,
            moves_save: None,
            _subscriptions: subscriptions,
        };
        this.sync(cx);
        let active = this.app.read(cx).active_note_id();
        if let Some(active) = active.filter(|id| this.scene.card(*id).is_some()) {
            this.selection = Selection::of_card(active);
            this.refresh(cx);
        }
        this
    }

    /// Closes the board in the state as well. To be called before the view goes, as
    /// another one may open a board right after that.
    pub fn close(&mut self, cx: &mut App) {
        if self.board.is_some() {
            self.save(cx);
            self.board = None;
            self.app.update(cx, |state, cx| state.close_board(cx));
        }
    }

    /// Shows what the state has: maybe another board, or other notes and links.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let open = self.app.read(cx).board();
        let open = open.map(|board| (board.id, board.camera));
        if self.board != open.map(|(id, _)| id) {
            self.board = open.map(|(id, _)| id);
            let camera = open.and_then(|(_, camera)| camera);
            self.is_unseen = camera.is_none();
            self.camera = camera.unwrap_or_default();
            self.look = Look {
                camera: self.camera,
                room: self.bounds.size,
            };
            self.zoom = self.camera.zoom;
            self.selection = Selection::default();
            self.hover = Target::Board;
            self.hovered_spot = None;
            self.drag = None;
            self.moves = Moves::default();
            self.fittings.clear();
            self.heights.clear();
            // What is still to be stored is of the other board.
            self.camera_save = None;
            self.moves_save = None;
        }
        self.refresh(cx);
        self.see_if_unseen(cx);
    }

    /// Works out anew what there is to be seen.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        self.scene = state.board().map_or_else(Scene::default, |board| {
            let notes: Vec<_> = board.cards().iter().map(|card| card.note).collect();
            Scene::new(
                board,
                &state.links_between(&notes),
                &self.unstored_places(board),
                |note| state.note(note).is_some(),
                &self.selection.cards,
            )
        });
        self.selection.keep_only(&self.scene);
        if self.cards.len() > self.scene.cards.len() {
            let shown: HashSet<_> = self.scene.cards.iter().map(|(note, _)| *note).collect();
            self.cards.retain(|note, _| shown.contains(note));
        }
        cx.notify();
    }

    /// Where things are somewhere else than `board` says.
    fn unstored_places(&self, board: &Board) -> Moves {
        let mut places = self.moves.clone();
        let whole = board
            .cards()
            .iter()
            .filter(|card| card.size_before.is_some());
        for card in whole {
            if let Some(height) = self.heights.get(&card.note) {
                let area = Area {
                    height: *height,
                    ..card.area
                };
                places.cards.entry(card.note).or_insert(area);
            }
        }
        places
    }

    /// Stores what has not been stored yet.
    fn save(&mut self, cx: &mut App) {
        self.store_moves(cx);
        self.save_camera(cx);
    }

    // ----- What is in sight ----------------------------------------------------

    fn viewport(&self, cx: &App) -> Viewport {
        Viewport {
            bounds: self.bounds,
            ui_scale: current_ui_scale(cx),
            camera: self.camera,
        }
    }

    /// The board has got more room in the window, or less. The card that is selected stays
    /// in sight, for example when its note is opened next to the board. When that is closed,
    /// everything is where it was.
    fn set_bounds(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let selected = self.single_card().and_then(|note| self.scene.card(note));
        let sight = self.viewport(cx).in_sight();
        self.bounds = bounds;
        self.see_if_unseen(cx);
        let Look { camera, room } = self.look;
        let has_room = bounds.size.width >= room.width && bounds.size.height >= room.height;
        self.camera = match selected.filter(|area| area.overlaps(sight)) {
            Some(area) if !has_room => {
                let looking = Viewport {
                    camera,
                    ..self.viewport(cx)
                };
                looking.with_in_sight(area)
            }
            _ => camera,
        };
        if self.camera == camera {
            self.look.room = bounds.size;
        }
        cx.notify();
    }

    fn see_if_unseen(&mut self, cx: &mut Context<Self>) {
        if self.is_unseen && !self.bounds.is_empty() {
            self.is_unseen = false;
            self.fit(cx);
        }
    }

    fn look_at(&mut self, camera: Camera, cx: &mut Context<Self>) {
        self.zoom = camera.zoom;
        if self.camera == camera {
            return;
        }
        self.camera = camera;
        self.look = Look {
            camera,
            room: self.bounds.size,
        };
        self.camera_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| this.save_camera(cx)).ok();
        }));
        cx.notify();
    }

    fn save_camera(&mut self, cx: &mut App) {
        let board = self.app.read(cx).board();
        // Else all of it would come into sight the next time, and not what is now.
        let is_first_look = !self.is_unseen && board.is_some_and(|board| board.camera.is_none());
        if self.camera_save.take().is_some() || is_first_look {
            let camera = self.look.camera;
            self.app.update(cx, |state, _| state.save_camera(camera));
        }
    }

    /// Shows the board larger or smaller. What is at `position` in the window stays there.
    fn zoom_to(&mut self, zoom: f32, position: Point<Pixels>, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.look_at(self.viewport(cx).zoomed(zoom, position), cx);
        self.zoom = zoom;
    }

    /// Zooms without a pointer that says what is to stay where it is: that is what is
    /// selected, or else the middle.
    fn zoom_in_place(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let viewport = self.viewport(cx);
        let selected = self.scene.bounds_of(&self.selection).map(Area::center);
        let position = selected
            .filter(|place| viewport.in_sight().contains(*place))
            .map(|place| self.bounds.origin + viewport.place(place));
        let position = position.unwrap_or_else(|| self.bounds.center());
        self.zoom_to(zoom, position, cx);
    }

    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.zoom_in_place(self.zoom * factor, cx);
    }

    /// Brings everything into sight.
    fn fit(&mut self, cx: &mut Context<Self>) {
        if let Some(area) = self.scene.bounds() {
            self.look_at(self.viewport(cx).fitted(area), cx);
        }
    }

    fn bring_into_sight(&mut self, area: Area, cx: &mut Context<Self>) {
        self.look_at(self.viewport(cx).with_in_sight(area), cx);
    }

    // ----- The selection -------------------------------------------------------

    /// Selects this and nothing else.
    fn select(&mut self, selection: Selection, cx: &mut Context<Self>) {
        if self.selection != selection {
            self.selection = selection;
            self.refresh(cx);
        }
        self.tell_active_note(cx);
    }

    /// Makes the note of a single selected card the active one, which the list of notes
    /// marks and the shortcuts of the window are about.
    fn tell_active_note(&mut self, cx: &mut Context<Self>) {
        if let Some(note) = self.single_card() {
            self.app
                .update(cx, |state, cx| state.set_active_note(Some(note), cx));
        }
    }

    /// The card that is selected, if there is nothing else.
    fn single_card(&self) -> Option<NoteId> {
        match (
            self.selection.cards.as_slice(),
            self.selection.frames.as_slice(),
        ) {
            ([note], []) => Some(*note),
            _ => None,
        }
    }

    /// The notes whose cards are selected.
    pub fn selected_notes(&self) -> &[NoteId] {
        &self.selection.cards
    }

    /// Selects the card of a note and brings it into sight. `false` if it has none.
    pub fn show_note(&mut self, note: NoteId, cx: &mut Context<Self>) -> bool {
        let Some(area) = self.scene.card(note) else {
            return false;
        };
        self.select(Selection::of_card(note), cx);
        self.bring_into_sight(area, cx);
        true
    }

    /// Selects the card after the one that is selected, or before it: from the upper left
    /// to the lower right, and from the last one to the first.
    fn select_next(&mut self, step: isize, cx: &mut Context<Self>) {
        let mut cards = self.scene.cards.clone();
        cards.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        let current = self.single_card();
        let at = current.and_then(|note| cards.iter().position(|(id, _)| *id == note));
        let next = match at {
            Some(at) => step_around(at, step, cards.len()),
            None if step > 0 => 0,
            None => cards.len().saturating_sub(1),
        };
        if let Some((note, _)) = cards.get(next) {
            self.show_note(*note, cx);
        }
    }

    /// How many cards and lines there are to be seen.
    pub fn counts(&self) -> (usize, usize) {
        (self.scene.cards.len(), self.scene.lines.len())
    }

    // ----- Keys ----------------------------------------------------------------

    /// Moves what is selected, or else what is in sight.
    fn on_move_selection(
        &mut self,
        action: &MoveSelection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = if action.is_far { FAR_STEP } else { STEP };
        let (x, y) = action.towards.outwards();
        let offset = (x * step, y * step);
        let moved = self.scene.moved_with(&self.selection);
        if moved.cards.is_empty() && moved.frames.is_empty() {
            let camera = Camera {
                x: self.camera.x + offset.0 * 4.,
                y: self.camera.y + offset.1 * 4.,
                ..self.camera
            };
            self.look_at(camera.sanitized(), cx);
            return;
        }
        // Each press would be one step for "undo" otherwise.
        self.move_for_now(self.scene.places_of(&moved).moved_by(offset), cx);
        if let Some(area) = self.scene.bounds_of(&self.selection) {
            self.bring_into_sight(area, cx);
        }
    }

    /// Shows things where `moves` says. That is stored once it has been the same for a while.
    fn move_for_now(&mut self, moves: Moves, cx: &mut Context<Self>) {
        self.moves = moves;
        self.moves_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| this.store_moves(cx)).ok();
        }));
        self.refresh(cx);
    }

    fn on_open_selection(
        &mut self,
        _: &OpenSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = match (
            self.selection.line,
            self.selection.cards.as_slice(),
            self.selection.frames.as_slice(),
        ) {
            (Some((from, to)), ..) => Target::Line(from, to),
            (None, [note, ..], _) => Target::Card(*note),
            (None, [], [frame, ..]) => Target::Frame(*frame),
            (None, [], []) => return,
        };
        self.open(target, window, cx);
    }

    /// Does what a double click on `target` does.
    fn open(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            Target::Card(note) | Target::Dot(note, _) => self.edit_note(note, cx),
            Target::CardCorner(note) => self.toggle_whole_cards(&[note], cx),
            Target::Frame(frame) | Target::FrameCorner(frame) => {
                self.prompt_frame_title(frame, window, cx);
            }
            Target::Line(from, to) => self.prompt_link_label((from, to), window, cx),
            Target::Board => {}
        }
    }

    fn edit_note(&mut self, note: NoteId, cx: &mut Context<Self>) {
        self.select(Selection::of_card(note), cx);
        cx.emit(BoardEvent::EditNote(note));
    }

    fn on_select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select(self.scene.everything(), cx);
    }

    /// Escape. While something is dragged, that hears of it first.
    fn on_clear_selection(&mut self, _: &ClearSelection, _: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            cx.propagate();
        }
        self.select(Selection::default(), cx);
    }

    fn step(&mut self, step: HistoryStep, cx: &mut Context<Self>) {
        self.store_moves(cx);
        self.app.update(cx, |state, cx| state.step_board(step, cx));
    }
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = self.viewport(cx);
        let shows_text = self.shows_text(viewport, window, cx);
        self.read_cards(viewport, shows_text, cx);
        let ground = self.render_ground(viewport, cx);
        let picture = self.render_picture(viewport, shows_text, window, cx);
        let fittings = self.render_fittings(window, cx);
        let surface = self.render_surface(cx);
        v_flex()
            .size_full()
            .min_w_0()
            .key_context(BOARD_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_move_selection))
            .on_action(cx.listener(Self::on_open_selection))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_clear_selection))
            .on_action(cx.listener(|this, _: &RemoveSelection, _, cx| this.remove_selection(cx)))
            .on_action(cx.listener(|this, _: &SelectNextCard, _, cx| this.select_next(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPreviousCard, _, cx| this.select_next(-1, cx)))
            .on_action(cx.listener(|this, _: &UndoBoardChange, _, cx| {
                this.step(HistoryStep::Undo, cx);
            }))
            .on_action(cx.listener(|this, _: &RedoBoardChange, _, cx| {
                this.step(HistoryStep::Redo, cx);
            }))
            .on_action(cx.listener(|_, _: &AddNotesToBoard, _, cx| {
                cx.emit(BoardEvent::ChooseNotes);
            }))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(|this, _: &FrameSelection, window, cx| {
                this.frame_selection(window, cx);
            }))
            .on_action(cx.listener(|this, _: &MagnifyBoard, _, cx| this.zoom_by(ZOOM_STEP, cx)))
            .on_action(cx.listener(|this, _: &ShrinkBoard, _, cx| this.zoom_by(1. / ZOOM_STEP, cx)))
            .on_action(cx.listener(|this, _: &NaturalBoardSize, _, cx| {
                this.zoom_in_place(1., cx);
            }))
            .on_action(cx.listener(|this, _: &FitBoard, _, cx| this.fit(cx)))
            .child(self.render_header(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(cx.theme().background)
                    .child(ground)
                    .children(picture)
                    .children(fittings)
                    .child(surface),
            )
    }
}

/// `value`, or the closest multiple of [`GRID`].
fn snapped(value: f32, is_free: bool) -> f32 {
    if is_free {
        value
    } else {
        (value / GRID).round() * GRID
    }
}

/// `area` at the closest place on the grid.
fn on_grid(area: Area) -> Area {
    Area {
        x: snapped(area.x, false),
        y: snapped(area.y, false),
        ..area
    }
}
