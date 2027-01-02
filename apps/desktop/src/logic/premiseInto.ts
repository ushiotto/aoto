// 音の入る先が、押したときに見ていたままか (src/logic/premise.ts の一部)。
import type { ImportTarget, SlotRef, Spread, View } from "../types";
import { clipsOf } from "./clips";
import { samePad } from "./premisePads";
import { sameInstrument, sameSampler, sameSound, sameTable, trackIn } from "./premiseParts";
import { freeNotes, freeScenes } from "./freeSpots";
import { knownPads, padsOf } from "./pads";
import { isEmptyFor, openBlank, slotAt } from "./slots";

const SLOT_TAKEN = "そのスロットは、もう空ではないか、無くなっています。何もしていません";
const SLOT_UNREAD = "そのスロットに何があるかを、まだ読んでいます。何もしていません";
const CLIP_GONE = "重ねるクリップが、もうありません。何もしていません";
const SAMPLER_CHANGED = "そのサンプラーは、もう無いか、別の音に替わっています。何もしていません";
const TABLE_CHANGED = "そのトラックは、もう無いか、音源か表が替わっています。何もしていません";
const PAD_CHANGED = "そのパッドは、もう無いか、別の音に替わっています。何もしていません";
const NOTE_TAKEN = "そのトラックは、もう無いか、音源が替わったか、そのノートのパッドができています。何もしていません";
const PADS_UNREAD = "そのトラックのパッドを、まだ読んでいます。何もしていません";
const SPOTS_CHANGED = "落としたところの空きが、見ていたときと変わっています。何もしていません";
const NO_SCENE = "そのシーンは、もうありません。何もしていません";

/** 空のスロットだと当てにして、そうでなかったわけ。 */
export const slotTaken = ({ track }: SlotRef, { project }: View): string => {
  const own = typeof track === "number" ? undefined : trackIn(project, track);
  return own && clipsOf(own) === null ? SLOT_UNREAD : SLOT_TAKEN;
};

/** 依頼が指すトラックに、まだ読んでいないパッドがあるか。 */
const padsUnread = ({ track }: Pick<SlotRef, "track">, { project }: View): boolean => {
  const own = typeof track === "number" ? undefined : trackIn(project, track);
  return own !== undefined && padsOf(own) === null;
};

/** 依頼が指すスロットが、まだ空のスロットか。画面は、いつも ID で指す。 */
export const emptyThere = ({ track, scene }: SlotRef, { project }: View) =>
  typeof track !== "number" && typeof scene !== "number" && isEmptyFor(project, { track, scene });

/** 依頼が指すスロットが、まだ、ノートを置ける空のスロットか。 */
export const blankThere = ({ track, scene }: SlotRef, { project }: View) =>
  typeof track !== "number" &&
  typeof scene !== "number" &&
  openBlank(project, { track: track.id, scene: scene.id }) !== null;

/** 依頼が指すスロットの、クリップの ID。空か、スロットが無ければ null。 */
const clipIn = ({ track, scene }: SlotRef, { project }: View) =>
  typeof track === "number" || typeof scene === "number"
    ? null
    : (slotAt(project, { track: track.id, scene: scene.id })?.slot.clip?.id ?? null);

/**
 * 録音を始めるスロット `slot` が、見ていたときと同じか: 空なら、まだ空。ノートのクリップに重ねるなら、同じクリップが、まだある。
 */
export function recordObjection(slot: SlotRef, seen: View, now: View): string | null {
  if (emptyThere(slot, now) || blankThere(slot, now)) return clipIn(slot, seen) === null ? null : CLIP_GONE;
  const own = clipIn(slot, now);
  return own !== null && own === clipIn(slot, seen) ? null : slotTaken(slot, now);
}

/** `count` 個を入れる先 `into` に入れられない理由。見せていたところと、1 つでも違えば、入れない。 */
export function spreadObjection(into: Spread, count: number, seen: View, now: View): string | null {
  const { track } = into;
  if (typeof track === "number") return SPOTS_CHANGED;
  const spots = ({ project }: View): string | null => {
    const own = trackIn(project, track);
    if (own === undefined) return null;
    if (into.type === "pads") return freeNotes(own, into.note)?.slice(0, count).join() ?? null;
    const { scene } = into;
    return typeof scene === "number" ? null : freeScenes(project, own, scene.id).slice(0, count).join();
  };
  if (into.type === "pads" && padsUnread(into, now)) return PADS_UNREAD;
  const between = { seen: seen.project, now: now.project };
  const same = into.type === "slots" || sameInstrument({ track }, between);
  const found = spots(now);
  return same && found !== null && found === spots(seen) ? null : SPOTS_CHANGED;
}

/** 取り込む先 `into` へ入れられない理由。 */
export function intoObjection(into: ImportTarget, seen: View, now: View): string | null {
  const between = { seen: seen.project, now: now.project };
  switch (into.type) {
    case "slot":
      return emptyThere(into, now) ? null : slotTaken(into, now);
    case "sampler": {
      const { track } = into;
      const same = typeof track !== "number" && sameSampler({ track }, between) && sameSound({ track }, between);
      return same ? null : SAMPLER_CHANGED;
    }
    case "table": {
      const { track } = into;
      const same = typeof track !== "number" && sameInstrument({ track }, between) && sameTable({ track }, between);
      return same ? null : TABLE_CHANGED;
    }
    case "pad": {
      const { track, pad } = into;
      const same = typeof track !== "number" && typeof pad !== "number" && samePad({ track, pad }, between);
      if (padsUnread(into, now)) return PADS_UNREAD;
      return same ? null : PAD_CHANGED;
    }
    case "new_pad": {
      const { track, note } = into;
      const free =
        typeof track !== "number" &&
        sameInstrument({ track }, between) &&
        !knownPads(trackIn(now.project, track) ?? {}).some((pad) => pad.note === note);
      if (padsUnread(into, now)) return PADS_UNREAD;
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
