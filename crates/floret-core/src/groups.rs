//! Tiles that share a window: below each other, or one at a time behind tabs.
//!
//! That is a matter of the desktop and not of the notes, so it is not stored with them
//! but in a file of its own ([`TILE_GROUPS_FILE_NAME`]). Without that file, every note
//! has a tile to itself again, and nothing else is lost.
//!
//! A group lasts as long as at least two notes in it are tiles ([`Note::tile_open`]).
//! Meanwhile, the place, the layer and the state of its window are those of the group,
//! and what the notes say about their own tiles waits for the time after.
//!
//! A window that is closed with all of its notes at once is remembered. When one of them
//! is opened again, they all come back ([`TileGroups::reopen`]).
//!
//! [`TILE_GROUPS_FILE_NAME`]: crate::storage::TILE_GROUPS_FILE_NAME

use std::collections::{BTreeSet, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{CoreError, Result};
use crate::model::{Note, NoteGeometry, NoteId, NoteKind};

/// Most tiles that can share a window. More than fit into one; keeps a runaway script
/// from making one that nobody can use.
pub const MAX_GROUP_MEMBERS: usize = 16;

/// Most closed windows to remember. The one closed first is forgotten first.
const MAX_CLOSED_GROUPS: usize = 10;

/// Identifier of a group. Like a [`NoteId`], it sorts by creation time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GroupId(Uuid);

impl fmt::Display for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// How the notes of a group share its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GroupLayout {
    /// Below each other. Each can be collapsed to its header.
    #[default]
    Stack,
    /// One at a time, with a tab for each.
    Tabs,
}

impl GroupLayout {
    /// The layout after clicking the button that changes it.
    pub fn toggled(self) -> Self {
        match self {
            Self::Stack => Self::Tabs,
            Self::Tabs => Self::Stack,
        }
    }
}

/// On which side of another note one is put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Before,
    After,
}

/// Notes whose tiles share a window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TileGroup {
    pub id: GroupId,
    #[serde(default)]
    layout: GroupLayout,
    /// At least two, in the order they are shown.
    members: Vec<NoteId>,
    /// The one that is in front when the window opens; see [`Self::front`].
    #[serde(default)]
    pub active_member: Option<NoteId>,
    /// The place and size of the window while it is not rolled up.
    #[serde(default)]
    pub geometry: NoteGeometry,
    /// With `always_on_top`, the layer of the window, as for a [`Note`].
    #[serde(default)]
    pub kind: NoteKind,
    #[serde(default)]
    pub always_on_top: bool,
    /// Whether the window is rolled up to its title bar.
    #[serde(default)]
    pub shaded: bool,
    /// Those of which a stack shows only the header.
    #[serde(default)]
    collapsed_members: Vec<NoteId>,
}

impl TileGroup {
    /// The window of `host`, before others join it.
    fn around(host: &Note, layout: GroupLayout) -> Self {
        Self {
            id: GroupId(Uuid::now_v7()),
            layout,
            members: vec![host.id],
            active_member: None,
            geometry: host.geometry.sanitized(),
            kind: host.kind,
            always_on_top: host.always_on_top,
            shaded: host.shaded,
            collapsed_members: Vec::new(),
        }
    }

    /// The notes in it, in the order they are shown.
    pub fn members(&self) -> &[NoteId] {
        &self.members
    }

    pub fn layout(&self) -> GroupLayout {
        self.layout
    }

    /// Changes how the notes share the window, and its height with that: a stack is as
    /// high as all of them, and tabs are as high as one.
    pub fn set_layout(&mut self, layout: GroupLayout) {
        if self.layout == layout {
            return;
        }
        self.layout = layout;
        let count = self.members.len() as f32;
        match layout {
            GroupLayout::Stack => self.geometry.height *= count,
            GroupLayout::Tabs => self.geometry.height /= count,
        }
    }

    pub fn contains(&self, note: NoteId) -> bool {
        self.members.contains(&note)
    }

    /// The note that is in front when the window opens.
    pub fn front(&self) -> NoteId {
        self.active_member
            .filter(|note| self.contains(*note))
            .unwrap_or(self.members[0])
    }

    /// Shows the note in front that is there in `before`, an earlier state of this group. If
    /// it has left since then, that is the one after it, or else the one before it.
    pub fn keep_front_of(&mut self, before: &Self) {
        let front = before.index_of(before.front()).unwrap_or(0);
        let (earlier, later) = before.members.split_at(front);
        let mut candidates = later.iter().chain(earlier.iter().rev());
        if let Some(note) = candidates.find(|note| self.contains(**note)) {
            self.active_member = Some(*note);
        }
    }

