//! The other people in the room: what each of them holds, and what their gesture in
//! progress looks like right now.
//!
//! Two things came up drawing together. A shape someone was drawing or moving appeared
//! on everyone else's screen only when they let go — nothing moved in between. And two
//! people could take hold of the same shape at once: one erased it while the other was
//! moving it, and the other's next edit brought it back. Correct, by the merge rule, and
//! nothing like what either of them meant.
//!
//! So the host tells the engine, as it learns it from the live link:
//!
//! - **what each peer holds** — what they have selected, and what their gesture is
//!   changing. Nobody else can touch it: it cannot be selected, moved, resized, edited,
//!   deleted or erased, exactly as if it were locked, and it is outlined in that peer's
//!   colour with their name on it, the way Figma shows who is where;
//! - **their gesture in progress** — the elements as they are this instant, before the
//!   gesture is committed. They are painted in place of the committed ones, so a shape
//!   moves on every screen while it is being moved, and grows while it is being drawn.
//!   Painted only: they are not in the scene, not in its history, not saved. The commit
//!   arrives afterwards as an ordinary patch.
//!
//! Who holds what when two people take the same shape at the same moment is the host's
//! to settle before it gets here (`peerClaims.ts`): both sides see both claims and pick
//! the same winner. The engine only obeys — and when what it had selected is now held
//! by someone else, it lets go.

use std::collections::HashMap;

use crate::engine::DrawEngine;
use crate::interaction::{LaserPoint, LaserTrails};
use crate::scene::DrawElement;

/// One other person in the room, as the host last heard of them.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    /// A CSS colour: their cursor's, their outline's.
    pub color: String,
    /// What they hold: nobody else may touch these.
    #[serde(default)]
    pub holds: Vec<String>,
    /// Their gesture in progress: these elements as they are right now, uncommitted.
    #[serde(default)]
    pub preview: Vec<DrawElement>,
}

impl DrawEngine {
    /// Replaces what the engine knows of the other people in the room.
    pub fn set_peers(&mut self, mut peers: Vec<Peer>) {
        // Read the way a scene is, so a preview from an engine a version behind still
        // paints.
        for element in peers.iter_mut().flat_map(|peer| peer.preview.iter_mut()) {
            crate::scene::element::normalize_group_ids(element);
        }
        let mut held = HashMap::new();
        for (index, peer) in peers.iter().enumerate() {
            let previewed = peer.preview.iter().map(|element| &element.id);
            for id in peer.holds.iter().chain(previewed) {
                held.entry(id.clone()).or_insert(index);
            }
        }
        // What they hold is out of every style's reach (`style.rs` › `restylable`), so the
        // panel may read differently now.
        if held.len() != self.held.len() || held.keys().any(|id| !self.held.contains_key(id)) {
            self.touch_style();
        }
        // What they show is no change to the scene, and what it changes of a show — the edge a
        // scene's things are cut at, with its frame in somebody's hand — is in the picture
        // kept while the camera moves. So it is a moment of its own.
        let show = |peers: &[Peer]| peers.iter().any(|peer| !peer.preview.is_empty());
        if self.playing && (show(&self.peers) || show(&peers)) {
            self.reveal_revision = self.reveal_revision.wrapping_add(1);
        }
        self.peers = peers;
        self.held = held;
        self.release_held_cuts();

        // A style preview — the opacity slider mid-drag — changes elements with no gesture
        // in progress, and its release commits them. What someone else takes of it is
        // given back now, as it was, and what they send is taken as it comes. Committed
        // with the rest instead, it was stamped above their copy: the words they had typed
        // into a label went back to the old ones on every screen.
        let taken: Vec<String> = self
            .style_preview
            .keys()
            .filter(|id| self.held.contains_key(*id))
            .cloned()
            .collect();
        for id in &taken {
            self.style_preview.remove(id);
            self.drop_local_change(id);
        }

        // A text being typed whose label or shape someone else now holds is let go as a
        // gesture on it is: what was typed goes back, and the host's editor closes at its
        // next keystroke (`update_text_edit` answers `false`). See `text_session.rs`.
        let text_taken = self
            .editing_text_id()
            .and_then(|id| self.scene.get(id))
            .is_some_and(|text| {
                self.held.contains_key(&text.id)
                    || text
                        .container_id
                        .as_ref()
                        .is_some_and(|container| self.held.contains_key(container))
            });
        if text_taken {
            self.drop_text_session(None);
            self.abandon_gesture();
        }

        // What someone else now holds is no longer ours — the label of a shape they took
        // included, which a Delete would otherwise unbind from it. A gesture on it is
        // abandoned — put back as it was — rather than committed over their work.
        let lost: Vec<String> = self
            .selected_ids
            .iter()
            .filter(|id| self.is_held(id))
            .cloned()
            .collect();
        if !lost.is_empty() {
            if self
                .local_live_ids()
                .iter()
                .any(|id| self.held.contains_key(id))
            {
                self.abandon_gesture();
            }
            let kept: Vec<String> = self.selected_ids.iter().cloned().collect();
            self.set_selection(kept);
        }
        self.refresh_live();
        self.request_draw();
    }

