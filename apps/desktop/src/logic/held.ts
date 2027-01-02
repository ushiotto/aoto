// つまみの値を「何に対して」決めたか。値の書き換えは、作ったときから送るまで、これを一緒に持つ (src/logic/hand.ts)。
//
// オーディオクリップの値と、サンプラーとパッドの音の中の場所は、見ていた音の中でだけ意味がある。同じクリップ・同じデバイスでも、音が
// 替わったら (Undo、CLI、ファイルの差し替え)、押したあとでも、打ちかけでも、もう当てない。
import type { MacroId, Project, RackChainId, TrackId } from "../types";
import { isClipKnob, type KnobParam } from "./chain";
import { clipIn, clipSoundOf, mayBeThere } from "./clips";
import { findDevice } from "./devices";
import { chainKey, clipOwner, macroKey, padOwner, sendKey, type Owner } from "./owner";
import { findPad, padMayBeThere, padSound } from "./pads";
import { isPlace, soundOf } from "./sampler";

/** つまみの持ち主と、そのとき鳴らしていた音 (どの音声ファイルの、どの中身か。音に関わらないなら null)。 */
export interface Held {
  readonly owner: Owner;
  readonly sound: string | null;
}

function soundUnder(project: Project, owner: Owner): string | null {
  const clip = clipOwner(owner);
  if (clip !== null) return clipSoundOf(project, clipIn(project, clip)?.clip);
  const pad = padOwner(owner);
  if (pad !== null) return padSound(project, pad);
  const host = typeof owner === "string" ? undefined : findDevice(project, owner)?.host;
  return host === undefined ? null : soundOf(project, host.id);
}

/** `project` を見て、`owner` を掴む・打ち込みはじめる・押す。 */
export const holding = (project: Project, owner: Owner): Held => ({ owner, sound: soundUnder(project, owner) });
/** センドとチェーンとマクロは、音に関わらない。 */
export const holdingSend = (from: TrackId, to: TrackId): Held => ({ owner: sendKey(from, to), sound: null });
export const holdingChain = (chain: RackChainId): Held => ({ owner: chainKey(chain), sound: null });
export const holdingMacro = (macro: MacroId): Held => ({ owner: macroKey(macro), sound: null });

/** `a` に対して決めた `params` の値を、`b` に当ててよいか。 */
export const sameHeld = (a: Held, b: Held, params: readonly KnobParam[]): boolean =>
  a.owner === b.owner && (a.sound === b.sound || !params.some((param) => isClipKnob(param) || isPlace(param)));

/** クリップかパッドが見つからないが、まだ読んでいない並びにあるかもしれない。送るときに、また確かめる。 */
const isUnread = (project: Project, owner: Owner): boolean => {
  const clip = clipOwner(owner);
  const pad = padOwner(owner);
  if (pad !== null) return findPad(project, pad) === null && padMayBeThere(project, pad);
  return clip !== null && clipIn(project, clip) === null && mayBeThere(project, clip);
};
/** `held` に対して決めた `params` の値が、`project` でも、見ていた音のものか。 */
export const stillOn = (held: Held, params: readonly KnobParam[], project: Project): boolean =>
  sameHeld(held, holding(project, held.owner), params) || isUnread(project, held.owner);
