// 演奏かノートを録っている途中で落ちた作業を取り戻したとき、録っていたものがどうなったかを言う言葉。React にも Tauri にも依存しない。
import type { RecoveredWork, View } from "../types";
import { unplacedText } from "./noting";
import { knobsText } from "./performedKnobs";

/** 取り戻した作業に、録っている途中の演奏があれば、その結果。なければ、何も言わない。 */
export function performanceNotes(
  { performance: own }: Pick<RecoveredWork, "performance">,
  view: Pick<View, "project">,
): readonly string[] {
  if (own === undefined) return [];
  const unlaid = unplacedText(own, view);
  if (unlaid !== null)
    return [`録っている途中だった演奏は、曲に並べられませんでした (${unlaid})。ほかの編集は、戻っています。`];
  const laid = `録っている途中だった演奏を、曲に並べました (${own.placed} 個${knobsText(own.knobs)})。落ちる直前の部分は、入っていません。演奏だけを、Undo で取り消せます。`;
  if (own.knobs_left_out === 0) return [laid];
  return [laid, `つまみ ${own.knobs_left_out} つの動きは、先がもう無いか、曲に入らないので、書いていません。`];
}

/** 取り戻した作業に、録っている途中のノートがあれば、その結果。なければ、何も言わない。 */
export function noteNotes(
  { notes: own }: Pick<RecoveredWork, "notes">,
  view: Pick<View, "project">,
): readonly string[] {
  if (own === undefined) return [];
  if (own.scene === null)
    return [
      `録っている途中だったノートは、クリップに置けませんでした (${unplacedText(own, view) ?? "置くところがありません"})。ほかの編集は、戻っています。`,
    ];
  return [
    `録っている途中だったノートを、シーン ${own.scene} のクリップに置きました (${own.notes} 個)。落ちる直前の部分は、入っていません。ノートだけを、Undo で取り消せます。`,
  ];
}