    pub fn is_collapsed(&self, note: NoteId) -> bool {
        self.collapsed_members.contains(&note)
    }

    /// Collapses a member to its header, or shows all of it again.
    pub fn set_collapsed(&mut self, note: NoteId, collapsed: bool) {
        self.collapsed_members.retain(|other| *other != note);
        if collapsed && self.contains(note) {
            self.collapsed_members.push(note);
        }
    }

    /// Moves a member to the place `index`, or to the last one if there are fewer.
    pub fn move_member(&mut self, note: NoteId, index: usize) {
        if let Some(from) = self.index_of(note) {
            self.members.remove(from);
            self.members.insert(index.min(self.members.len()), note);
        }
    }

    fn index_of(&self, note: NoteId) -> Option<usize> {
        self.members.iter().position(|member| *member == note)
    }

    /// This group with the notes that were in it `earlier`, which share it as they did then.
    /// The window stays where it is, and in its layer.
    fn with_members_of(&self, earlier: &Self) -> Self {
        let is_collapsed = |note: &&NoteId| {
            let group = if self.contains(**note) { self } else { earlier };
            group.is_collapsed(**note)
        };
        Self {
            layout: earlier.layout,
            members: earlier.members.clone(),
            geometry: NoteGeometry {
                x: self.geometry.x,
                y: self.geometry.y,
                ..earlier.geometry
            },
            collapsed_members: earlier
                .members
                .iter()
                .filter(is_collapsed)
                .copied()
                .collect(),
            ..self.clone()
        }
    }

    /// Makes room for one more: behind tabs, a window has the size of the largest tile,
    /// and a stack has the height of all of them.
    fn grow_for(&mut self, guest: &Note) {
        let size = guest.geometry.sanitized();
        match self.layout {
            GroupLayout::Stack => self.geometry.height += size.height,
            GroupLayout::Tabs => {
                self.geometry.width = self.geometry.width.max(size.width);
                self.geometry.height = self.geometry.height.max(size.height);
            }
        }
    }

    /// Takes a member out, and with it its share of the height of a stack.
    fn remove(&mut self, note: NoteId) {
        let Some(index) = self.index_of(note) else {
            return;
        };
        if self.layout == GroupLayout::Stack {
            let count = self.members.len() as f32;
            self.geometry.height *= (count - 1.) / count;
        }
        self.members.remove(index);
        self.collapsed_members.retain(|member| *member != note);
        if self.active_member == Some(note) {
            let next = self.members.get(index).or_else(|| self.members.last());
            self.active_member = next.copied();
        }
    }
}

/// The note that is left when a group ends. The window is left to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastMember {
    pub note: NoteId,
    window: NoteGeometry,
}

impl LastMember {
    /// The bounds of its tile from now on: where the group was, in its `own` size.
    pub fn geometry(&self, own: NoteGeometry) -> NoteGeometry {
        NoteGeometry {
            x: self.window.x,
            y: self.window.y,
            ..own
        }
    }
}

/// Where the tile of a note stands that has left the window at `window`, unless the user
/// says so: where it was before, in its `own` bounds, but not on the header of that window.
pub(crate) fn place_outside(own: NoteGeometry, window: NoteGeometry) -> NoteGeometry {
    const HEADER: f32 = 40.;
    let covers_header = (own.x - window.x).abs() < HEADER && (own.y - window.y).abs() < HEADER;
    if covers_header {
        NoteGeometry {
            x: window.x + HEADER,
            y: window.y + HEADER,
            ..own
        }
    } else {
        own
    }
}

/// What [`TileGroups::join`] has done.
#[derive(Debug, Clone, PartialEq)]
pub struct Joined {
    pub group: GroupId,
    /// Notes whose own groups have ended, because the others are in this one now.
    pub left_over: Vec<LastMember>,
}

/// The windows that some notes have for their tiles, for the way back to them. Nobody else is
/// in there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TileWindows {
    shared: Vec<TileGroup>,
    /// Notes with a window of their own, and its bounds.
    own: Vec<(NoteId, NoteGeometry)>,
    /// Notes whose tiles are closed.
    closed: Vec<NoteId>,
}

