// キーの操作が出す値を、いまの画面の状態から作る。どれも、画面のボタンが出すのと同じ値 (`Action`、選択の移動)。
import type { NoteId, Project } from "../types";
import type { Action, Intent } from "./action";
import { hasClips, notesOf } from "./clips";
import type { Context, UiOp } from "./keyPress";
import { clearClip } from "./rollDrag";
import { STEP_BEATS } from "./rollMath";
import { duplicateClip, pasteClip, type Way } from "./clipMoves";
import { createClip, openClip, openContent, slotsOf, type Slot } from "./slots";

/** Delete (セッションのマス目): 選んでいるスロットのクリップを消す。 */
export function deleteClip({ state }: Context): readonly Action[] {
  if (state.view === null) return [];
  const open = openClip(state.view.project, state.selected);
  return open === null ? [] : [clearClip({ track: open.track.id, clip: open.clip.id })];
}

/** ⇧⌘M (セッションのマス目): 選んでいる空のスロットに、クリップを作る。トラックが鳴っていても、止めない。 */
export const createSelected = ({ state }: Context): readonly Action[] =>
  state.selected === null ? [] : [createClip(state.selected)];

/** ⌘X / ⌘C (セッションのマス目): 選んでいるスロットのクリップを持つ。⌘V で置くまで、何も送らない。 */
export const liftSelected =
  (way: Way) =>
  ({ state }: Context): UiOp | null => {
    const open = state.view && openClip(state.view.project, state.selected);
    if (state.selected === null || !open) return null;
    return { type: "lift", lifted: { way, clip: open.clip.id, from: state.selected } };
  };

/** ⌘V (セッションのマス目): 持っているクリップを、選んでいるスロットに置く。 */
export function pasteLifted({ state }: Context): readonly Action[] {
  const command = state.view && pasteClip(state.view.project, state.lifted, state.selected);
  return command === null ? [] : [command];
}

/** ⌘D (セッションのマス目): 選んでいるクリップを、下の最初の空いているスロットへ複製する。 */
export function duplicateSelected({ state }: Context): readonly Action[] {
  const open = state.view && openClip(state.view.project, state.selected);
  return open ? [duplicateClip(open.clip.id)] : [];
}

/** フォーカスのあるノートと、それが入っているクリップ (開いているクリップ)。 */
function focusedNote(project: Project, selected: Slot | null, note: NoteId | null) {
  const open = openContent(project, selected);
  const found = open && notesOf(open.clip).find((candidate) => candidate.id === note);
  return open !== null && found ? { ...open, note: found } : null;
}

/** Delete (ピアノロール): フォーカスのあるノートを消す。 */
export function deleteNote({ state, focus }: Context): readonly Action[] {
  if (state.view === null) return [];
  const at = focusedNote(state.view.project, state.selected, focus.note);
  if (at === null) return [];
  return [{ type: "note_remove", track: { id: at.track.id }, scene: { clip: at.clip.id }, note: { id: at.note.id } }];
}

const NUDGES: Readonly<Record<string, { start: number; pitch: number }>> = {
  ArrowLeft: { start: -STEP_BEATS, pitch: 0 },
  ArrowRight: { start: STEP_BEATS, pitch: 0 },
  ArrowUp: { start: 0, pitch: 1 },
  ArrowDown: { start: 0, pitch: -1 },
};

/**
 * 矢印 (ピアノロール): フォーカスのあるノートを、16 分音符 1 つ・半音 1 つ動かす。
 *
 * いまの位置から決まる操作 (`Intent`): 送る直前の中身から行き先を作るので、押しっぱなしでも 1 つずつ進む。
 * クリップと音の高さの範囲の外へは出ない (端では何も送らない)。ノートがもう無ければ、何も送らない。
 */
export function nudgeNote({ state, focus, key: pressed }: Context): readonly Action[] {
  const by = NUDGES[pressed];
  const { selected } = state;
  const noteId = focus.note;
  if (by === undefined || state.view === null || focusedNote(state.view.project, selected, noteId) === null) return [];
  const intent: Intent = (project) => {
    const at = focusedNote(project, selected, noteId);
    if (at === null) return null;
    const start = at.note.start + by.start;
    const pitch = at.note.pitch + by.pitch;
    if (start < 0 || start >= at.clip.length_beats || pitch < 0 || pitch > 127) return null;
    return {
      type: "note_move",
      track: { id: at.track.id },
      scene: { clip: at.clip.id },
      note: { id: at.note.id },
      pitch,
      start,
    };
  };
  return [intent];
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
  const trackAt = tracks.findIndex((track) => track.id === state.selected?.track);
  const sceneAt = scenes.findIndex((scene) => scene.id === state.selected?.scene);
  const chosen = trackAt !== -1 && sceneAt !== -1;
  const track = tracks[chosen ? clampIndex(trackAt + step.track, tracks.length) : 0];
  const slot = track && slotsOf(track, scenes)[chosen ? clampIndex(sceneAt + step.scene, scenes.length) : 0];
  if (track === undefined || slot === undefined) return null;
  const next = { track: track.id, scene: slot.scene.id };
  return next.track === state.selected?.track && next.scene === state.selected.scene
    ? null
    : { type: "select", slot: next };
}
