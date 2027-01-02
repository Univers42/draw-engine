//! A film on the engine: what it is made with, and the board taken over, a picture at a
//! time, while it is made (`scene/film.rs`).
//!
//! **The film's settings** — its rate and its paper — are on every frame, and are written
//! on all of them by one call ([`DrawEngine::set_film`]), one step of undo. A frame made
//! later takes them from those there are; and what the film is drawn with (`hand.rs`).
//!
//! **Making one** is a mode, entered by [`DrawEngine::begin_film`] and left by
//! [`DrawEngine::end_film`]. In it the viewport is the picture — so many pixels, one to
//! one — and the camera is where a scene is fitted to it; the window's size, reported
//! meanwhile, is kept for afterwards. Nothing of the editor is in the picture: no
//! selection, no grid, no peer's mark, no laser. The camera is never *moving*, so a picture
//! is never a quick one that a better one follows: what is painted is the picture.
//!
//! A way of looking, as playback is: nothing is written, no event is sent, and the camera
//! and the window are as they were when it ends.

use serde::Serialize;

use super::{DrawEngine, PaintView};
use crate::camera::Camera;
use crate::render::ink::PaintedFor;
use crate::render::DrawTheme;
use crate::scene::film::{
    film_bars, film_fit, film_paper, film_size, film_window, window_between, FilmShape, FilmSize,
    FILM_RATES,
};
use crate::scene::playback::{scene_order, PICTURES_A_SECOND};
use crate::scene::{element_bounds, is_frame, DrawElement, Rect, SceneTiming};

/// A film being made.
pub(super) struct Film {
    size: (u32, u32),
    /// The window as it was, or as it has become: what the board goes back to.
    window_size: (f64, f64, f64),
    camera: Camera,
    /// The part of the picture the scene is on. The rest is painted over with paper.
    shown: Rect,
}

/// What a film of this board is made with.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmFacts {
    /// Pictures a second.
    pub rate: u32,
    /// The paper, `#rrggbb`; `null` for whatever the board has on this screen.
    pub paper: Option<String>,
}

impl DrawEngine {
    /// The live frames, in the order they are played.
    fn film_scenes(&self) -> Vec<&DrawElement> {
        scene_order(self.scene.iter_ordered())
            .into_iter()
            .filter_map(|id| self.scene.get(id))
            .collect()
    }

    /// The film's rate and paper: the first said by a scene, in the order they are played.
    pub fn film_facts(&self) -> FilmFacts {
        let scenes = self.film_scenes();
        let timings = || scenes.iter().filter_map(|frame| frame.scene.as_ref());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let usual = PICTURES_A_SECOND as u32;
        FilmFacts {
            rate: timings()
                .filter_map(|timing| timing.rate)
                .find(|rate| FILM_RATES.contains(rate))
                .unwrap_or(usual),
            paper: timings()
                .filter_map(|timing| timing.paper.as_deref())
                .find_map(film_paper),
        }
    }

    /// Sets the film's rate, its paper, or both, on every frame. **One step**; whether
    /// anything changed. A rate no film has and a paper that is no colour are not set.
    /// `paper` as `Some(None)` takes it back to whatever the board has on a screen.
    ///
    /// The rate is said on every frame once it has been chosen, thirty included: what a
    /// frame does not say is told from what was chosen.
    pub fn set_film(&mut self, rate: Option<u32>, paper: Option<Option<&str>>) -> bool {
        let rate = rate.filter(|rate| FILM_RATES.contains(rate));
        let paper = match paper {
            Some(Some(said)) => film_paper(said).map(Some),
            Some(None) => Some(None),
            None => None,
        };
        let changed: Vec<DrawElement> = self
            .film_scenes()
            .into_iter()
            .filter_map(|frame| {
                let mut timing = frame.scene.clone().unwrap_or_default();
                if rate.is_some() {
                    timing.rate = rate;
                }
                if let Some(paper) = &paper {
                    timing.paper.clone_from(paper);
                }
                let next = (!timing.is_default()).then_some(timing);
                (next != frame.scene).then(|| {
                    let mut patched = frame.clone();
                    patched.scene = next;
                    patched
                })
            })
            .collect();
        if changed.is_empty() {
            return false;
        }
        self.apply_patches(changed);
        true
    }

