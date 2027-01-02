// 新しい音が入る空き: 1 つのシーンから下のスロットと、1 つのノートから上のパッド。DOM に依存しない。
import { PAD_LIMITS } from "../parameters";
import type { Project, SceneId, Track } from "../types";
import { padsOf } from "./pads";
import { slotsOf } from "./slots";

const LAST_NOTE = 127;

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

/** `track` の、`note` から上の空いているノート。足せるパッドの数まで。まだ分からなければ null。 */
export function freeNotes(track: Track, note: number): number[] | null {
  const pads = padsOf(track);
  if (pads === null) return null;
  const above = Array.from({ length: Math.max(LAST_NOTE + 1 - note, 0) }, (_, index) => note + index);
  return above.filter((one) => pads.every((pad) => pad.note !== one)).slice(0, PAD_LIMITS.pads - pads.length);
}
