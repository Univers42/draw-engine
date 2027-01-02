//! The scene: elements in z-order, addressable by id.
//!
//! # Why a `Vec`, not a `HashMap` plus an order list
//!
//! The obvious shape is `HashMap<String, DrawElement>` for lookup plus `Vec<String>` for
//! z-order, and it was measurably the wrong one. Walking the scene in order then costs a
//! **string-keyed hash lookup per element**, and walking the scene in order is what
//! every frame and every pointer event does. At 50k elements that was ~5ms per frame
//! spent hashing ids — far more than the work it was hashing them to reach, and enough
//! on its own to miss 60fps with nothing moving.
//!
//! Elements now live in one `Vec` in z-order and the map holds indices. Iteration is a
//! contiguous scan with no hashing at all; lookup by id is unchanged.
//!
//! Tombstones stay in the `Vec` — deletion is soft, so the merge rule can tell "deleted"
//! from "never seen" — and are skipped by the ordered iterators.
//!
//! # Why the elements are behind `Rc`
//!
//! Undo takes a snapshot of the whole scene on every mutation. Holding elements
//! directly meant deep-copying every one of them — three `String`s and a point vector
//! apiece — for the act of drawing a single shape, so the cost of drawing grew with the
//! size of the board.
//!
//! Behind an `Rc`, a snapshot is a vector of refcount bumps. Mutation goes through
//! `Rc::make_mut`, which clones an element only when a snapshot still refers to it —
//! so the first change after a snapshot copies that one element and nothing else. This
//! engine is single-threaded (it runs in one WASM instance), so `Rc` is the right tool
//! and `Arc` would only add atomics.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::camera::WorldBounds;
use crate::scene::element::DrawElement;
use crate::scene::geometry::grown_by;

/// A revision number no other change, in any scene, has had.
///
/// One counter for the whole process rather than one per scene: the painter keys its
/// cached layers on these numbers, and a scene loaded wholesale used to start counting
/// again from nothing — so a layer painted for the old scene could carry the same number
/// as the new one, match, and be shown in its place.
fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// An element as the scene holds it. From here on its boxes and its shape are kept,
/// which is safe because nothing edits it but [`change`].
fn held(element: DrawElement) -> Rc<DrawElement> {
    element.boxes.start();
    Rc::new(element)
}

/// Changes an element behind its `Rc`, copying it first when somebody else holds it too.
///
/// **The one `Rc::make_mut` of an element there is**: it lets go of what is kept of it
/// ([`crate::scene::geometry::KeptBoxes`]). One anywhere else would leave the element with
/// the box it had — hidden while it is in view, or missed by the pointer — or painted in the
/// shape it had. None is kept while `f` runs, which may measure what it is half way through
/// changing.
pub(crate) fn change(element: &mut Rc<DrawElement>, f: impl FnOnce(&mut DrawElement)) {
    let element = Rc::make_mut(element);
    element.boxes.stop();
    f(element);
    element.boxes.start();
}

/// One change to a scene, as the painter needs to know it: see [`Scene::changes_since`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A new element, put on top of everything.
    Appended(String),
    /// An existing element, changed where it stands.
    Touched(String),
    /// These, put side by side somewhere in the stack; the rest keeps its order.
    Placed(Vec<String>),
    /// Taken out of the stack for good, and in no group.
    Removed(String),
    /// Anything else that moves elements in the stack or takes one out of it.
    Rearranged,
}

/// How many changes the journal keeps, at least three quarters of it. A painter whose
/// picture is older than that simply draws it again.
const JOURNAL_CAP: usize = 1024;