    /// Gives a new frame what the film is made with, as every frame there is has it.
    pub(super) fn join_film(&self, frame: &mut DrawElement) {
        let said = |pick: fn(&SceneTiming) -> bool| {
            self.scene
                .iter_ordered()
                .filter(|other| !other.is_deleted && is_frame(other) && other.id != frame.id)
                .any(|other| other.scene.as_ref().is_some_and(pick))
        };
        let (rated, papered) = (
            said(|timing| timing.rate.is_some()),
            said(|timing| timing.paper.is_some()),
        );
        let pen = self.draws_with();
        if !rated && !papered && pen.is_none() {
            return;
        }
        let facts = self.film_facts();
        let timing = frame.scene.get_or_insert_with(SceneTiming::default);
        if rated {
            timing.rate = Some(facts.rate);
        }
        if papered {
            timing.paper = facts.paper;
        }
        timing.pen = pen;
    }

    /// The picture a film of this board is made of: its size for a short side of `short`
    /// pixels and no wider than `widest`, and how many scenes are of another shape. `None`
    /// with no scene.
    pub fn film_size(
        &self,
        shape: FilmShape,
        short: f64,
        widest: Option<f64>,
        of: Option<&str>,
    ) -> Option<FilmSize> {
        let film = match of {
            Some(id) => Some(self.live_frame(id)?.film.as_deref()),
            None => None,
        };
        let scenes: Vec<(f64, f64)> = self
            .film_scenes()
            .into_iter()
            .filter(|frame| film.is_none_or(|name| frame.film.as_deref() == name))
            .map(|frame| {
                let bounds = element_bounds(frame);
                (bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y)
            })
            .collect();
        film_size(&scenes, shape, short, widest)
    }

    /// Takes the board over to make a film of `width` by `height` pixels.
    pub fn begin_film(&mut self, width: u32, height: u32) {
        self.end_film();
        self.end_act_preview();
        self.camera_anim = None;
        let size = (width.max(2), height.max(2));
        self.film = Some(Film {
            size,
            window_size: (self.width, self.height, self.dpr),
            camera: self.camera,
            shown: whole(size),
        });
        self.width = f64::from(size.0);
        self.height = f64::from(size.1);
        self.dpr = 1.0;
        self.request_draw();
    }

    /// Whether a film is being made.
    pub fn filming(&self) -> bool {
        self.film.is_some()
    }

    /// The window has a new size: while a film is made it is kept for afterwards. Whether
    /// it was.
    pub(super) fn film_keeps_window(&mut self, width: f64, height: f64, dpr: f64) -> bool {
        match self.film.as_mut() {
            Some(film) => {
                film.window_size = (width, height, dpr);
                true
            }
            None => false,
        }
    }

    /// The camera that fits the scene `frame_id` to a picture of `film` pixels. Asked
    /// before a film is begun as well as while it is made: how long it will last depends on
    /// how far the camera flies between two of them. `None` for a frame that is not there.
    pub fn film_fit(&self, frame_id: &str, film: (u32, u32)) -> Option<Camera> {
        let frame = self.live_frame(frame_id)?;
        Some(film_fit(&element_bounds(frame), film))
    }

    /// Puts the scene `frame_id`, `t_ms` after it began and `show_ms` after the film did
    /// ([`Self::set_playback_at`]), in the film's picture. Whether it is there to be put.
    pub fn film_scene(&mut self, frame_id: &str, t_ms: f64, show_ms: f64) -> bool {
        let Some(size) = self.film.as_ref().map(|film| film.size) else {
            return false;
        };
        let Some(camera) = self.film_fit(frame_id, size) else {
            return false;
        };
        self.film_picture(camera, frame_id, frame_id, 1.0, t_ms, show_ms)
    }

