// つまみの値が、見ていた音のものでなくなったか。値の状態機械 (src/logic/hand.ts) が、掴んでいる値・待っている値をやめるのに使う。
import type { View } from "../types";
import type { KnobParam } from "./chain";
import { clipSoundOf, soundClipIn } from "./clips";
import { findDevice } from "./devices";
import { clipOwner, type Owner } from "./knobs";
import { isPlace, soundOf } from "./sampler";

/**
 * 見ていた音 (中身) のものだった値が、別の音のものになったか。同じ値でも、もう見ていたものではない: サンプラーでは、音の中の場所。
 * オーディオクリップでは、どの値も (クリップは、音を鳴らすだけのもの)。
 */
export function displaced(owner: Owner, params: readonly KnobParam[], before: View, after: View): boolean {
  const clip = clipOwner(owner);
  if (clip !== null) {
    const soundIn = ({ project }: View) => clipSoundOf(project, soundClipIn(project, clip)?.clip);
    return soundIn(before) !== soundIn(after);
  }
  if (typeof owner === "string" || !params.some((param) => isPlace(param))) return false;
  const found = findDevice(before.project, owner);
  return found !== null && soundOf(before.project, found.track.id) !== soundOf(after.project, found.track.id);
}
