// 演奏を曲に録る: 送る依頼と、進み・結果を言う言葉。React にも Tauri にも依存しない。
import type { SongRecorded, SongRecording, TimeSignature, View } from "../types";
import type { Delivery } from "./outbox";
import { knobsText, leftOutNotes } from "./performedKnobs";
import type { BarText } from "./recordingText";
import { ENDS } from "./recordingText";
import { whyNot } from "./refusal";
import type { PerformRequest } from "./request";
import { barOf } from "./songSight";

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

/** 拍 `beat` のある小節 (1 始まり)。 */
const barAt = (beat: number, signature: TimeSignature) => Math.floor(beat / barOf(signature)) + 1;

/** 録り始められない理由。録り始めてよければ null。 */
export const whyNotPerforming = ({ recording }: Pick<View, "recording">): string | null =>
  recording === undefined ? null : "入力を録音しているあいだは、曲に録れません。先に録音を終えてください";

/** 録っている演奏の進み。`clips` は、いま終えたら並ぶ数。つまみは、手が触った値の数。 */
export const progressText = ({ began, knobs }: SongRecording, clips: number, signature: TimeSignature): string =>
  began === undefined
    ? "再生すると録りはじめます"
    : `小節 ${barAt(began, signature)} から · ${clips} 個${knobsText(knobs)}`;

function titleOf({ from, placed, knobs, changed, problem, end }: SongRecorded): string {
  if (problem !== undefined) return "演奏を曲に並べられませんでした";
  if (end === "document_replaced" || end === "quit") return "演奏は、曲に並べずに捨てました";
  if (from === null) return "演奏を録りませんでした";
  if (!changed) return "曲は変わっていません";
  if (placed > 0) return `演奏を曲に並べました (${placed} 個${knobsText(knobs)})`;
  return knobs > 0 ? `つまみの動きを曲に書きました (${knobs} つ)` : "曲の、止めていたところを空けました";
}

/** 人が、そうなると分かっていてした終わり方: 注意の色にはしない。 */
const WANTED: ReadonlySet<SongRecorded["end"]> = new Set<SongRecorded["end"]>(["asked", "transport_stopped"]);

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
  const { from, to, from_copies: copies, left_out: left, problem, end, changed } = result;
  const { time_signature: signature } = project.transport;
  const leftOut = leftOutNotes(project, result);
  const notes = [
    problem === undefined ? null : `理由: ${problem}`,
    ENDS[end],
    from === null || to === null
      ? null
      : `小節 ${barAt(from, signature)} で録りはじめ、小節 ${barAt(to, signature)} で終わりました`,
    copies > 0 ? `${copies} 個は、録っているあいだに消えたので、鳴ったときの写しから置きました` : null,
    left > 0 ? `${left} 個は、短すぎるか、トラックか音がもう無いので、置いていません` : null,
    ...leftOut,
  ].filter((note) => note !== null);
  const troubled = !changed || left > 0 || leftOut.length > 0 || !WANTED.has(end);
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

/** 演奏を終えたあとの表示。`problem` は、並べられなかった・終えられなかった理由。 */
export interface Laid {
  view: View;
  problem: string | null;
}

const problemOf = ({ song_recorded: result }: View, turn: number): string | null =>
  result?.turn === turn && result.problem !== undefined ? `演奏を曲に並べられませんでした: ${result.problem}` : null;

/**
 * 文書を離れる (新規・開く・閉じる) 前に、録っている演奏を終えて、曲に並べる: 演奏したものは、押し間違いでは消えず、そのあとの保存に入る。
 * まだ録り始まっていなければ (再生を待っているだけなら)、何も送らない。
 */
export async function layFirst(
  view: View,
  send: (request: PerformRequest) => Promise<Delivery>,
  read: () => Promise<View | null>,
): Promise<Laid> {
  const { song_recording: live } = view;
  if (live?.began === undefined) return { view, problem: null };
  const delivery = await send(layRequest(view, live));
  if (delivery.sent && delivery.outcome.ok) {
    const { view: laid } = delivery.outcome;
    return { view: laid, problem: problemOf(laid, live.turn) };
  }
  // 頼むより先に、ひとりでに終わっていたかもしれない (曲が止まった、など)。
  const now = (await read()) ?? view;
  const goesOn = now.song_recording?.turn === live.turn;
  return { view: now, problem: goesOn ? `演奏を終えられませんでした: ${whyNot(delivery)}` : problemOf(now, live.turn) };
}
