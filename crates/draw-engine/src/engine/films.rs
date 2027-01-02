//! A video's name and the order its scenes join it in.

use std::collections::{BTreeMap, HashMap};

use super::DrawEngine;
use crate::scene::film::clean_film_name;
use crate::scene::playback::{film_order, scene_order, MAX_PATH_STEP};
use crate::scene::DrawElement;

#[derive(serde::Deserialize)]
pub struct FilmPart {
    pub ids: Vec<String>,
    pub film: Option<String>,
}

#[derive(Default)]
struct Members<'a> {
    staying: Vec<&'a DrawElement>,
    joining: Vec<&'a DrawElement>,
}

impl DrawEngine {
    /// Moves live frames together in one step and counts the frames written.
    pub fn put_scenes_in_films(&mut self, parts: &[FilmPart]) -> usize {
        let mut targets = HashMap::new();
        for part in parts {
            let film = part.film.as_deref().and_then(clean_film_name);
            for id in &part.ids {
                targets.insert(id.as_str(), film.clone());
            }
        }
        if targets.is_empty() {
            return 0;
        }
        let mut videos = BTreeMap::<Option<&str>, Members>::new();
        for id in scene_order(self.scene.iter_ordered()) {
            let frame = self.scene.get(id).expect("a frame in the scene");
            let film = targets.get(id).unwrap_or(&frame.film).as_deref();
            let members = videos.entry(film).or_default();
            if film == frame.film.as_deref() {
                members.staying.push(frame);
            } else {
                members.joining.push(frame);
            }
        }

        let mut changed = Vec::new();
        for (film, members) in videos {
            if members.joining.is_empty() {
                continue;
            }
            // Keep the steps of a new video. In an existing one, number the
            // unplaced tail before the newcomers so it stays ahead of them.
            let existing = members.staying.len();
            let last = members.staying.iter().filter_map(|f| f.path_step).max();
            let unplaced = members
                .staying
                .iter()
                .filter(|f| f.path_step.is_none())
                .count();
            let mut next = last.map_or(0, |step| u64::from(step) + 1);
            let renumber =
                next + (unplaced + members.joining.len()) as u64 > u64::from(MAX_PATH_STEP) + 1;
            for (at, frame) in members
                .staying
                .into_iter()
                .chain(members.joining)
                .enumerate()
            {
                let step = if existing == 0 {
                    frame.path_step
                } else if renumber {
                    Some(at as u32)
                } else if at < existing && frame.path_step.is_some() {
                    frame.path_step
                } else {
                    next += 1;
                    Some((next - 1) as u32)
                };
                if step != frame.path_step || frame.film.as_deref() != film {
                    let mut patched = frame.clone();
                    patched.film = film.map(str::to_owned);
                    patched.path_step = step;
                    changed.push(patched);
                }
            }
        }
        let count = changed.len();
        if count > 0 {
            self.apply_patches(changed);
        }
        count
    }

    /// Renames the frames carrying the old name when the edit is made.
    pub fn rename_film(&mut self, from: Option<&str>, to: Option<&str>) -> usize {
        let from = from.and_then(clean_film_name);
        let ids = film_order(self.scene.iter_ordered(), from.as_deref())
            .into_iter()
            .map(str::to_owned)
            .collect();
        self.put_scenes_in_films(&[FilmPart {
            ids,
            film: to.map(str::to_owned),
        }])
    }
}