impl TileWindows {
    /// Those of `notes`. Whoever shares a window with one of them has to be there, too.
    pub fn of<'a>(notes: impl IntoIterator<Item = &'a Note>, groups: &TileGroups) -> Self {
        let mut windows = Self::default();
        for note in notes {
            match groups.of(note.id) {
                Some(group) if windows.shared.iter().any(|other| other.id == group.id) => {}
                Some(group) => windows.shared.push(group.clone()),
                None if note.tile_open => windows.own.push((note.id, note.geometry)),
                None => windows.closed.push(note.id),
            }
        }
        windows
    }

    /// All notes that this is about.
    pub fn notes(&self) -> impl Iterator<Item = NoteId> {
        let shared = self.shared.iter().flat_map(|group| &group.members);
        let own = self.own.iter().map(|(note, _)| note);
        shared.chain(own).chain(&self.closed).copied()
    }

    /// Those whose tiles are closed.
    pub fn closed(&self) -> &[NoteId] {
        &self.closed
    }

    /// Whether every note shares its window with the same others in both.
    pub(crate) fn has_same_company_as(&self, other: &Self) -> bool {
        let company = |windows: &Self| {
            let shared = windows.shared.iter().map(|group| &group.members[..]);
            let own = windows
                .own
                .iter()
                .map(|(note, _)| std::slice::from_ref(note));
            let open: BTreeSet<_> = shared
                .chain(own)
                .map(|notes| BTreeSet::from_iter(notes.iter().copied()))
                .collect();
            let closed: BTreeSet<_> = windows.closed.iter().copied().collect();
            (open, closed)
        };
        company(self) == company(other)
    }

    /// The bounds of the window with `note` in it.
    fn bounds_mut(&mut self, note: NoteId) -> Option<&mut NoteGeometry> {
        let mut shared = self.shared.iter_mut();
        let mut own = self.own.iter_mut();
        shared
            .find(|group| group.contains(note))
            .map(|group| &mut group.geometry)
            .or_else(|| {
                let own = own.find(|(other, _)| *other == note);
                own.map(|(_, geometry)| geometry)
            })
    }

    /// The same with the window of `note` in the place that it has in `now`.
    pub(crate) fn with_place_of(mut self, note: NoteId, mut now: Self) -> Self {
        if let (Some(place), Some(now)) = (self.bounds_mut(note), now.bounds_mut(note)) {
            (place.x, place.y) = (now.x, now.y);
        }
        self
    }

    /// Has `note` say about its own tile what it said then.
    pub(crate) fn restore(&self, note: &mut Note) {
        note.tile_open = !self.closed.contains(&note.id);
        if let Some((_, geometry)) = self.own.iter().find(|(own, _)| *own == note.id) {
            note.geometry = *geometry;
        }
    }
}

/// All groups of a library. A note is in at most one of them.
///
/// Unless something else is said, this is about those whose windows are open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TileGroups {
    pub(crate) open: Vec<TileGroup>,
    /// Those that were closed as a whole, the last one at the end; see [`Self::close`].
    pub(crate) closed: Vec<TileGroup>,
}