    /// Puts everything the gesture in progress changed back as it was, and ends it.
    ///
    /// Not `cancel_pointer`, which commits a drag where it was left — right for Escape,
    /// where the change is yours to keep, and wrong here, where it would be stamped over
    /// the work of whoever holds it now. Committed after the restore, so what was
    /// refused from peers during the gesture is taken as it is for any gesture that came
    /// to nothing (`stamp.rs`).
    fn abandon_gesture(&mut self) {
        self.interaction = None;
        self.clear_binding_suggestion();
        self.snap_guides.clear();
        for (id, before) in self.scene.baseline() {
            match before {
                Some(before) => self.scene.put((*before).clone()),
                None => self.scene.discard(&id),
            }
        }
        self.push_history();
        self.refresh_live();
    }

    /// The peer holding `id`, if anyone does.
    pub fn held_by(&self, id: &str) -> Option<&Peer> {
        self.held.get(id).and_then(|&index| self.peers.get(index))
    }

    /// Whether someone else holds `id`, or the shape it is the label of: a label stands for
    /// its shape wherever a press reaches it ([`Self::element_at`]), so it is theirs too.
    /// What the selection lets in ([`Self::set_selection`]).
    pub(crate) fn is_held(&self, id: &str) -> bool {
        self.held.contains_key(id)
            || self
                .scene
                .get(id)
                .and_then(|element| element.container_id.as_deref())
                .is_some_and(|container| self.held.contains_key(container))
    }

    /// Whether an element may not be touched here: locked, a tracing picture nobody is
    /// adjusting, or held by someone else.
    pub(crate) fn untouchable(&self, element: &DrawElement) -> bool {
        self.locked_here(element) || self.held.contains_key(&element.id)
    }

    /// The peer holding the topmost element under a screen point, if one does — so a
    /// click on something in use can say who is using it instead of doing nothing. A label
    /// stands for its shape, as it does for the press ([`Self::element_at`]).
    pub fn peer_at(&self, sx: f64, sy: f64) -> Option<&Peer> {
        let topmost = self.element_at(sx, sy, self.collision_tolerance(), |_| true)?;
        self.held_by(&topmost.id)
    }

    /// The elements this engine's gesture in progress is changing, as they are right now
    /// — what the host sends peers while the gesture runs. Empty between gestures.
    ///
    /// Without their pictures: a photo being dragged went out whole twenty times a
    /// second, megabytes a frame, and a gesture never changes a picture. Peers paint the
    /// one they already decoded for the element (`wasm/paint.rs`).
    ///
    /// What is dragged goes out in the frame it would be let go of in ([`Self::landing`]), and
    /// in the groups it would keep ([`Self::groups_shown`]), so a peer sees it cut as it is cut
    /// here. The document has the frame and the groups it was in until then. What else of a
    /// dragged group is given that frame is not sent, being someone else's: who reads this works
    /// it out ([`Self::frames_peers_give`]).
    pub fn gesture_elements(&self) -> Vec<DrawElement> {
        let live = self.local_live_ids();
        if live.is_empty() {
            return Vec::new();
        }
        self.scene
            .iter_ordered()
            .filter(|element| live.contains(&element.id))
            .map(|element| {
                let mut sent = element.clone();
                sent.data_url = None;
                // Nor a scene's voice: a frame being moved is not its sound.
                sent.sound = None;
                if let Some(frame) = self.landing().and_then(|to| to.frames.get(&sent.id)) {
                    sent.frame_id.clone_from(frame);
                }
                let groups = self.groups_shown(element, self.landing()).len();
                sent.group_ids.truncate(groups);
                sent
            })
            .collect()
    }

