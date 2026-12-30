// ピアノロールのキーが出す操作 (src/logic/keymapNotes.ts の表から)。効くのは、選んでいるノート。フォーカスのあるノートを選んでいなければ、それ 1 つ。
import type { Note, Project } from "../types";
import type { Action, Intent, IntentCommand } from "./action";
import { isNoteClip, notesOf } from "./clips";
import type { Context, UiOp } from "./keyPress";
import { actingOn, asMarked, type NoteChoice, chosenIn, isChosen } from "./noteChoice";
import { addingNotes } from "./noteAdding";
import { copiedFrom, createComing, placeOf, spanOf } from "./noteCopies";
import { type ClipTarget, copyCommand, louderCommand, moveCommand, pasteCommand, removeCommand } from "./rollDrag";
import { dragLouder, shifted, STEP_BEATS, type Shift } from "./rollMath";
import { openContent } from "./slots";

interface Acting {
  target: ClipTarget;
  clipBeats: number;
  notes: readonly Note[];
}

/** キーが効く選択。フォーカスのあるノートを選んでいなければ、選択ではなく、そのノートに効くので null。 */
const actingChoice = ({ focus: { note, notes = null } }: Context): NoteChoice | null =>
  note === null || isChosen(notes, note) ? notes : null;

/** 効くノートの、いまの姿。1 つも残っていなければ null。 */
function acting(project: Project, context: Context): Acting | null {
  const open = openContent(project, context.state.selected);
  if (open === null) return null;
  const { track, clip } = open;
  const chosen = actingChoice(context);
  const choice = actingOn(chosen, project);
  const notes =
    chosen === null
      ? notesOf(clip).filter(({ id }) => id === context.focus.note)
      : chosenIn(notesOf(clip), choice?.clip === clip.id ? choice : null);
  return notes.length === 0
    ? null
    : { target: { track: track.id, clip: clip.id }, clipBeats: clip.length_beats, notes };
}

/** いまの中身から作る操作。効くノートが、押したときにもう無ければ、null。 */
export function onNotes(context: Context, make: (at: Acting) => IntentCommand | null): Intent | null {
  const { view } = context.state;
  if (view === null) return null;
  // 写したものを待っているあいだは、どれに効くかは、送るときに決まる。
  if (actingChoice(context)?.coming === undefined && acting(view.project, context) === null) return null;
  return (project) => {
    const at = acting(project, context);
    return at && make(at);
  };
}

/** Delete (ピアノロール): ノートを消す。いくつあっても、Undo 1 回で戻る。 */
export function deleteNotes(context: Context): readonly Action[] {
  const intent = onNotes(context, ({ target, notes }) => removeCommand(target, notes));
  return intent === null ? [] : [intent];
}

const NUDGES: Readonly<Record<string, Shift>> = {
  ArrowLeft: { beats: -STEP_BEATS, pitch: 0 },
  ArrowRight: { beats: STEP_BEATS, pitch: 0 },
  ArrowUp: { beats: 0, pitch: 1 },
  ArrowDown: { beats: 0, pitch: -1 },
};

/**
 * 矢印 (ピアノロール): 16 分音符 1 つ・半音 1 つ (`octave` なら、上下に 1 オクターブ) 動かす。
 *
 * いまの位置から決まる操作 (`Intent`): 送る直前の中身から行き先を作るので、押しっぱなしでも 1 つずつ進む。1 つでも、クリップか音の高さの範囲の
 * 外へ出るなら、何も送らない (まとまりの形を保つ)。
 */
export const nudgeNotes =
  (octave: boolean) =>
  (context: Context): readonly Action[] => {
    const step = NUDGES[context.key];
    if (step === undefined) return [];
    const by = octave ? { ...step, pitch: step.pitch * 12 } : step;
    const intent = onNotes(context, ({ target, clipBeats, notes }) => {
      const stays = notes
        .map((note) => shifted(note, by))
        .every(({ start, pitch }) => start >= 0 && start < clipBeats && pitch >= 0 && pitch <= 127);
      return stays ? moveCommand(target, notes, by) : null;
    });
    if (intent === null) return [];
    const within = actingChoice(context);
    return [within === null ? intent : { steps: intent, within }];
  };

