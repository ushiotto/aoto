// スロットが、まだ分からないトラックのある曲。
import type { Project, TrackId } from "../types";
import { audioClip, BREAK, loops } from "./clipFixtures";
import { clip, project, track } from "./fixtures";

/** トラック `id` のスロットが、まだ分からない。 */
export const unread = (from: Project, id: TrackId): Project => ({
  ...from,
  tracks: from.tracks.map((own) => (own.id === id ? { ...own, clips: { at: own.clips.at + 1, list: null } } : own)),
});
export const INTRO = { id: 1, name: "Intro" };
export const DROP = { id: 2, name: "Drop" };
/** Bass (10): Riff (50) と空。Lead (11): Hook (52) と End (53)。Loops (90): Break (51) と空。 */
export const SONG = project({
  scenes: [INTRO, DROP],
  tracks: [
    track({ clips: [clip({ id: 50, name: "Riff" }), null] }),
    track({ id: 11, name: "Lead", clips: [clip({ id: 52, name: "Hook" }), clip({ id: 53, name: "End" })] }),
    loops([audioClip({ id: 51 }), null]),
  ],
  assets: [BREAK],
});
/** {@link SONG} の、Lead のスロットが分からないもの。 */
export const HALF = unread(SONG, 11);