impl TileGroups {
    /// Drops what does not make sense in groups that were just read. What is left are
    /// members whose tiles are open, or closed if the window is, as `has_tile` says, each
    /// in the first group that names it, and groups with at least two of them.
    pub(crate) fn put_right(mut self, has_tile: impl Fn(NoteId, bool) -> bool) -> Self {
        let mut seen = HashSet::new();
        for (groups, is_open) in [(&mut self.open, true), (&mut self.closed, false)] {
            for group in groups.iter_mut() {
                let surplus: Vec<_> = group
                    .members
                    .iter()
                    .copied()
                    .filter(|note| !has_tile(*note, is_open) || !seen.insert(*note))
                    .collect();
                for note in surplus {
                    group.remove(note);
                }
                group.geometry = group.geometry.sanitized();
            }
            groups.retain(|group| group.members.len() > 1);
        }
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = &TileGroup> {
        self.open.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    pub fn get(&self, id: GroupId) -> Option<&TileGroup> {
        self.open.iter().find(|group| group.id == id)
    }

    pub fn get_mut(&mut self, id: GroupId) -> Option<&mut TileGroup> {
        self.open.iter_mut().find(|group| group.id == id)
    }

    /// The group that `note` is in.
    pub fn of(&self, note: NoteId) -> Option<&TileGroup> {
        self.open.iter().find(|group| group.contains(note))
    }

    pub fn of_mut(&mut self, note: NoteId) -> Option<&mut TileGroup> {
        self.open.iter_mut().find(|group| group.contains(note))
    }

    /// The group that `note` was in when its window was closed as a whole.
    pub fn closed_of(&self, note: NoteId) -> Option<&TileGroup> {
        self.closed.iter().find(|group| group.contains(note))
    }

    /// Puts the tiles of `guests` into the window of `host`, next to that one and in
    /// their order. They leave the groups they were in.
    ///
    /// If that window showed `host` alone, it becomes a group at the same place. Without a
    /// `layout`, that is a stack, and one that is a group already stays as it is. Which
    /// note is in front there is up to the caller ([`TileGroup::active_member`]).
    ///
    /// Nothing changes if that is not possible.
    pub fn join(
        &mut self,
        host: &Note,
        guests: &[&Note],
        layout: Option<GroupLayout>,
        side: Side,
    ) -> Result<Joined> {
        let mut all = HashSet::from([host.id]);
        if guests.is_empty() || !guests.iter().all(|guest| all.insert(guest.id)) {
            return Err(CoreError::InvalidGroup(
                "a group needs at least two different notes",
            ));
        }
        let mut groups = self.clone();
        let mut left_over = Vec::new();
        for guest in guests {
            let is_there = groups
                .of(host.id)
                .is_some_and(|group| group.contains(guest.id));
            if !is_there {
                left_over.extend(groups.leave(guest.id));
            }
        }
        left_over.retain(|last| !all.contains(&last.note));
        groups.forget_closed(host.id);

        let place = groups.open.iter().position(|group| group.contains(host.id));
        let (place, mut group) = match place {
            Some(place) => (place, groups.open.remove(place)),
            None => {
                let group = TileGroup::around(host, layout.unwrap_or_default());
                (groups.open.len(), group)
            }
        };
        if let Some(layout) = layout {
            group.set_layout(layout);
        }
        for guest in guests {
            match group.index_of(guest.id) {
                Some(index) => {
                    group.members.remove(index);
                }
                None => group.grow_for(guest),
            }
        }
        if group.members.len() + guests.len() > MAX_GROUP_MEMBERS {
            return Err(CoreError::InvalidGroup("too many notes for one window"));
        }
        let host = group.index_of(host.id).unwrap_or(0);
        let index = match side {
            Side::Before => host,
            Side::After => host + 1,
        };
        let ids = guests.iter().map(|guest| guest.id);
        group.members.splice(index..index, ids);

        let id = group.id;
        groups.open.insert(place, group);
        *self = groups;
        Ok(Joined {
            group: id,
            left_over,
        })
    }

    /// Gives the tile of `note` a window of its own again. If only one other note is left
    /// then, the group ends, too.
    pub fn leave(&mut self, note: NoteId) -> Option<LastMember> {
        self.forget_closed(note);
        let index = self.open.iter().position(|group| group.contains(note))?;
        self.open[index].remove(note);
        if self.open[index].members.len() > 1 {
            return None;
        }
        let group = self.open.remove(index);
        Some(LastMember {
            note: *group.members.first()?,
            window: group.geometry,
        })
    }

    /// Closes the tiles of `notes`. A window that goes with that is remembered for
    /// [`Self::reopen`]. Where others stay, the notes leave as by [`Self::leave`], and
    /// those that are left alone then are returned.
    pub fn close(&mut self, notes: &[NoteId]) -> Vec<LastMember> {
        let is_closing = |group: &mut TileGroup| {
            let mut members = group.members.iter();
            members.all(|member| notes.contains(member))
        };
        self.closed.extend(self.open.extract_if(.., is_closing));
        let surplus = self.closed.len().saturating_sub(MAX_CLOSED_GROUPS);
        self.closed.drain(..surplus);

        let mut left_over = Vec::new();
        for note in notes {
            if self.of(*note).is_some() {
                left_over.extend(self.leave(*note));
            }
        }
        left_over
    }

    /// Opens the window again that was closed with `note` in it, which is in front then.
    /// Returns all notes in it, and none if there is no such window.
    pub fn reopen(&mut self, note: NoteId) -> Vec<NoteId> {
        let index = self.closed.iter().position(|group| group.contains(note));
        let Some(index) = index else {
            return Vec::new();
        };
        let mut group = self.closed.remove(index);
        group.active_member = Some(note);
        let members = group.members.clone();
        self.open.push(group);
        members
    }

    /// Takes `note` out of the closed window it was in. There is nothing to come back to
    /// if only one other was there.
    fn forget_closed(&mut self, note: NoteId) {
        for group in &mut self.closed {
            group.remove(note);
        }
        self.closed.retain(|group| group.members.len() > 1);
    }

    /// Puts the notes of `windows` into the groups that they have there. One that has been
    /// there all the time only gets its members back.
    pub(crate) fn restore(&mut self, windows: &TileWindows) {
        let notes: HashSet<_> = windows.notes().collect();
        let is_about =
            |group: &mut TileGroup| group.members.iter().any(|note| notes.contains(note));
        let now: Vec<_> = self.open.extract_if(.., is_about).collect();
        for note in &notes {
            self.forget_closed(*note);
        }
        for earlier in &windows.shared {
            let group = now.iter().find(|group| group.id == earlier.id);
            let restored = group.map(|group| group.with_members_of(earlier));
            self.open.push(restored.unwrap_or_else(|| earlier.clone()));
        }
    }

    /// Ends a group. Each of its notes has a window of its own again.
    pub fn dissolve(&mut self, id: GroupId) {
        self.open.retain(|group| group.id != id);
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;

    fn tile(width: f32, height: f32) -> Note {
        let mut note = Note::new("");
        note.tile_open = true;
        note.geometry = NoteGeometry {
            x: 10.,
            y: 20.,
            width,
            height,
        };
        note
    }

    fn tiles<const N: usize>() -> [Note; N] {
        std::array::from_fn(|_| tile(300., 200.))
    }

    fn members(groups: &TileGroups, note: &Note) -> Vec<NoteId> {
        let group = groups.of(note.id);
        group.map_or(Vec::new(), |group| group.members().to_vec())
    }

    fn size(groups: &TileGroups, note: &Note) -> (f32, f32) {
        let geometry = groups.of(note.id).expect("a group").geometry;
        (geometry.width, geometry.height)
    }

    #[test]
    fn tiles_join_the_window_of_another() {
        let [a, b, c, d] = tiles();
        let mut groups = TileGroups::default();
        let joined = groups
            .join(&a, &[&b], Some(GroupLayout::Tabs), Side::After)
            .expect("join");
        assert_eq!(joined.left_over, []);
        assert_eq!(members(&groups, &a), [a.id, b.id]);
        assert_eq!(groups.of(b.id), groups.get(joined.group));
        let group = groups.get(joined.group).expect("the group");
        assert_eq!(group.layout(), GroupLayout::Tabs);
        assert_eq!(group.front(), a.id);

        // More of them, on either side of any member. The layout stays.
        let again = groups
            .join(&b, &[&c, &d], None, Side::Before)
            .expect("join");
        assert_eq!(again.group, joined.group);
        assert_eq!(members(&groups, &a), [a.id, c.id, d.id, b.id]);
        assert_eq!(groups.of(a.id).expect("group").layout(), GroupLayout::Tabs);

        // Those that are there already only move.
        let before = size(&groups, &a);
        groups
            .join(&d, &[&a], Some(GroupLayout::Tabs), Side::After)
            .expect("move");
        assert_eq!(members(&groups, &a), [c.id, d.id, a.id, b.id]);
        assert_eq!(size(&groups, &a), before);
        assert_eq!(groups.iter().count(), 1);
    }

    #[test]
    fn a_stack_is_as_high_as_all_of_its_notes() {
        let [a, b, c] = tiles();
        let mut groups = TileGroups::default();
        let join = |groups: &mut TileGroups, guest: &Note, layout| {
            groups
                .join(&a, &[guest], Some(layout), Side::After)
                .expect("join")
        };
        join(&mut groups, &b, GroupLayout::Tabs);
        assert_eq!(size(&groups, &a), (300., 200.));
        // The window that has tabs becomes a stack with the next one.
        join(&mut groups, &c, GroupLayout::Stack);
        assert_eq!(size(&groups, &a), (300., 600.));
        join(&mut groups, &c, GroupLayout::Tabs);
        assert_eq!(size(&groups, &a), (300., 200.));
    }

    #[test]
    fn a_note_that_leaves_does_not_cover_the_others() {
        let window = tile(300., 200.).geometry;
        let own = |x, y| NoteGeometry {
            x,
            y,
            width: 250.,
            height: 150.,
        };
        assert_eq!(place_outside(own(10., 20.), window), own(50., 60.));
        assert_eq!(place_outside(own(30., 0.), window), own(50., 60.));
        // The header can still be reached.
        assert_eq!(place_outside(own(10., 90.), window), own(10., 90.));
        assert_eq!(place_outside(own(-400., 20.), window), own(-400., 20.));
    }

    #[test]
    fn a_group_takes_over_the_window_of_its_host() {
        let mut host = tile(300., 200.);
        host.always_on_top = true;
        host.shaded = true;
        let mut wide = tile(500., 100.);
        wide.kind = NoteKind::Tile;
        let tall = tile(200., 400.);

        for (layout, expected) in [
            (GroupLayout::Tabs, (500., 400.)),
            (GroupLayout::Stack, (300., 700.)),
        ] {
            let mut groups = TileGroups::default();
            let joined = groups.join(&host, &[&wide, &tall], Some(layout), Side::After);
            let group = groups.get(joined.expect("join").group).expect("the group");
            assert!(group.always_on_top && group.shaded);
            assert_eq!(group.kind, NoteKind::Sticky);
            assert_eq!((group.geometry.x, group.geometry.y), (10., 20.));
            assert_eq!(size(&groups, &host), expected, "{layout:?}");
        }
    }

    #[test]
    fn a_note_is_in_one_group_only() {
        let [a, b, c, d, e] = tiles();
        let mut groups = TileGroups::default();
        let join = |groups: &mut TileGroups, host: &Note, guests: &[&Note]| {
            groups
                .join(host, guests, Some(GroupLayout::Tabs), Side::After)
                .expect("join")
        };
        join(&mut groups, &a, &[&b]);
        join(&mut groups, &c, &[&d, &e]);

        // The group of c goes on without e, but a is alone without b.
        let joined = join(&mut groups, &d, &[&b]);
        let left: Vec<_> = joined.left_over.iter().map(|last| last.note).collect();
        assert_eq!(left, [a.id]);
        assert_eq!(members(&groups, &b), [c.id, d.id, b.id, e.id]);
        assert_eq!(groups.of(a.id), None);

        // A whole group moves. Nobody is left over, not even in between.
        join(&mut groups, &a, &[&b, &c]);
        let joined = join(&mut groups, &d, &[&a, &b, &c]);
        assert_eq!(joined.left_over, []);
        assert_eq!(members(&groups, &e), [d.id, a.id, b.id, c.id, e.id]);
        assert_eq!(groups.iter().count(), 1);
    }

    #[test]
    fn impossible_groups_change_nothing() {
        let [a, b] = tiles();
        let many: Vec<_> = (0..MAX_GROUP_MEMBERS).map(|_| tile(300., 200.)).collect();
        let many: Vec<_> = many.iter().collect();
        let mut groups = TileGroups::default();
        groups
            .join(&a, &[&b], Some(GroupLayout::Tabs), Side::After)
            .expect("join");
        let before = groups.clone();
        for guests in [&[][..], &[&a], &[&b, &b], &many] {
            let joined = groups.join(&a, guests, Some(GroupLayout::Tabs), Side::After);
            assert_matches!(joined, Err(CoreError::InvalidGroup(_)));
            assert_eq!(groups, before);
        }
    }

    #[test]
    fn the_last_one_keeps_the_window_in_its_own_size() {
        let [a, b, c] = tiles();
        let mut groups = TileGroups::default();
        let id = groups
            .join(&a, &[&b, &c], Some(GroupLayout::Stack), Side::After)
            .expect("join")
            .group;
        let group = groups.get_mut(id).expect("the group");
        group.active_member = Some(b.id);
        group.set_collapsed(b.id, true);
        group.geometry.x = 700.;

        assert_eq!(groups.leave(b.id), None);
        assert_eq!(members(&groups, &a), [a.id, c.id]);
        assert_eq!(size(&groups, &a), (300., 400.), "without a third of it");
        let group = groups.get(id).expect("the group");
        assert_eq!(group.front(), c.id, "the one after it");
        assert!(!group.is_collapsed(b.id));

        let last = groups.leave(c.id).expect("the end");
        assert_eq!(last.note, a.id);
        let expected = NoteGeometry {
            x: 700.,
            ..a.geometry
        };
        assert_eq!(last.geometry(a.geometry), expected);
        assert!(groups.is_empty());
        assert_eq!(groups.leave(a.id), None);
    }

    #[test]
    fn another_note_comes_to_the_front_when_that_one_leaves() {
        let [a, b, c, d] = tiles();
        let mut groups = TileGroups::default();
        let joined = groups.join(&a, &[&b, &c, &d], None, Side::After);
        let id = joined.expect("join").group;
        let mut before = groups.get(id).expect("the group").clone();
        // As it is stored, without the one that is in front now.
        let front_without = |before: &TileGroup, gone: &[&Note]| {
            let mut group = groups.get(id).expect("the group").clone();
            for note in gone {
                group.remove(note.id);
            }
            group.keep_front_of(before);
            group.front()
        };
        before.active_member = Some(c.id);
        assert_eq!(front_without(&before, &[]), c.id);
        assert_eq!(front_without(&before, &[&a]), c.id);
        assert_eq!(front_without(&before, &[&c]), d.id);
        assert_eq!(front_without(&before, &[&c, &d]), b.id);
    }

    #[test]
    fn members_can_be_arranged_and_collapsed() {
        let [a, b, c, outsider] = tiles();
        let mut groups = TileGroups::default();
        let id = groups
            .join(&a, &[&b, &c], Some(GroupLayout::Stack), Side::After)
            .expect("join")
            .group;
        let group = groups.get_mut(id).expect("the group");
        for (note, index, expected) in [
            (a.id, 1, [b.id, a.id, c.id]),
            (b.id, 9, [a.id, c.id, b.id]),
            (b.id, 0, [b.id, a.id, c.id]),
            (outsider.id, 0, [b.id, a.id, c.id]),
        ] {
            group.move_member(note, index);
            assert_eq!(group.members(), expected);
        }

        group.set_collapsed(a.id, true);
        group.set_collapsed(a.id, true);
        group.set_collapsed(outsider.id, true);
        assert!(group.is_collapsed(a.id) && !group.is_collapsed(outsider.id));
        group.set_collapsed(a.id, false);
        assert!(!group.is_collapsed(a.id));

        groups.dissolve(id);
        assert!(groups.is_empty());
    }

    #[test]
    fn a_window_that_is_closed_comes_back_with_all_its_notes() {
        let [a, b, c, d] = tiles();
        let mut groups = TileGroups::default();
        let joined = groups.join(&a, &[&b, &c], Some(GroupLayout::Tabs), Side::After);
        let id = joined.expect("join").group;
        let group = groups.get_mut(id).expect("the group");
        group.active_member = Some(b.id);
        group.geometry.x = 700.;
        let before = group.clone();

        assert_eq!(groups.close(&[c.id, a.id, b.id, d.id]), []);
        assert!(groups.is_empty());
        assert_eq!((groups.of(a.id), groups.get(id)), (None, None));
        assert_eq!(groups.closed_of(b.id), Some(&before));
        // Closing them once more changes nothing.
        let closed = groups.clone();
        assert_eq!(groups.close(&[a.id]), []);
        assert_eq!(groups, closed);

        assert_eq!(groups.reopen(d.id), []);
        assert_eq!(groups.reopen(c.id), [a.id, b.id, c.id]);
        let expected = TileGroup {
            active_member: Some(c.id),
            ..before
        };
        assert_eq!(groups.of(a.id), Some(&expected));
        assert_eq!(groups.closed_of(c.id), None);
        assert_eq!(groups.reopen(c.id), [], "it is open");
    }

    #[test]
    fn a_window_is_remembered_with_those_that_closed_with_it() {
        let [a, b, c, d] = tiles();
        let mut groups = TileGroups::default();
        let join = |groups: &mut TileGroups, host: &Note, guests: &[&Note]| {
            let joined = groups.join(host, guests, None, Side::After);
            joined.expect("join").left_over
        };
        join(&mut groups, &a, &[&b, &c]);
        // One leaves, the others stay.
        assert_eq!(groups.close(&[a.id]), []);
        assert_eq!(groups.closed_of(a.id), None);
        assert_eq!(members(&groups, &b), [b.id, c.id]);
        groups.close(&[b.id, c.id]);

        // Elsewhere is elsewhere, and one alone is no window to remember.
        assert_eq!(join(&mut groups, &d, &[&b]), []);
        assert_eq!(members(&groups, &b), [d.id, b.id]);
        assert_eq!(groups.closed_of(c.id), None);
        groups.close(&[b.id, d.id]);
        join(&mut groups, &b, &[&c]);
        assert_eq!(groups.closed_of(d.id), None);
        groups.close(&[b.id, c.id]);
        assert_eq!(groups.leave(c.id), None, "deleted");
        assert_eq!(groups, TileGroups::default());
    }

    #[test]
    fn only_so_many_closed_windows_are_remembered() {
        let mut groups = TileGroups::default();
        let firsts: Vec<_> = (0..MAX_CLOSED_GROUPS + 2)
            .map(|_| {
                let [host, guest] = tiles();
                let joined = groups.join(&host, &[&guest], None, Side::After);
                joined.expect("join");
                groups.close(&[host.id, guest.id]);
                host.id
            })
            .collect();
        let is_remembered = |id: &NoteId| groups.closed_of(*id).is_some();
        let (forgotten, remembered) = firsts.split_at(2);
        assert!(!forgotten.iter().any(is_remembered));
        assert!(remembered.iter().all(is_remembered));
    }

    #[test]
    fn a_window_gets_back_who_was_in_it_and_nothing_else() {
        let [a, b, c, d] = tiles();
        let mut groups = TileGroups::default();
        let joined = groups.join(&a, &[&b, &c], Some(GroupLayout::Stack), Side::After);
        let id = joined.expect("join").group;
        let group = groups.get_mut(id).expect("the group");
        group.set_collapsed(b.id, true);
        let before = TileWindows::of([&a, &b, &c, &d], &groups);
        assert_eq!(before.shared.len(), 1);
        assert_eq!(before.own, [(d.id, d.geometry)]);

        groups.leave(b.id);
        let joined = groups.join(&a, &[&d], Some(GroupLayout::Tabs), Side::Before);
        joined.expect("join");
        let group = groups.get_mut(id).expect("the group");
        // What has been done to it since then is no matter of who is in it.
        group.set_collapsed(a.id, true);
        group.always_on_top = true;
        group.geometry.x = 700.;
        let after = TileWindows::of([&d, &c, &b, &a], &groups);
        assert!(!after.has_same_company_as(&before));

        groups.restore(&before);
        let restored = TileWindows::of([&d, &c, &b, &a], &groups);
        assert!(restored.has_same_company_as(&before));
        let group = groups.get(id).expect("the group");
        assert_eq!(group.members(), [a.id, b.id, c.id]);
        assert_eq!(group.layout(), GroupLayout::Stack);
        assert_eq!(size(&groups, &a), (300., 600.));
        assert!(group.is_collapsed(a.id) && group.is_collapsed(b.id));
        assert!(group.always_on_top);
        assert_eq!(group.geometry.x, 700.);

        // One that has ended begins again as it was.
        let before = TileWindows::of([&a, &b, &c], &groups);
        let ended = groups.get(id).expect("the group").clone();
        groups.leave(a.id);
        groups.leave(b.id);
        assert!(groups.is_empty());
        groups.restore(&before);
        assert_eq!(groups.get(id), Some(&ended));
    }

    #[test]
    fn stored_groups_are_put_right() {
        let [a, b, c, d, e, f] = tiles();
        let group = |members: &[&Note]| TileGroup {
            members: members.iter().map(|note| note.id).collect(),
            active_member: Some(e.id),
            geometry: NoteGeometry {
                height: f32::NAN,
                ..NoteGeometry::default()
            },
            ..TileGroup::around(&a, GroupLayout::Tabs)
        };
        let stored = TileGroups {
            open: vec![
                group(&[&a, &e, &b, &a]),
                // b is in the first one, and one alone makes no group.
                group(&[&b, &c]),
                group(&[&d, &e]),
                group(&[]),
            ],
            closed: vec![group(&[&c, &e, &f]), group(&[&d, &a])],
        };
        let is_open = |id| ![e.id, f.id].contains(&id);
        let groups = stored.put_right(|id, open| is_open(id) == open);
        let ids = |groups: &[TileGroup]| -> Vec<Vec<NoteId>> {
            groups.iter().map(|group| group.members.clone()).collect()
        };
        assert_eq!(ids(&groups.open), [[b.id, a.id]]);
        assert_eq!(ids(&groups.closed), [[e.id, f.id]]);
        let group = groups.of(a.id).expect("the group");
        assert!(group.contains(group.front()));
        assert_eq!(group.geometry, NoteGeometry::default());
    }

    #[test]
    fn a_group_is_written_in_plain_words() {
        let [a, b] = tiles();
        let mut groups = TileGroups::default();
        groups
            .join(&a, &[&b], Some(GroupLayout::Tabs), Side::After)
            .expect("join");
        let group = groups.of(a.id).expect("the group");
        let json = serde_json::to_value(group).expect("serialize");
        assert_eq!(json["layout"], "tabs");
        assert_eq!(json["members"], serde_json::json!([a.id, b.id]));
        let read: TileGroup = serde_json::from_value(json).expect("deserialize");
        assert_eq!(&read, group);

        // Only what a group cannot do without has to be there.
        let bare = serde_json::json!({ "id": group.id, "members": [a.id, b.id] });
        let read: TileGroup = serde_json::from_value(bare).expect("deserialize");
        assert_eq!(read.layout(), GroupLayout::Stack);
        assert_eq!(read.front(), a.id);
    }
}
