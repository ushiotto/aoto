// まとめて取り込む音の行き先。決めるのはアプリ (crates/aoto-app/src/several.rs) で、これは、落とす前に見せるための写し: 同じ表
// (crates/aoto-app/tests/fixtures/spread.json) で、両方を確かめる (spread.test.ts)。DOM に依存しない。
import type { Project, SceneId, Spread, Track, TrackId } from "../types";
import { clipsOf } from "./clips";
import { drumsOf, PADS_UNREAD, type PadPlace } from "./foundPads";
import { freeNotes, freeScenes } from "./freeSpots";
import { plain } from "./plainText";
import { noteName } from "./rollMath";
import type { Slot } from "./slots";

/** 入るところ: スロットのシーンか、新しいパッドのノート (ファイルの順)。どちらも空なら、取り込むだけ。 */
export interface Spots {
  into?: Spread;
  track: TrackId | null;
  scenes: readonly SceneId[];
  notes: readonly number[];
  /** どこへ、の言い方。 */
  where: string;
  /** 埋まっているところを飛ばすか。 */
  skips: boolean;
}

const NOWHERE: Spots = { track: null, scenes: [], notes: [], where: "", skips: false };

function downFrom(project: Project, track: Track, scene: SceneId, count: number): Spots | string {
  const order = project.scenes.map(({ id }) => id);
  const from = `${plain(track.name)} › シーン ${String(order.indexOf(scene) + 1)} から下`;
  const free = freeScenes(project, track, scene);
  if (free.length < count)
    return `${String(count)} 個は入りません: ${from}の空きは ${String(free.length)} 個です。シーンをあと ${String(count - free.length)} 個足すと、入ります`;
  const scenes = free.slice(0, count);
  return {
    into: { type: "slots", track: { id: track.id }, scene: { id: scene } },
    track: track.id,
    scenes,
    notes: [],
    where: `${from}へ`,
    skips: scenes.some((id, index) => id !== order[order.indexOf(scene) + index]),
  };
}

function upFrom(track: Track, note: number, count: number): Spots | string {
  const from = `${plain(track.name)} › ${noteName(note)} から上`;
  const free = freeNotes(track, note);
  if (free === null) return PADS_UNREAD;
  if (free.length < count)
    return `${String(count)} 個は入りません: ${from}に足せるパッドは ${String(free.length)} 枚です`;
  const notes = free.slice(0, count);
  return {
    into: { type: "pads", track: { id: track.id }, note },
    track: track.id,
    scenes: [],
    notes,
    where: `${from}の新しいパッドへ`,
    skips: notes.some((one, index) => one !== note + index),
  };
}

/** `count` 個の音を、`under` に落としたときに入るところ。入れられないなら、そのわけ。 */
export function spotsAt(
  project: Project,
  count: number,
  { over, pad }: { over: Slot | null; pad: PadPlace | null },
): Spots | string {
  if (pad !== null) {
    const track = drumsOf(project, pad);
    return track === null ? "そのトラックは、もうドラムではありません" : upFrom(track, pad.note, count);
  }
  if (over === null) return NOWHERE;
  const track = project.tracks.find(({ id }) => id === over.track);
  if (track && clipsOf(track) === null) return "ここのスロットを、まだ読んでいます";
  return track?.role === "audio"
    ? downFrom(project, track, over.scene, count)
    : "ここには置けません: いくつもの音は、オーディオトラックのスロットか、ドラムのパッドに入ります";
}
