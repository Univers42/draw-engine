/**
 * The rate a stepped scene's step is counted in — **called, not written**.
 *
 * A scene's rhythm is a count of pictures of the video (`SceneTiming.step`), and how long
 * that is depends on how many pictures a second the video has. The engine holds that
 * number (`crates/draw-engine/src/scene/playback.rs` › `PICTURES_A_SECOND`,
 * `scene_rate`); a host that makes the video takes its pictures at the same rate, or a
 * step is two pictures and three by turns. This is the binding it reads the number by.
 */
import { picturesASecond as enginePicturesASecond } from "../pkg/draw_engine.js";

/** How many pictures of the video a second a step is counted in, when nothing says. */
export function picturesASecond(): number {
  return enginePicturesASecond();
}
