//! The paths one engine keeps, and for how long.
//!
//! A path is made once for a piece of geometry and then painted from: making it is most of
//! what a repaint of a large board costs when it was not kept. The painter
//! (`wasm/paint.rs`) says what a path is; this says which are held.
//!
//! **One of these an engine.** Two boards on a page used to share one store, each letting go
//! of the other's paths at its own repaints, and an item's picture, which is painted by an
//! engine of its own, left its paths in the board's.

use std::collections::{HashMap, HashSet};

use crate::render::opts::is_coloured_loop;
use crate::scene::{DrawElementType, Scene};

/// Things made from a geometry, by its fingerprint.
#[derive(Debug)]
pub struct Kept<T> {
    entries: HashMap<u64, T>,
    /// Those asked for since the last [`Kept::sweep`].
    used: HashSet<u64>,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            used: HashSet::new(),
        }
    }
}

impl<T> Kept<T> {
    /// What is kept for `key`, made with `make` when nothing is.
    pub fn get_or_make(&mut self, key: u64, make: impl FnOnce() -> T) -> &T {
        self.used.insert(key);
        self.entries.entry(key).or_insert_with(make)
    }

    pub fn has(&self, key: u64) -> bool {
        self.entries.contains_key(&key)
    }

    /// Lets go of what was not asked for since the last sweep, once there are more than
    /// `room`. Never sooner: what one repaint misses is what the next one needs, whenever
    /// the camera moves.
    pub fn sweep(&mut self, room: usize) {
        let used = std::mem::take(&mut self.used);
        if self.entries.len() > room {
            self.entries.retain(|key, _| used.contains(key));
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// How many paths a board has room for.
///
/// **By the board and not by the screen.** It went by twice what the repaint painted, so a
/// board zoomed in on let go of all but a few of its paths, and made them again on the way
/// out: 23,000 of them on a board of 15,740 shapes, at every zoom out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathRoom {
    /// Sketched shapes, the colour of a freehand loop among them, and the outlines of sticky
    /// notes, a paper and a shadow each: kept apart, and this many of each.
    pub shapes: usize,
    /// The ink of freehand lines, which have a path for each detail they are looked at in.
    pub strokes: usize,
}

/// The least there is room for, on a board of a few shapes.
const LEAST: usize = 64;

impl PathRoom {
    /// Twice the shapes there are, so that what is edited is not swept at every step of the
    /// edit, and four details of every stroke. A coloured loop is one of each: its colour is
    /// a shape's path, and its ink a stroke's.
    pub fn of(scene: &Scene) -> Self {
        let (mut shapes, mut strokes) = (0, 0);
        for element in scene.iter_ordered() {
            let stroke = element.kind == DrawElementType::Freedraw;
            strokes += usize::from(stroke);
            shapes += usize::from(!stroke || is_coloured_loop(element));
        }
        Self {
            shapes: LEAST.max(2 * shapes),
            strokes: LEAST.max(4 * strokes),
        }
    }
}
