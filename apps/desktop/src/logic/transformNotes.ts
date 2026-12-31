// 選んでいるノートの形を変える操作: キーと、ピアノロールの Quant… の欄のボタン。DOM に依存しない。
import type { NoteTransform } from "../types";
import type { Action, Intent } from "./action";
import { contentOf, notesOf } from "./clips";
import type { Context } from "./keyPress";
import { actingOn, chosenIn, type NoteChoice } from "./noteChoice";
import { onNotes } from "./noteKeys";
import type { ClipTarget } from "./rollDrag";
import { transformCommand } from "./transform";

/** キーから: 選んでいるノートか、選んでいなければフォーカスのあるノートの形を変える。 */
export const transformNotes =
  (how: NoteTransform) =>
  (context: Context): readonly Action[] => {
    const intent = onNotes(context, ({ target, notes }) => transformCommand(target, notes, how));
    return intent ? [intent] : [];
  };

/** ボタンから: 選んでいるノート `choice` の形を変える。 */
export const transformChosen =
  (target: ClipTarget, choice: NoteChoice, how: NoteTransform): Intent =>
  (project) => {
    const content = contentOf(project, target.clip);
    const notes = content === null ? [] : chosenIn(notesOf(content), actingOn(choice, project));
    return notes.length === 0 ? null : transformCommand(target, notes, how);
  };