thread_local! {
    static WALKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many walks of a whole scene have been asked for on this thread: every
/// [`Scene::iter_ordered`] and [`Scene::iter_places`], and every [`Scene::bounds`] begun
/// over. A running total, as [`crate::render::bounds::boxes_worked_out`] is: read it either side.
pub fn scene_walks() -> u64 {
    WALKS.with(std::cell::Cell::get)
}

fn count_walk() {
    WALKS.with(|walks| walks.set(walks.get() + 1));
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Every element, live and tombstoned, in z-order.
    elements: Vec<Rc<DrawElement>>,
    /// Element id to its position in `elements`.
    index: HashMap<String, usize>,
    /// Ids touched since the last [`Self::take_delta`].
    ///
    /// The host is told what changed rather than being handed the whole document: a
    /// scene serialised on every mutation costs time proportional to the size of the
    /// board, so drawing one shape on a large board became slower than drawing the
    /// first one. Measured at 20k elements, that was ~60ms of JSON per shape.
    dirty: std::collections::HashSet<String>,
    /// Every element changed since the last commit, as it was **before** the first
    /// change — `None` for one that did not exist yet.
    ///
    /// This is what a commit compares against to decide what it changed and what to
    /// stamp, and what undo puts back. It is taken at the first touch rather than read
    /// from the last commit's snapshot because a peer's edit can land in between: an
    /// element a peer created or re-stamped since then is not in that snapshot as it
    /// is now, and comparing against the stale copy got both "is it new" and "is it
    /// already stamped" wrong. See `engine/stamp.rs`.
    ///
    /// Not the same record as `dirty`, which is drained whenever the host is told
    /// something — including when a peer's patch lands in the middle of a drag.
    baseline: HashMap<String, Option<Rc<DrawElement>>>,
    /// The z-order before the first local reorder since the last commit, if any.
    order_baseline: Option<Vec<String>>,
    /// Set when a change cannot be expressed as "these elements differ" — a z-order
    /// rearrangement or a hard delete. The host then needs the whole scene.
    structural: bool,
    /// Set when elements were placed beside another ([`Self::place_above`],
    /// [`Self::place_below`]) — what joins a frame goes below it, a new label above its
    /// shape. The host can follow that from the ids alone, so the delta carries the order
    /// rather than the whole scene. See [`Self::take_delta`].
    reordered: bool,
    /// Bumped by every mutation.
    ///
    /// The painter keeps the static scene in an offscreen layer and needs one question
    /// answered per frame: has the picture changed? Hashing the visible elements answers
    /// it, but *only* for the elements that are visible — so panning changed the answer
    /// merely by culling different ones, and the layer was thrown away exactly when it
    /// was most reusable. A counter is O(1), exact, and says nothing about the camera.
    revision: u64,
    /// The elements the gesture in progress changes from frame to frame. Set by the
    /// engine; see [`Self::set_live`].
    live: std::collections::HashSet<String>,
    /// Like `revision`, but moved only by changes to elements **outside** `live`.
    ///
    /// The painter caches everything that is not live in its layers and draws the live
    /// elements over them each frame, so a drag or a stroke costs what it touches rather
    /// than the whole board. This is what tells it the cached part is still good: it
    /// stays put while only live elements change, and moves the moment anything else
    /// does — a peer's edit arriving mid-drag, say.
    ///
    /// Moved by whatever changes a **place** as well, of something live or not: added,
    /// taken out or put elsewhere in the stack. So what is kept by place is good for as
    /// long as this stands, and of no other scene.
    static_revision: u64,
    /// Every change since `journal_from`, each with the revision it produced.
    ///
    /// For the painter: a cached picture of this scene at some revision can be brought up
    /// to date by painting on top of it when every change since was an element added on
    /// top — which is what drawing, pasting and duplicating are. Measured on a board of
    /// 9,000 shapes, redrawing the picture after each Ctrl+D was ten milliseconds of
    /// rasterising for one new shape.
    journal: Vec<(u64, Change)>,
    /// Where each change of the journal found its element, entry for entry: the box nothing
    /// of it was painted outside of (`render/append.rs` › `ink_bounds`), or `None` for one
    /// that was not on the board, and for a change that is not to one element. A picture
    /// repaired where the board changed needs where a thing was as well as where it is.
    journal_was: Vec<Option<WorldBounds>>,
    /// The revision the journal starts from. A picture older than this, or of another
    /// scene, cannot be brought up to date from it. `None` until the journal is started:
    /// a scene that never was has no revision a picture could share with it.
    journal_from: Option<u64>,
    /// [`Self::bounds`] as far as anybody has needed it: the revision it is of, how many of
    /// `elements` are in it, and the box of those.
    measured: Cell<(u64, usize, Option<WorldBounds>)>,
}

/// What changed since the host was last told.
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneDelta {
    /// Elements that were added or modified, in no particular order.
    pub updated: Vec<DrawElement>,
    /// Ids that were tombstoned.
    pub removed: Vec<String>,
    /// Every live id, bottom first, when the stack moved as well — elements placed
    /// beside another. `None` when nothing moved: what is new goes on top.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

impl Scene {
    pub fn new(elements: impl IntoIterator<Item = DrawElement>) -> Self {
        let mut scene = Self::default();
        for element in elements {
            scene.add(element);
        }
        scene.start_journal();
        scene
    }

    /// Starts the journal afresh, at a revision no picture can already hold.
    ///
    /// Called whenever a scene takes the place of another. Without it a picture painted
    /// for the old scene would find a journal of nothing but additions since — the new
    /// scene's own elements — and have them painted over the old board.
    pub(crate) fn start_journal(&mut self) {
        self.revision = next_revision();
        self.static_revision = self.revision;
        self.journal.clear();
        self.journal_was.clear();
        self.journal_from = Some(self.revision);
    }

    /// Moves the revision and notes what the change was.
    fn record(&mut self, change: Change) {
        let was = match &change {
            Change::Touched(id) | Change::Removed(id) => (self.get(id))
                .filter(|element| !element.is_deleted)
                .map(crate::render::append::ink_bounds),
            _ => None,
        };
        self.revision = next_revision();
        if self.journal.len() >= JOURNAL_CAP {
            // The oldest go: a picture that old is redrawn. Not all of them, or the one
            // brought up to date at every frame would be too old as well, once per stroke
            // of a thousand points.
            let dropped = self.journal.drain(..JOURNAL_CAP / 4).next_back();
            self.journal_was.drain(..JOURNAL_CAP / 4);
            self.journal_from = dropped.map(|(revision, _)| revision);
        }
        self.journal.push((self.revision, change));
        self.journal_was.push(was);
    }

    /// Every change since `revision`, in order — or `None` when the journal does not
    /// reach back that far, or `revision` was never one of this scene's.
    pub fn changes_since(&self, revision: u64) -> Option<&[(u64, Change)]> {
        if revision < self.journal_from? || revision > self.revision {
            return None;
        }
        let start = self.journal.partition_point(|(rev, _)| *rev <= revision);
        Some(&self.journal[start..])
    }

    /// Where each of [`Self::changes_since`] found its element, in the same order: the box
    /// it was painted in, or `None` for one that was not on the board.
    pub fn was_since(&self, revision: u64) -> Option<&[Option<WorldBounds>]> {
        let changes = self.changes_since(revision)?;
        Some(&self.journal_was[self.journal.len() - changes.len()..])
    }

    /// Rebuilds the id-to-position map. Only needed after an operation that moves
    /// elements within the vector.
    fn reindex(&mut self) {
        self.index.clear();
        self.index.reserve(self.elements.len());
        for (i, element) in self.elements.iter().enumerate() {
            self.index.insert(element.id.clone(), i);
        }
    }

    /// Live elements in z-order, **borrowed** and without hashing anything.
    ///
    /// This is the accessor for every per-frame and per-event path. Prefer it to
    /// [`Self::ordered_cloned`] anywhere that runs more than once per user action.
    /// Double-ended so a hit test can walk from the top of the z-order down, and `Clone`
    /// so a two-pass scan can restart without materialising the list first.
    pub fn iter_ordered(&self) -> impl DoubleEndedIterator<Item = &DrawElement> + Clone {
        count_walk();
        self.elements
            .iter()
            .map(Rc::as_ref)
            .filter(|element| !element.is_deleted)
    }

    /// Live elements in z-order, cloned.
    ///
    /// Kept for the call sites that genuinely need ownership — history snapshots, the
    /// clipboard, export, and the reordering operations that rebuild the whole list.
    /// Those run once per user action, where an allocation does not matter.
    pub fn ordered_cloned(&self) -> Vec<DrawElement> {
        self.iter_ordered().cloned().collect()
    }

    /// Live elements in z-order as references, for the operations that want a slice.
    ///
    /// One pointer-sized allocation, no deep copy.
    pub fn ordered_refs(&self) -> Vec<&DrawElement> {
        self.iter_ordered().collect()
    }

    pub fn get(&self, id: &str) -> Option<&DrawElement> {
        self.index.get(id).map(|&i| self.elements[i].as_ref())
    }

    /// Where `id` is in the z-order, tombstones counted: to put a few elements looked up in
    /// the order of the scene without walking it.
    pub(crate) fn place_of(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    /// [`Self::iter_ordered`], each with its place among every element the store holds:
    /// what [`Self::at`] takes, and good for as long as [`Self::revision`] stays.
    pub(crate) fn iter_places(&self) -> impl Iterator<Item = (usize, &DrawElement)> {
        count_walk();
        let every = self.elements.iter().map(Rc::as_ref).enumerate();
        every.filter(|(_, element)| !element.is_deleted)
    }

    /// The element at `place` ([`Self::iter_places`]).
    pub(crate) fn at(&self, place: usize) -> Option<&DrawElement> {
        self.elements.get(place).map(Rc::as_ref)
    }

    /// The shared element itself, so a caller can tell "unchanged since that snapshot"
    /// with a pointer comparison instead of a deep one.
    pub(crate) fn get_rc(&self, id: &str) -> Option<&Rc<DrawElement>> {
        self.index.get(id).map(|&i| &self.elements[i])
    }

    /// Ids changed since the last commit. See the `baseline` field.
    pub(crate) fn pending_ids(&self) -> std::collections::HashSet<String> {
        self.baseline.keys().cloned().collect()
    }

    /// Whether anything — an element or the z-order — changed since the last commit.
    pub(crate) fn has_pending(&self) -> bool {
        !self.baseline.is_empty() || self.order_baseline.is_some()
    }

    /// Whether the element was created since the last commit — a draft, a label being
    /// typed — and so can be dropped without a trace, rather than deleted.
    pub(crate) fn created_since_commit(&self, id: &str) -> bool {
        matches!(self.baseline.get(id), Some(None))
    }

    /// What the element was at the last commit, when it has changed since — `Some(None)`
    /// for one created since. See the `baseline` field.
    pub(crate) fn committed(&self, id: &str) -> Option<Option<&DrawElement>> {
        self.baseline.get(id).map(Option::as_deref)
    }

    /// What every element changed since the last commit was before it — `None` for one
    /// the change created. Left in place: see `engine/peers.rs`, which puts them back.
    pub(crate) fn baseline(&self) -> Vec<(String, Option<Rc<DrawElement>>)> {
        self.baseline
            .iter()
            .map(|(id, before)| (id.clone(), before.clone()))
            .collect()
    }

    pub(crate) fn take_baseline(&mut self) -> HashMap<String, Option<Rc<DrawElement>>> {
        std::mem::take(&mut self.baseline)
    }

    /// Forgets the changes to every id `keep` rejects — for changes that were not this
    /// client's edits: a peer's patch, or undo putting something back.
    pub(crate) fn retain_baseline(&mut self, keep: impl Fn(&str) -> bool) {
        self.baseline.retain(|id, _| keep(id));
    }

    pub(crate) fn order_baseline(&self) -> Option<Vec<String>> {
        self.order_baseline.clone()
    }

    pub(crate) fn set_order_baseline(&mut self, order: Option<Vec<String>>) {
        self.order_baseline = order;
    }

    pub(crate) fn take_order_baseline(&mut self) -> Option<Vec<String>> {
        self.order_baseline.take()
    }

    fn note_order(&mut self) {
        if self.order_baseline.is_none() {
            self.order_baseline = Some(self.ids());
        }
    }

    /// Every id, tombstones included, in z-order.
    pub(crate) fn ids(&self) -> Vec<String> {
        self.elements.iter().map(|e| e.id.clone()).collect()
    }

    /// Puts the ids in `order` in that order, beneath everything it does not mention,
    /// which keeps its current order on top.
    ///
    /// For undoing a reorder: what the step reordered goes back, and an element that
    /// arrived since — a peer's — stays where it is, above.
    pub(crate) fn apply_order(&mut self, order: &[String]) {
        self.record(Change::Rearranged);
        self.static_revision = next_revision();
        let mut rest: Vec<Rc<DrawElement>> = Vec::with_capacity(self.elements.len());
        let mut by_id: HashMap<String, Rc<DrawElement>> = HashMap::new();
        let wanted: std::collections::HashSet<&str> = order.iter().map(String::as_str).collect();
        for element in self.elements.drain(..) {
            if wanted.contains(element.id.as_str()) {
                by_id.insert(element.id.clone(), element);
            } else {
                rest.push(element);
            }
        }
        let mut next: Vec<Rc<DrawElement>> =
            order.iter().filter_map(|id| by_id.remove(id)).collect();
        next.extend(rest);
        self.elements = next;
        self.reindex();
        self.structural = true;
    }

    /// Puts an id back into the pending delta, for a change the host has not been told
    /// about yet even though the delta was drained.
    pub(crate) fn mark_dirty(&mut self, id: &str) {
        if self.index.contains_key(id) {
            self.dirty.insert(id.to_string());
        }
    }

    /// Mutable access to one element, without disturbing z-order or the index.
    ///
    /// This is how a drag should move an element: no clone, no reinsert, no
    /// invalidation of anything.
    /// Mutable access to one element, without disturbing z-order or the index.
    ///
    /// Copy-on-write: `Rc::make_mut` clones the element only if a history snapshot
    /// still holds it, so a drag that touches one shape copies one shape.
    pub fn update<F: FnOnce(&mut DrawElement)>(&mut self, id: &str, f: F) -> bool {
        self.record(Change::Touched(id.to_string()));
        self.touch_static(id);
        match self.index.get(id) {
            Some(&i) => {
                if !self.baseline.contains_key(id) {
                    // Shared, so `change` below copies and this keeps the original.
                    self.baseline
                        .insert(id.to_string(), Some(Rc::clone(&self.elements[i])));
                }
                change(&mut self.elements[i], f);
                self.dirty.insert(id.to_string());
                true
            }
            None => false,
        }
    }

    /// [`Self::update`] for what an element was only waiting for — its picture's bytes, its
    /// voice's — and not an edit of it: what it was at the last commit is given it too, so
    /// a gesture put back, or one that came to nothing, does not take it away again. `f`
    /// sees the two one at a time and judges each.
    pub(crate) fn fill_in(&mut self, id: &str, f: impl Fn(&mut DrawElement)) -> bool {
        if let Some(Some(before)) = self.baseline.get_mut(id) {
            change(before, &f);
        }
        self.update(id, f)
    }

    pub fn size(&self) -> usize {
        self.iter_ordered().count()
    }

    pub fn add(&mut self, element: DrawElement) {
        self.put(element);
    }

    /// Inserts or replaces an element, **keeping its existing z-position** when it is
    /// already present. A style change must not bring a shape to the front.
    pub fn put(&mut self, element: DrawElement) {
        self.record(if self.index.contains_key(&element.id) {
            Change::Touched(element.id.clone())
        } else {
            Change::Appended(element.id.clone())
        });
        self.touch_static(&element.id);
        self.dirty.insert(element.id.clone());
        if !self.baseline.contains_key(&element.id) {
            let before = self.get_rc(&element.id).cloned();
            self.baseline.insert(element.id.clone(), before);
        }
        match self.index.get(&element.id) {
            Some(&i) => self.elements[i] = held(element),
            None => {
                self.index.insert(element.id.clone(), self.elements.len());
                self.elements.push(held(element));
                // Said of something live too: a place more.
                self.static_revision = next_revision();
            }
        }
    }

    /// Replaces an element already in the scene as a change to the picture only — not an
    /// edit: nothing becomes pending for the host and the next commit does not stamp it.
    /// For what every client derives for itself, like a text laid out again once its
    /// font has loaded. Returns whether the element was there to replace.
    pub(crate) fn replace_unrecorded(&mut self, element: DrawElement) -> bool {
        let Some(&i) = self.index.get(&element.id) else {
            return false;
        };
        self.record(Change::Touched(element.id.clone()));
        self.touch_static(&element.id);
        self.elements[i] = held(element);
        true
    }

    /// Soft delete: the element stays, marked, so a later merge can distinguish a
    /// deletion from an element it has simply never seen.
    pub fn remove(&mut self, id: &str, now: f64) {
        self.update(id, |element| {
            element.is_deleted = true;
            element.version += 1;
            // A fresh nonce, as every other stamp gets: a tombstone that kept the live
            // element's nonce ties with a peer's edit of the same version on the nonce
            // too, and is decided by the clock — the one tie-breaker that means nothing
            // across machines.
            element.version_nonce = crate::scene::element::rand_int();
            element.updated = now;
            // Nothing draws a tombstone, and a picture is most of an image's size: kept,
            // every deleted image went on counting against the board's 16MB for good.
            // Undo does not need it — it restores from its own copy of the element.
            element.data_url = None;
            // Nor a voice: the sound is most of a narrated frame's size.
            element.sound = None;
        });
    }

    /// Hard delete, leaving no tombstone. Used when discarding an element that was
    /// never committed, such as a drag that ended below the minimum size.
    ///
    /// One created since the last commit leaves nothing behind for the commit either, as
    /// if it had never been. Its entry used to stay, pending, until the next commit — and
    /// while anything is pending the engine does not settle the selection a step of undo
    /// begins with, so a click with a shape tool left every selection after it unsettled
    /// and undo gave back the one before (`engine/stamp.rs`).
    pub fn discard(&mut self, id: &str) {
        // Gone, it can no longer be asked its group, and a group is cut at a frame or not
        // for what is in it.
        let alone = self.get(id).is_some_and(|el| el.group_ids.is_empty());
        self.record(if alone {
            Change::Removed(id.to_string())
        } else {
            Change::Rearranged
        });
        // Live or not: every place after it is another's.
        self.static_revision = next_revision();
        if let Some(&i) = self.index.get(id) {
            match self.baseline.get(id) {
                Some(None) => {
                    self.baseline.remove(id);
                }
                Some(Some(_)) => {}
                None => {
                    self.baseline
                        .insert(id.to_string(), Some(Rc::clone(&self.elements[i])));
                }
            }
            self.elements.remove(i);
            self.reindex();
            // A hard delete leaves no tombstone, so a delta cannot express it.
            self.structural = true;
        }
    }

    pub fn bring_to_front(&mut self, id: &str) {
        self.record(Change::Rearranged);
        self.static_revision = next_revision();
        if let Some(&i) = self.index.get(id) {
            if i + 1 != self.elements.len() {
                self.note_order();
                let element = self.elements.remove(i);
                self.elements.push(element);
                self.reindex();
                self.structural = true;
            }
        }
    }

    /// Moves `ids`, in the order given, to directly above `anchor`.
    ///
    /// For something new that belongs beside an existing element rather than on top of
    /// the board — a label above its shape, a copy inside the group it was made in —
    /// without cloning the board to say so. Nothing happens when they are already there.
    pub(crate) fn place_above(&mut self, ids: &[String], anchor: &str) {
        self.place_beside(ids, anchor, true);
    }

    /// Moves `ids`, in the order given, to directly below `anchor` — what joins a frame
    /// goes under it (`engine/membership.rs`).
    pub(crate) fn place_below(&mut self, ids: &[String], anchor: &str) {
        self.place_beside(ids, anchor, false);
    }

    fn place_beside(&mut self, ids: &[String], anchor: &str, above: bool) {
        let Some(&at) = self.index.get(anchor) else {
            return;
        };
        let first = if above {
            Some(at + 1)
        } else {
            at.checked_sub(ids.len())
        };
        let in_place = first.is_some_and(|first| {
            ids.iter()
                .enumerate()
                .all(|(k, id)| self.index.get(id) == Some(&(first + k)))
        });
        let moving: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        if in_place || moving.contains(anchor) {
            return;
        }
        self.record(Change::Placed(ids.to_vec()));
        self.static_revision = next_revision();
        // Where an element created since the last commit goes is part of its creation, not
        // a reorder for undo to record: undo tombstones it where it stands and redo brings
        // it back there. Recorded, a shape drawn into a frame kept two lists of every id on
        // the board per step of history — 1.9MB a step at 20k elements.
        if !ids.iter().all(|id| self.created_since_commit(id)) {
            self.note_order();
        }
        let mut taken: HashMap<String, Rc<DrawElement>> = HashMap::new();
        let mut rest: Vec<Rc<DrawElement>> = Vec::with_capacity(self.elements.len());
        for element in self.elements.drain(..) {
            if moving.contains(element.id.as_str()) {
                taken.insert(element.id.clone(), element);
            } else {
                rest.push(element);
            }
        }
        let at = rest
            .iter()
            .position(|el| el.id == anchor)
            .map_or(rest.len(), |i| if above { i + 1 } else { i });
        rest.splice(at..at, ids.iter().filter_map(|id| taken.remove(id)));
        self.elements = rest;
        self.reindex();
        self.reordered = true;
    }

    /// Replaces the z-order with `live`, keeping tombstones at the back of the stack.
    ///
    /// Tombstones go first so that restoring one by undo puts it beneath everything
    /// drawn since, which is what the user expects.
    ///
    /// Tombstones are told from `live` by a set: searched in the list, once per tombstone,
    /// a reorder on a board that had deleted as much as it held cost the product of the
    /// two — 79ms for 5,000 over 5,000 against 4.7ms with none; 5.7ms with the set
    /// (`cargo bench --bench editing -- reorder/one_to_front`). A board with no tombstone
    /// builds no set.
    ///
    /// A wholesale replacement, so the host is told to resync entirely — for a scene loaded
    /// from elsewhere, or a merge that may have touched content this cannot itself compare.
    /// A reorder of elements the host already has, its content unchanged, is
    /// [`Self::reorder_live`] instead.
    pub fn set_order(&mut self, live: Vec<DrawElement>) {
        self.replace_live_order(live);
        self.structural = true;
    }

    /// [`Self::set_order`], told to the host as a delta with the order rather than the
    /// whole scene: a z-order command changes no element's content, so the list of live ids
    /// is the whole story, the same delta a shape joining a frame already sends
    /// (`Self::place_above`, `docs/reference/zorder.md`). On 20,000 elements that delta
    /// measured 0.52MB against 10.7MB for the whole scene (`cargo bench --bench editing --
    /// frame_join`); a z-order command's own numbers are `reorder` in the same benchmark.
    pub(crate) fn reorder_live(&mut self, live: Vec<DrawElement>) {
        self.replace_live_order(live);
        self.reordered = true;
    }

    fn replace_live_order(&mut self, live: Vec<DrawElement>) {
        self.record(Change::Rearranged);
        self.static_revision = next_revision();
        self.note_order();
        let mut next: Vec<Rc<DrawElement>> = if !self.elements.iter().any(|e| e.is_deleted) {
            Vec::with_capacity(live.len())
        } else {
            let listed: std::collections::HashSet<&str> =
                live.iter().map(|l| l.id.as_str()).collect();
            self.elements
                .iter()
                .filter(|element| element.is_deleted && !listed.contains(element.id.as_str()))
                .cloned()
                .collect()
        };
        next.extend(live.into_iter().map(held));
        self.elements = next;
        self.reindex();
    }

    /// Every element the store holds, tombstones included.
    ///
    /// Tombstones stay in the scene because a deletion has to be *sent* to the other
    /// editors — it is a live element with `is_deleted`, not an absence. So this is the
    /// memory cost, while `iter_ordered().count()` is the drawing.
    pub fn total_len(&self) -> usize {
        self.elements.len()
    }

    /// A number that changes whenever the scene does, and never otherwise.
    ///
    /// Deliberately not a hash of the contents: this is asked once per frame and has to
    /// cost nothing, and a counter cannot miss a field the way a hash can.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// See the `static_revision` field.
    pub fn static_revision(&self) -> u64 {
        self.static_revision
    }

    /// The elements the gesture in progress changes from frame to frame.
    pub fn live(&self) -> &std::collections::HashSet<String> {
        &self.live
    }

    /// Declares which elements are live. Changing the set moves `static_revision`,
    /// because what the painter caches is "everything but these".
    pub(crate) fn set_live(&mut self, live: std::collections::HashSet<String>) {
        if live != self.live {
            self.live = live;
            self.static_revision = next_revision();
        }
    }

    fn touch_static(&mut self, id: &str) {
        if !self.live.contains(id) {
            self.static_revision = next_revision();
        }
    }

    /// Takes what changed since the last call, clearing the record.
    ///
    /// `None` means the change was structural — a z-order command, a hard delete, a scene
    /// replaced — and the caller should send the whole scene instead. That is rare, never
    /// the common path of drawing or moving. Elements placed beside another are not: every
    /// shape drawn, pasted or dragged into a frame goes below it, and a new label above
    /// its shape. That stays a delta, which then carries the order — every live id, not
    /// every element: on a board of 20,000, a shape drawn into a frame sent the host 10.7MB
    /// of scene (`cargo bench --bench editing -- frame_join`).
    pub fn take_delta(&mut self) -> Option<SceneDelta> {
        let structural = std::mem::take(&mut self.structural);
        let reordered = std::mem::take(&mut self.reordered);
        let dirty = std::mem::take(&mut self.dirty);
        if structural {
            return None;
        }

        let mut delta = SceneDelta::default();
        // In stacking order. The host appends what it has not seen in the order it is
        // listed, and the set this comes from has none: a paste of several elements
        // could land on the host — and from there on the server — stacked differently
        // from the board it came from.
        let mut dirty: Vec<(usize, String)> = dirty
            .into_iter()
            .map(|id| (self.index.get(&id).copied().unwrap_or(usize::MAX), id))
            .collect();
        dirty.sort_unstable();
        for (_, id) in dirty {
            match self.index.get(&id).map(|&i| self.elements[i].as_ref()) {
                Some(element) if element.is_deleted => delta.removed.push(id),
                Some(element) => delta.updated.push(element.clone()),
                // Gone entirely — that is a hard delete, which sets `structural`, so
                // reaching here means the id was never really in the scene.
                None => {}
            }
        }
        if reordered {
            delta.order = Some(self.iter_ordered().map(|el| el.id.clone()).collect());
        }
        Some(delta)
    }

    /// What the next delta has to say besides the elements: whether it must be the whole
    /// scene, and whether it carries the order. Read before a delta is taken only to be
    /// thrown away — a peer's patch, which the host already has — and given back after
    /// with [`Self::restore_placement`], so what the local changes still pending did to
    /// the stack reaches the host at their commit.
    pub(crate) fn placement(&self) -> (bool, bool) {
        (self.structural, self.reordered)
    }

    /// See [`Self::placement`].
    pub(crate) fn restore_placement(&mut self, (structural, reordered): (bool, bool)) {
        self.structural |= structural;
        self.reordered |= reordered;
    }

    /// Forgets any pending delta and demands a full sync next time.
    ///
    /// Used after the scene is replaced wholesale — a load, an undo, a paste.
    pub fn invalidate_delta(&mut self) {
        self.dirty.clear();
        self.structural = true;
    }

    /// Forgets any pending delta without asking for a sync: the host already has this
    /// scene, because it is the one that supplied it.
    pub(crate) fn forget_pending(&mut self) {
        self.dirty.clear();
        self.structural = false;
        self.reordered = false;
    }

    /// The box of every live element, unturned. Measured once for each revision: a wheel
    /// asks at every step of it, and moves nothing.
    pub fn bounds(&self) -> Option<WorldBounds> {
        self.bounds_until(|_| false)
    }

    /// [`Self::bounds`], or as much of it as is `enough`: for a question that more elements
    /// cannot take the answer back from, since the box of more of them only grows.
    ///
    /// Takes up where the last one left off. Every change to `elements` moves the revision,
    /// to one no other scene has had, and what was measured goes with it.
    pub(crate) fn bounds_until(
        &self,
        enough: impl Fn(&WorldBounds) -> bool,
    ) -> Option<WorldBounds> {
        let (of, mut taken, mut bounds) = self.measured.get();
        if of != self.revision {
            count_walk();
            (taken, bounds) = (0, None);
        }
        while taken < self.elements.len() && !bounds.as_ref().is_some_and(&enough) {
            bounds = grown_by(bounds, &self.elements[taken]);
            taken += 1;
        }
        self.measured.set((self.revision, taken, bounds));
        bounds
    }

    /// Everything, tombstones included, in z-order, as owned elements.
    ///
    /// Deep-copies. For an undo snapshot use [`Self::snapshot`], which does not.
    pub fn to_array(&self) -> Vec<DrawElement> {
        self.elements.iter().map(|e| (**e).clone()).collect()
    }

    /// A snapshot of the whole scene for undo.
    ///
    /// Cheap: a vector of refcount bumps, not a deep copy. The elements stay shared
    /// until something modifies one, at which point [`Self::update`] copies just that
    /// element.
    pub fn snapshot(&self) -> Vec<Rc<DrawElement>> {
        self.elements.clone()
    }

    /// Restores a snapshot taken by [`Self::snapshot`].
    pub fn from_snapshot(snapshot: Vec<Rc<DrawElement>>) -> Self {
        let mut scene = Self {
            elements: snapshot,
            ..Default::default()
        };
        scene.reindex();
        scene.structural = true;
        scene.start_journal();
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::element::{create_element, DrawElementStyle, DrawElementType, Geometry};

    fn element(id: &str) -> DrawElement {
        let mut e = create_element(
            DrawElementType::Rectangle,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 10.0,
                height: 10.0,
            },
            DrawElementStyle::default(),
            0.0,
        );
        e.id = id.to_string();
        e
    }

    fn ids(scene: &Scene) -> Vec<String> {
        scene.iter_ordered().map(|e| e.id.clone()).collect()
    }

    #[test]
    fn insertion_order_is_z_order() {
        let scene = Scene::new([element("a"), element("b"), element("c")]);
        assert_eq!(ids(&scene), ["a", "b", "c"]);
    }

    /// Replacing an element must not promote it: a style change is not a reorder.
    #[test]
    fn putting_an_existing_element_keeps_its_place() {
        let mut scene = Scene::new([element("a"), element("b"), element("c")]);
        let mut b = element("b");
        b.width = 999.0;
        scene.put(b);

        assert_eq!(ids(&scene), ["a", "b", "c"]);
        assert_eq!(scene.get("b").unwrap().width, 999.0);
    }

    #[test]
    fn tombstones_are_hidden_from_iteration_but_kept_in_the_document() {
        let mut scene = Scene::new([element("a"), element("b")]);
        scene.remove("a", 1.0);

        assert_eq!(ids(&scene), ["b"]);
        assert_eq!(scene.size(), 1);
        assert_eq!(scene.to_array().len(), 2, "the tombstone survives");
        assert!(scene.get("a").unwrap().is_deleted);
    }

    #[test]
    fn discard_leaves_no_trace_and_keeps_the_index_valid() {
        let mut scene = Scene::new([element("a"), element("b"), element("c")]);
        scene.discard("b");

        assert_eq!(ids(&scene), ["a", "c"]);
        assert!(scene.get("b").is_none());
        // The index must have been rebuilt, or "c" would now resolve to the wrong slot.
        assert_eq!(scene.get("c").unwrap().id, "c");
    }

    /// Whatever moves a place moves `static_revision`, for what is live as for the rest: a
    /// peer's new shape is live from their preview of it, before it is here.
    #[test]
    fn what_changes_places_is_told_of_something_live_too() {
        let mut scene = Scene::new([element("a"), element("b")]);
        scene.set_live(["a", "new"].map(String::from).into());
        let mut told = |change: fn(&mut Scene)| {
            let before = scene.static_revision();
            change(&mut scene);
            scene.static_revision() != before
        };
        assert_eq!(
            [
                told(|scene| scene.put(element("a"))),
                told(|scene| scene.put(element("new"))),
                told(|scene| scene.put(element("new"))),
                told(|scene| scene.discard("a")),
                told(|scene| scene.discard("nobody")),
            ],
            [false, true, false, true, true],
            "replaced, appended, replaced, discarded, and one that is not live"
        );

        let of = |scene: Scene| Scene::from_snapshot(scene.snapshot()).static_revision();
        assert_ne!(
            of(Scene::new([element("a")])),
            of(Scene::new([element("b")])),
            "two boards made of two snapshots"
        );
    }

    #[test]
    fn bring_to_front_moves_one_element_and_leaves_lookup_working() {
        let mut scene = Scene::new([element("a"), element("b"), element("c")]);
        scene.bring_to_front("a");

        assert_eq!(ids(&scene), ["b", "c", "a"]);
        for id in ["a", "b", "c"] {
            assert_eq!(scene.get(id).unwrap().id, id);
        }
    }

    #[test]
    fn bring_to_front_of_the_topmost_element_is_a_no_op() {
        let mut scene = Scene::new([element("a"), element("b")]);
        scene.bring_to_front("b");
        assert_eq!(ids(&scene), ["a", "b"]);
    }

    #[test]
    fn update_mutates_in_place() {
        let mut scene = Scene::new([element("a"), element("b")]);
        assert!(scene.update("a", |e| e.x = 42.0));
        assert!(!scene.update("missing", |e| e.x = 1.0));

        assert_eq!(scene.get("a").unwrap().x, 42.0);
        assert_eq!(ids(&scene), ["a", "b"], "order untouched");
    }

    #[test]
    fn set_order_reorders_the_living_and_keeps_tombstones_behind() {
        let mut scene = Scene::new([element("a"), element("b"), element("c")]);
        scene.remove("b", 1.0);

        scene.set_order(vec![element("c"), element("a")]);

        assert_eq!(ids(&scene), ["c", "a"]);
        let all = scene.to_array();
        assert_eq!(
            all[0].id, "b",
            "the tombstone sits beneath the live elements"
        );
        assert!(all[0].is_deleted);
    }

    /// A draft thrown away is as if it had never been: nothing is left for a commit, so
    /// the engine settles the selection again (`engine/stamp.rs`). An element that was
    /// there at the last commit and is hard-deleted is still a change.
    #[test]
    fn discarding_a_draft_leaves_nothing_pending() {
        let mut scene = Scene::new([element("a")]);
        let _ = scene.take_baseline();
        scene.add(element("d"));
        scene.discard("d");
        assert!(!scene.has_pending());

        scene.discard("a");
        assert!(scene.has_pending());
    }

    /// Placed beside another, what was created since the last commit is no reorder for
    /// undo — its place is part of its creation — and the host is told the order in the
    /// delta rather than handed the whole scene. What was there before is a reorder.
    #[test]
    fn placing_what_was_just_made_is_a_delta_with_the_order() {
        let mut scene = Scene::new([element("a"), element("f")]);
        let _ = scene.take_baseline();
        let _ = scene.take_delta();
        scene.add(element("n"));
        scene.place_below(&["n".into()], "f");
        assert_eq!(scene.take_order_baseline(), None);
        let delta = scene.take_delta().expect("a delta, not the whole scene");
        assert_eq!(delta.order, Some(vec!["a".into(), "n".into(), "f".into()]));
        assert_eq!(delta.updated.len(), 1);

        scene.place_below(&["a".into()], "f");
        assert_eq!(
            scene.take_order_baseline(),
            Some(vec!["a".into(), "n".into(), "f".into()])
        );
        let delta = scene.take_delta().expect("a delta");
        assert_eq!(delta.order, Some(vec!["n".into(), "a".into(), "f".into()]));
        assert_eq!(scene.take_delta().expect("nothing since").order, None);
    }

    #[test]
    fn place_below_puts_ids_under_the_anchor_and_leaves_them_there() {
        let mut scene = Scene::new([element("a"), element("f"), element("x"), element("n")]);
        let _ = scene.take_baseline();
        scene.place_below(&["x".into(), "n".into()], "f");
        assert_eq!(ids(&scene), ["a", "x", "n", "f"]);
        let _ = scene.take_order_baseline();

        scene.place_below(&["x".into(), "n".into()], "f");
        assert!(!scene.has_pending(), "already there: no reorder recorded");
    }

    /// Every mutation has to leave the index consistent with the vector, or lookups
    /// start silently returning the wrong element.
    #[test]
    fn the_index_survives_a_churn_of_operations() {
        let mut scene = Scene::new((0..20).map(|i| element(&format!("e{i}"))));

        scene.discard("e3");
        scene.bring_to_front("e10");
        scene.remove("e5", 1.0);
        scene.put(element("e21"));
        scene.discard("e0");
        scene.set_order(scene.ordered_cloned().into_iter().rev().collect());

        for element in scene.to_array() {
            assert_eq!(
                scene.get(&element.id).map(|e| e.id.as_str()),
                Some(element.id.as_str()),
                "id {} resolves to the wrong slot",
                element.id
            );
        }
    }
}