    /// Puts a moment of the flight between two scenes in the film's picture: the camera is
    /// at `camera`, `at` of the way from the scene `from` to the scene `to` (0 to 1), of
    /// which nothing has been drawn yet.
    pub fn film_flight(
        &mut self,
        from: &str,
        to: &str,
        at: f64,
        camera: Camera,
        show_ms: f64,
    ) -> bool {
        self.film_picture(camera, from, to, at, 0.0, show_ms)
    }

    fn film_picture(
        &mut self,
        camera: Camera,
        from: &str,
        to: &str,
        at: f64,
        t_ms: f64,
        show_ms: f64,
    ) -> bool {
        let Some(size) = self.film.as_ref().map(|film| film.size) else {
            return false;
        };
        let (Some(first), Some(last)) = (self.live_frame(from), self.live_frame(to)) else {
            return false;
        };
        if first.film != last.film {
            return false;
        }
        let before = film_window(&element_bounds(first), size);
        let after = film_window(&element_bounds(last), size);
        if let Some(film) = self.film.as_mut() {
            film.shown = window_between(&before, &after, at);
        }
        // No event: the host's camera is the board's, and the board's has not moved.
        self.camera = camera;
        self.set_playback_at(to, t_ms, Some(show_ms));
        self.request_draw();
        true
    }

    /// The bars of the film's picture, in pixels: what is round the scene, painted over
    /// with the paper it is on. Empty when no film is being made, and for a scene that
    /// fills the picture.
    pub fn film_bars(&self) -> Vec<Rect> {
        self.film
            .as_ref()
            .map_or_else(Vec::new, |film| film_bars(&film.shown, film.size))
    }

    /// Gives the board back: the show is over, and the window and the camera are as they
    /// were. Nothing when no film is being made.
    pub fn end_film(&mut self) {
        let Some(film) = self.film.take() else {
            return;
        };
        self.clear_playback();
        (self.width, self.height, self.dpr) = film.window_size;
        self.camera = film.camera;
        self.request_draw();
    }

    /// `view` as it is in a film's picture: the board and what is on it, and nothing of the
    /// editor or of anyone else at the board. As it came, when no film is being made.
    pub(super) fn as_filmed<'a>(&self, mut view: PaintView<'a>) -> PaintView<'a> {
        if self.film.is_none() {
            return view;
        }
        view.painted_for = PaintedFor::File;
        view.grid.enabled = false;
        view.selected.clear();
        view.group_box = None;
        view.marquee = None;
        view.lasso.clear();
        view.laser.clear();
        view.peer_lasers.clear();
        view.peer_marks.clear();
        view.snap_guides.clear();
        view.flowchart_pending.clear();
        view.frame_names.clear();
        view.linear_handles.clear();
        view.radius_handles.clear();
        view.joint_marks.clear();
        view.binding_highlight = None;
        view.binding_midpoint = None;
        view.frame_highlight = None;
        view.eraser_ring = None;
        view.pinned_to.clear();
        view.posed = None;
        view
    }

    /// The theme a frame is painted in: the board's, and while a scene is played the
    /// film's paper in place of the board's. A paper is a light sheet, whatever this
    /// screen's theme is, so on it every colour is the one that is stored — the same film
    /// on every machine.
    pub(super) fn theme_shown(&self) -> DrawTheme {
        let mut theme = self.theme.clone();
        if !self.playing {
            return theme;
        }
        let paper = self
            .playback_frame
            .as_deref()
            .and_then(|id| self.scene.get(id))
            .and_then(|frame| frame.scene.as_ref())
            .and_then(|timing| timing.paper.as_deref())
            .and_then(film_paper)
            // A frame brought in from elsewhere says none: it is in this film now.
            .or_else(|| self.film_facts().paper);
        if let Some(paper) = paper {
            theme.background = paper;
            theme.dark_ink = false;
        }
        theme
    }
}

/// The whole of a picture.
fn whole(size: (u32, u32)) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width: f64::from(size.0),
        height: f64::from(size.1),
    }
}
