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
