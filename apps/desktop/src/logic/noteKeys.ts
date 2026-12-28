// ピアノロールのキーが出す操作 (src/logic/keymapNotes.ts の表から)。効くのは、選んでいるノート。フォーカスのあるノートを選んでいなければ、それ 1 つ。
import type { Note, Project } from "../types";
import type { Action, Intent, IntentCommand } from "./action";
import { notesOf } from "./clips";
import type { Context } from "./keyPress";
import { type NoteChoice, chosenIn, isChosen } from "./noteChoice";
import { type ClipTarget, moveCommand, removeCommand } from "./rollDrag";
import { shifted, STEP_BEATS, type Shift } from "./rollMath";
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
  const choice = actingChoice(context);
  const notes =
    choice === null
      ? notesOf(clip).filter(({ id }) => id === context.focus.note)
      : chosenIn(notesOf(clip), choice.clip === clip.id ? choice : null);
  return notes.length === 0
    ? null
    : { target: { track: track.id, clip: clip.id }, clipBeats: clip.length_beats, notes };
}

/** いまの中身から作る操作。効くノートが、押したときにもう無ければ、null。 */
function onNotes(context: Context, make: (at: Acting) => IntentCommand | null): Intent | null {
  const { view } = context.state;
  if (view === null || acting(view.project, context) === null) return null;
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
