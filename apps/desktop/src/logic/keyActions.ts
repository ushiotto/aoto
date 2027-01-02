// キーの操作が出す値を、いまの画面の状態から作る。どれも、画面のボタンが出すのと同じ値 (`Action`、選択の移動)。
// マス目のキーは、曲の配置には効かない: 曲で選んだものを、マス目の Delete が消さないように (`chosenSlot`)。
import type { Action } from "./action";
import { hasClips } from "./clips";
import type { Context, UiOp } from "./keyPress";
import { clearClip } from "./rollDrag";
import { duplicateClip, pasteClip, type Way } from "./clipMoves";
import { chosenSlot, createClip, openClip, sameChosen, slotAt, slotsOf } from "./slots";
import { clipToSong } from "./songPut";

/** Delete (セッションのマス目): 選んでいるスロットのクリップを消す。 */
export function deleteClip({ state }: Context): readonly Action[] {
  if (state.view === null) return [];
  const open = openClip(state.view.project, chosenSlot(state.selected));
  return open === null ? [] : [clearClip({ track: open.track.id, clip: open.clip.id })];
}

/** ⇧⌘M (セッションのマス目): 選んでいる空のスロットに、クリップを作る。トラックが鳴っていても、止めない。 */
export function createSelected({ state }: Context): readonly Action[] {
  const at = chosenSlot(state.selected);
  return at === null || state.view === null || slotAt(state.view.project, at) === null ? [] : [createClip(at)];
}

/** ⌘X / ⌘C (セッションのマス目): 選んでいるスロットのクリップを持つ。⌘V で置くまで、何も送らない。 */
export const liftSelected =
  (way: Way) =>
  ({ state }: Context): UiOp | null => {
    const from = chosenSlot(state.selected);
    const open = state.view && openClip(state.view.project, from);
    if (from === null || !open) return null;
    return { type: "lift", lifted: { way, clip: open.clip.id, from } };
  };

/** ⌘V (セッションのマス目): 持っているクリップを、選んでいるスロットに置く。 */
export function pasteLifted({ state }: Context): readonly Action[] {
  const command = state.view && pasteClip(state.view.project, state.lifted, chosenSlot(state.selected));
  return command === null ? [] : [command];
}

/** ⌘D (セッションのマス目): 選んでいるクリップを、下の最初の空いているスロットへ複製する。 */
export function duplicateSelected({ state }: Context): readonly Action[] {
  const open = state.view && openClip(state.view.project, chosenSlot(state.selected));
  return open ? [duplicateClip(open.clip.id)] : [];
}

/** ⇧⌘D (セッションのマス目): 選んでいるクリップを、曲の終わりに置く。 */
export function putSelected({ state }: Context): readonly Action[] {
  const open = state.view && openClip(state.view.project, chosenSlot(state.selected));
  return open ? [clipToSong({ track: open.track.id, clip: open.clip.id })] : [];
}

const STEPS: Readonly<Record<string, { track: number; scene: number }>> = {
  ArrowLeft: { track: -1, scene: 0 },
  ArrowRight: { track: 1, scene: 0 },
  ArrowUp: { track: 0, scene: -1 },
  ArrowDown: { track: 0, scene: 1 },
};

const clampIndex = (index: number, length: number) => Math.max(0, Math.min(length - 1, index));

/**
 * 矢印 (セッションのマス目): 選んでいるスロットを隣へ動かす。何も選んでいなければ、左上のスロットを選ぶ。
 * 選ぶだけで、鳴らさない (選択は画面だけの状態)。
 */
export function moveSelection({ state, key: pressed }: Context): UiOp | null {
  const step = STEPS[pressed];
  if (step === undefined || state.view === null) return null;
  const { scenes } = state.view.project;
  // リターンとグループにはスロットがないので、飛ばす。
  const tracks = state.view.project.tracks.filter(hasClips);
  const at = chosenSlot(state.selected);
  const trackAt = tracks.findIndex((track) => track.id === at?.track);
  const sceneAt = scenes.findIndex((scene) => scene.id === at?.scene);
  const chosen = trackAt !== -1 && sceneAt !== -1;
  const track = tracks[chosen ? clampIndex(trackAt + step.track, tracks.length) : 0];
  const slot = track && slotsOf(track, scenes)[chosen ? clampIndex(sceneAt + step.scene, scenes.length) : 0];
  if (track === undefined || slot === undefined) return null;
  const next = { track: track.id, scene: slot.scene.id };
  return sameChosen(next, at) ? null : { type: "select", slot: next };
}
