// 音の入る先が、押したときに見ていたままか (src/logic/premise.ts の一部)。
import type { ImportTarget, SlotRef, View } from "../types";
import { sameInstrument, samePad, sameSampler, sameSound, trackIn } from "./premiseParts";
import { isEmptyFor, openBlank } from "./slots";

export const SLOT_TAKEN = "そのスロットは、もう空ではないか、無くなっています。何もしていません";
const SAMPLER_CHANGED = "そのサンプラーは、もう無いか、別の音に替わっています。何もしていません";
const PAD_CHANGED = "そのパッドは、もう無いか、別の音に替わっています。何もしていません";
const NOTE_TAKEN = "そのトラックは、もう無いか、音源が替わったか、そのノートのパッドができています。何もしていません";
const NO_SCENE = "そのシーンは、もうありません。何もしていません";

/** 依頼が指すスロットが、まだ空のスロットか。画面は、いつも ID で指す。 */
export const emptyThere = ({ track, scene }: SlotRef, { project }: View) =>
  typeof track !== "number" && typeof scene !== "number" && isEmptyFor(project, { track, scene });

/** 依頼が指すスロットが、まだ、ノートを置ける空のスロットか。 */
export const blankThere = ({ track, scene }: SlotRef, { project }: View) =>
  typeof track !== "number" &&
  typeof scene !== "number" &&
  openBlank(project, { track: track.id, scene: scene.id }) !== null;

/** 取り込む先 `into` へ入れられない理由。 */
export function intoObjection(into: ImportTarget, seen: View, now: View): string | null {
  const between = { seen: seen.project, now: now.project };
  switch (into.type) {
    case "slot":
      return emptyThere(into, now) ? null : SLOT_TAKEN;
    case "sampler": {
      const { track } = into;
      const same = typeof track !== "number" && sameSampler({ track }, between) && sameSound({ track }, between);
      return same ? null : SAMPLER_CHANGED;
    }
    case "pad": {
      const { track, pad } = into;
      const same = typeof track !== "number" && typeof pad !== "number" && samePad({ track, pad }, between);
      return same ? null : PAD_CHANGED;
    }
    case "new_pad": {
      const { track, note } = into;
      const free =
        typeof track !== "number" &&
        sameInstrument({ track }, between) &&
        trackIn(now.project, track)?.pads?.some((pad) => pad.note === note) !== true;
      return free ? null : NOTE_TAKEN;
    }
    case "new_audio_track":
    case "sliced": {
      const { scene } = into;
      return typeof scene !== "number" && now.project.scenes.some(({ id }) => id === scene.id) ? null : NO_SCENE;
    }
    default:
      return into satisfies never;
  }
}
