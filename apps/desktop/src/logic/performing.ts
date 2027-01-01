// 演奏を曲に録る: 送る依頼と、進み・結果を言う言葉。React にも Tauri にも依存しない。
import type { SongRecorded, SongRecording, View } from "../types";
import { unplacedText } from "./noting";
import { besideNotes } from "./macrosWritten";
import { isTroubling, knobsText, leftOutNotes } from "./performedKnobs";
import { barAt } from "./performProgress";
import type { BarText } from "./recordingText";
import { ENDS } from "./recordingText";
import type { PerformRequest } from "./request";
import { meterOf } from "./timed";

/** 録り始める依頼。前提は文書だけ: 続けて編集していても、録り始められる。 */
export const performRequest = ({ document }: Pick<View, "document">): PerformRequest => ({
  op: "song_record_start",
  expected_document: document,
});

/** 見ていた演奏 `turn` を、終えて並べる依頼。もう終わって別の演奏を録っていたら、アプリが断る。 */
export const layRequest = ({ document }: Pick<View, "document">, { turn }: SongRecording): PerformRequest => ({
  op: "song_record_stop",
  turn,
  expected_document: document,
});

/** 見ていた演奏 `turn` を、捨てる依頼。断られるときは、{@link layRequest} と同じ。 */
export const dropRequest = ({ document }: Pick<View, "document">, { turn }: SongRecording): PerformRequest => ({
  op: "song_record_cancel",
  turn,
  expected_document: document,
});

/** 録り始められない理由。録り始めてよければ null。 */
export function whyNotPerforming({
  recording,
  note_recording: noting,
}: Pick<View, "recording" | "note_recording">): string | null {
  if (recording !== undefined) return "入力を録音しているあいだは、曲に録れません。先に録音を終えてください";
  return noting === undefined ? null : "ノートを録っているあいだは、曲に録れません。先に録音を終えてください";
}

function titleOf({ from, placed, knobs, changed, problem, end }: SongRecorded): string {
  if (problem !== undefined) return "演奏を曲に並べられませんでした";
  if (end === "document_replaced" || end === "quit") return "演奏は、曲に並べずに捨てました";
  if (from === null) return "演奏を録りませんでした";
  if (!changed) return "曲は変わっていません";
  if (placed > 0) return `演奏を曲に並べました (${placed} 個${knobsText(knobs)})`;
  return knobs > 0 ? `つまみの動きを曲に書きました (${knobs} つ)` : "曲の、止めていたところを空けました";
}

/** 人が、そうなると分かっていてした終わり方: 注意の色にはしない。 */
const WANTED: ReadonlySet<SongRecorded["end"]> = new Set<SongRecorded["end"]>([
  "asked",
  "transport_stopped",
  "punched_out",
]);

/** 終わり方。言うまでもなければ null。 */
function endOf({ end, changed }: SongRecorded): string | null {
  if (end !== "punched_out") return ENDS[end];
  return changed ? "パンチの範囲が終わったので、そこまでを録りました" : "パンチの範囲の中では、何も演奏していません";
}

/** 結果を片づけたと覚えておく名前。テイクの名前とは、かぶらない。 */
export const resultName = ({ turn }: SongRecorded) => `performance ${turn}`;

/**
 * 終わった演奏の結果。録っているあいだと、片づけたあとと、待っているあいだに自分でやめたときは null。前の文書に並べた結果も、
 * 別の文書では言わない (並べずに替わったことは、言う)。
 */
export function performedText(view: View, putAway: readonly string[]): BarText | null {
  const { song_recorded: result, song_recording: live, document, project } = view;
  if (result === undefined || live !== undefined || putAway.includes(resultName(result))) return null;
  if (result.from === null && result.end === "asked") return null;
  if (result.document !== document && result.end !== "document_replaced") return null;
  const { from, to, from_copies: copies, left_out: left, end, changed } = result;
  const unlaid = unplacedText(result, view);
  const meter = meterOf(project);
  const leftOut = leftOutNotes(project, result);
  const notes = [
    unlaid === null ? null : `理由: ${unlaid}`,
    endOf(result),
    from === null || to === null
      ? null
      : `小節 ${barAt(from, meter)} で録りはじめ、小節 ${barAt(to, meter)} で終わりました`,
    copies > 0 ? `${copies} 個は、録っているあいだに消えたので、鳴ったときの写しから置きました` : null,
    left > 0 ? `${left} 個は、短すぎるか、トラックか音がもう無いので、置いていません` : null,
    ...besideNotes(project, result.macros),
    ...leftOut,
  ].filter((note) => note !== null);
  const troubled = !changed || left > 0 || isTroubling(result) || !WANTED.has(end);
  return {
    label: "演奏の結果",
    title: titleOf(result),
    detail: notes.join(" · "),
    look: troubled ? "troubled" : "done",
  };
}

/** いま Undo すると、この演奏が戻るか (あとで何か編集していたら、戻るのはその編集)。 */
export const isUndoable = ({ song_recorded: result, revision, document }: View): boolean =>
  result?.changed === true && result.document === document && result.revision === revision;
