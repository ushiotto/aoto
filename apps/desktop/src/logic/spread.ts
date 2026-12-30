// まとめて取り込む音の行き先。決めるのはアプリ (crates/aoto-app/src/several.rs) で、これは、落とす前に見せるための写し: 同じ表
// (crates/aoto-app/tests/fixtures/spread.json) で、両方を確かめる。DOM に依存しない。
import { PAD_LIMITS } from "../parameters";
import type { Project, SceneId, Spread, Track, TrackId } from "../types";
import type { Under } from "./foundDrag";
import { drumsOf } from "./foundPads";
import { padsOf } from "./pads";
import { plain } from "./plainText";
import { noteName } from "./rollMath";
import { slotAt, slotsOf } from "./slots";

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

const LAST_NOTE = 127;
const NOWHERE: Spots = { track: null, scenes: [], notes: [], where: "", skips: false };

/** `track` の、`scene` から下の空のスロット。 */
export function freeScenes(project: Project, track: Track, scene: SceneId): SceneId[] {
  const slots = slotsOf(track, project.scenes);
  const first = slots.findIndex((slot) => slot.scene.id === scene);
  return first === -1
    ? []
    : slots
        .slice(first)
        .filter(({ clip }) => clip === null)
        .map((slot) => slot.scene.id);
}

/** `track` の、`note` から上の空いているノート。足せるパッドの数まで。 */
export function freeNotes(track: Track, note: number): number[] {
  const pads = padsOf(track);
  const above = Array.from({ length: Math.max(LAST_NOTE + 1 - note, 0) }, (_, index) => note + index);
  return above.filter((one) => pads.every((pad) => pad.note !== one)).slice(0, PAD_LIMITS.pads - pads.length);
}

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
export function spotsAt(project: Project, count: number, { over, pad }: Under): Spots | string {
  if (pad !== null) {
    const track = drumsOf(project, pad);
    return track === null ? "そのトラックは、もうドラムではありません" : upFrom(track, pad.note, count);
  }
  if (over === null) return NOWHERE;
  const track = slotAt(project, over)?.track;
  return track?.role === "audio"
    ? downFrom(project, track, over.scene, count)
    : "ここには置けません: いくつもの音は、オーディオトラックのスロットか、ドラムのパッドに入ります";
}
