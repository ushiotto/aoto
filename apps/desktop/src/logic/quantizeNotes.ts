// 選んでいるノートを格子にそろえる操作: ⌘U と、欄のボタン。DOM に依存しない。
import type { Action, Intent } from "./action";
import { contentOf, notesOf } from "./clips";
import type { Context } from "./keyPress";
import { actingOn, chosenIn, type NoteChoice } from "./noteChoice";
import { onNotes } from "./noteKeys";
import { quantizeCommand, type Quantizing } from "./quantize";
import type { ClipTarget } from "./rollDrag";

/** ⌘U: ノートを、いまのそろえ方で格子に寄せる。 */
export function quantizeNotes(context: Context): readonly Action[] {
  const { quantizing } = context.focus;
  const intent = quantizing && onNotes(context, ({ target, notes }) => quantizeCommand(target, notes, quantizing));
  return intent ? [intent] : [];
}

/** ボタンから: 選んでいるノート `choice` をそろえる。 */
export const quantizeChosen =
  (target: ClipTarget, choice: NoteChoice, quantizing: Quantizing): Intent =>
  (project) => {
    const content = contentOf(project, target.clip);
    const notes = content === null ? [] : chosenIn(notesOf(content), actingOn(choice, project));
    return notes.length === 0 ? null : quantizeCommand(target, notes, quantizing);
  };