    /// Every element a peer is previewing, by id: painted in place of the scene's.
    pub(crate) fn previews(&self) -> HashMap<&str, &DrawElement> {
        self.current_previews()
            .map(|element| (element.id.as_str(), element))
            .collect()
    }

    /// `element` as a peer is showing it, when one is: what is seen of it.
    pub(super) fn as_shown<'a>(
        element: &'a DrawElement,
        previews: &crate::engine::frame::Previews<'a>,
    ) -> &'a DrawElement {
        previews
            .get(element.id.as_str())
            .copied()
            .unwrap_or(element)
    }

    /// The ids peers are previewing, which the painter treats as live.
    pub(crate) fn previewed_ids(&self) -> impl Iterator<Item = &String> {
        self.current_previews().map(|element| &element.id)
    }

    /// The previews not yet overtaken by a commit.
    ///
    /// A gesture's preview carries the version the element had before it; the commit
    /// stamps above that. So once the commit has landed here the scene outranks the
    /// preview and is shown instead — whichever of the commit and the end of the preview
    /// arrives first, the shape never jumps back to where it was.
    pub(super) fn current_previews(&self) -> impl Iterator<Item = &DrawElement> {
        self.peers
            .iter()
            .flat_map(|peer| peer.preview.iter())
            .filter(|preview| {
                self.scene
                    .get(&preview.id)
                    .is_none_or(|committed| committed.version <= preview.version)
            })
    }

    pub fn peers(&self) -> &[Peer] {
        &self.peers
    }

    /// Where a peer's laser pointer is, and whether they are pressing it.
    ///
    /// Their trail is drawn here as it is on their screen — traced from their pointer,
    /// fading the same way, in their colour — as Excalidraw traces a collaborator's from
    /// their pointer updates (`laserTrails.ts`, `updateCollabTrails`). It was drawn on
    /// theirs alone, which made the laser useless for the one thing it is for: pointing
    /// something out to the others.
    ///
    /// Stamped with this engine's clock as each point arrives, so a peer's clock has no
    /// say in how long it lasts.
    pub fn peer_laser(&mut self, id: &str, color: &str, x: f64, y: f64, down: bool) {
        let now = self.now_ms;
        let laser = self
            .peer_lasers
            .entry(id.to_string())
            .or_insert_with(|| PeerLaser {
                color: color.to_string(),
                trails: LaserTrails::default(),
            });
        if laser.color != color {
            laser.color = color.to_string();
        }
        match (down, laser.trails.is_drawing()) {
            (true, false) => laser.trails.start(x, y, now),
            (true, true) => laser.trails.add(x, y, now),
            (false, true) => {
                laser.trails.add(x, y, now);
                laser.trails.end();
            }
            (false, false) => return,
        }
        self.request_draw();
    }

    /// Every peer's laser trails still on screen, each set with its colour.
    pub(crate) fn peer_laser_outlines(&self) -> Vec<(String, Vec<Vec<LaserPoint>>)> {
        self.peer_lasers
            .values()
            .map(|laser| {
                (
                    laser.color.clone(),
                    laser.trails.outlines(self.now_ms, self.camera.scale),
                )
            })
            .filter(|(_, outlines)| !outlines.is_empty())
            .collect()
    }

    /// Settles every peer's trails at `now`: ends a stroke whose release never came,
    /// drops what has faded, and forgets a peer with nothing left on screen. Says whether
    /// anything went.
    pub(crate) fn prune_peer_lasers(&mut self, now: f64) -> bool {
        let peers = self.peer_lasers.len();
        let mut gone = false;
        for laser in self.peer_lasers.values_mut() {
            laser.trails.end_if_idle(now);
            gone |= laser.trails.prune(now);
        }
        self.peer_lasers
            .retain(|_, laser| laser.trails.is_active(now));
        gone || self.peer_lasers.len() != peers
    }

    /// Whether any peer's trail is still on screen.
    pub(crate) fn peer_laser_active(&self) -> bool {
        self.peer_lasers
            .values()
            .any(|laser| laser.trails.is_active(self.now_ms))
    }
}

/// One peer's laser pointer, as this screen draws it.
#[derive(Clone, Debug)]
pub(crate) struct PeerLaser {
    color: String,
    trails: LaserTrails,
}
