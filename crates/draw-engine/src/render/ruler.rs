//! What the board's frames cost, in counts that are the same on every machine.
//!
//! A time says how fast a machine is; a count says how much work it was given, and only
//! the second can be held by a test in a browser that paints in software. Read through
//! `debugSnapshot().rendering` (`docs/reference/rendering.md` › "The ruler").
//!
//! One [`Ruler`] an engine, of the frames it painted and of nothing else: an export, the
//! gallery's small picture and an item's picture paint too, on canvases of their own, and
//! are not what a frame cost.

/// What one frame did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameWork {
    /// Our own time: assembling the list and issuing the drawing.
    pub cpu_ms: f64,
    /// Elements painted, onto a kept layer or straight onto the board.
    pub painted: u64,
    /// Whether everything that is kept was painted again, rather than moved or copied.
    pub whole: bool,
    /// Lines issued in a colour that paints nothing: a canvas stroke, or the ink of a
    /// freehand line, which is a fill. Not the letters of a text, nor what is round them.
    pub clear_strokes: u64,
    /// `Path2D` objects made, whether they are then kept or not: a shape with a fill and an
    /// outline has two.
    pub paths_made: u64,
    /// Colours turned into a value of the page's, which only one not already set needs.
    pub colours_looked_up: u64,
    /// Boxes worked out from an element, not asked for: one is kept until its element changes
    /// ([`crate::render::bounds::render_bounds`]).
    pub boxes: u64,
    /// Shape fingerprints worked out, not asked for: one is kept until its element changes
    /// ([`crate::render::cache::shape_fingerprint`]).
    pub shapes: u64,
    /// Matrices an element was painted through: one for each, and one more when its colour and
    /// its line are put down apart.
    pub transforms: u64,
}

/// What the frames of one engine did since [`Ruler::default`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ruler {
    pub longest_frame_ms: f64,
    pub most_painted: u64,
    pub whole_repaints: u64,
    pub clear_strokes: u64,
    pub paths_made: u64,
    pub colours_looked_up: u64,
    pub boxes: u64,
    pub shapes: u64,
    pub transforms: u64,
}

impl Ruler {
    /// Adds a frame: the most of what is a size, the sum of what is a count.
    pub fn add(&mut self, frame: FrameWork) {
        self.longest_frame_ms = self.longest_frame_ms.max(frame.cpu_ms);
        self.most_painted = self.most_painted.max(frame.painted);
        self.whole_repaints += u64::from(frame.whole);
        self.clear_strokes += frame.clear_strokes;
        self.paths_made += frame.paths_made;
        self.colours_looked_up += frame.colours_looked_up;
        self.boxes += frame.boxes;
        self.shapes += frame.shapes;
        self.transforms += frame.transforms;
    }
}