/**
 * ↑↓ (強さの欄): ノートの強さを `size` 変える。いくつも選んでいれば、同じだけ。どれか 1 つでも範囲の端に届けば、そこで全体が止まる
 * (ドラッグと同じ)。もう端なら、何も送らない。送る直前の強さから決めるので、押しっぱなしでも積み重なる。
 */
export const louderNotes =
  (size: number) =>
  (context: Context): readonly Action[] => {
    const up = context.key === "ArrowUp";
    if (!up && context.key !== "ArrowDown") return [];
    const intent = onNotes(context, ({ target, notes }) => {
      const [first] = notes;
      if (first === undefined) return null;
      const by = dragLouder(first, notes, first.velocity + (up ? size : -size));
      return by === 0 ? null : louderCommand(target, notes, by);
    });
    if (intent === null) return [];
    const within = actingChoice(context);
    return [within === null ? intent : { steps: intent, within }];
  };

/** ⌘C: ノートを、いま描かれているとおりに写して持つ。何も送らない。 */
export function copyNotes(context: Context): UiOp | null {
  const { view, clipboard } = context.state;
  if (view === null || clipboard === undefined) return null;
  const notes = asMarked(context.focus.notes ?? null);
  const at = acting(view.project, { ...context, focus: { ...context.focus, notes } });
  if (at === null) return null;
  const copied = copiedFrom(at.notes);
  return {
    type: "copy",
    copy: () => {
      clipboard.take(copied, placeOf(view, at.target.clip));
    },
  };
}

/** ⌘X: 消すノートを、送るときの姿で持つ。押したときにも持つのは、答えを待つあいだに貼ることがあるため。 */
export function cutNotes(context: Context): readonly Action[] {
  const { view, clipboard } = context.state;
  const alone = onNotes(context, ({ target, notes }) => removeCommand(target, notes));
  if (view === null || clipboard === undefined || alone === null) return [];
  const take = (project: Project) => {
    const at = acting(project, context);
    if (at !== null) clipboard.take(copiedFrom(at.notes), placeOf(view, at.target.clip));
  };
  return [
    {
      alone,
      asked: () => {
        take(view.project);
      },
      sent: take,
    },
  ];
}

const openOf = ({ state: { view, selected } }: Context) => view && openContent(view.project, selected);

/** ⌘D: ノートを、その広がりのすぐ後ろに複製する。続けて押すと、その後ろへ増える。 */
export function duplicateNotes(context: Context): readonly Action[] {
  const open = openOf(context);
  const intent = onNotes(context, ({ target, notes }) =>
    copyCommand(target, notes, { beats: spanOf(notes), pitch: 0 }),
  );
  return open === null || intent === null ? [] : [addingNotes(context.focus, open.clip.id, intent)];
}

/** ⌘V: 持っているノートを、開いているクリップに貼る。写したクリップなら、そのすぐ後ろ、別のクリップなら、同じ拍。続けて貼ると、その後ろ。 */
export function pasteNotes(context: Context): readonly Action[] {
  const { view, clipboard } = context.state;
  const open = openOf(context);
  if (view === null || clipboard === undefined || open === null) return [];
  const { track, clip } = open;
  const place = placeOf(view, clip.id);
  if (!isNoteClip(clip) || clipboard.next(place, clip.id, view.project) === null) return [];
  const made = createComing(clip.id);
  const paste: Intent = (project) => {
    const notes = clipboard.next(place, clip.id, project);
    return notes && pasteCommand({ track: track.id, clip: clip.id }, notes);
  };
  return [
    {
      ...addingNotes(context.focus, clip.id, paste, made),
      sent: (project, command) => {
        clipboard.pasted(place, clip.id, project, made);
        made.sent(project, command);
      },
    },
  ];
}
