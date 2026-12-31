// 弾いた音をノートに録る: 始められるか、進みと結果を言う言葉。React にも Tauri にも依存しない。
//
// いつ始まり、どこに置いたかを決めるのは、アプリ (crates/aoto-app/src/note_recording.rs)。画面は、届いたものを出すだけ。
import type { NoteRecorded, NoteRecording, QuantizeGrid, View } from "../types";
import { GRIDS } from "./quantize";
import { awaited, ENDS, placeOf, type BarText } from "./recordingText";
import { reasonText } from "./refusals/command";
import type { Slot } from "./slots";

/** 録りながら、始まりを寄せる格子。`none` なら、弾いたまま。 */
export type NoteGrid = QuantizeGrid | "none";
export const NOTE_GRIDS: readonly NoteGrid[] = ["none", ...GRIDS];
export const NOTE_GRID_LABELS: Readonly<Partial<Record<NoteGrid, string>>> = { none: "弾いたまま" };
export const gridOf = (grid: NoteGrid): QuantizeGrid | undefined => (grid === "none" ? undefined : grid);

/** 弾いた音が入るスロットか。録っている文書が、いまの文書でなければ、どこにも入らない。 */
export const isNotedInto = ({ note_recording: live, document }: View, at: Slot): boolean =>
  live?.document === document && live.track === at.track && live.scene === at.scene;

/** 弾いた音を録り始められない理由。始めてよければ null。 */
export function whyNotNoting({ note_recording: live, song_recording: performing }: View): string | null {
  if (live !== undefined) return "もうノートを録っています。先に終えてください";
  return performing === undefined
    ? null
    : "演奏を曲に録っているあいだは、ノートを録れません。先に「曲に録る」を終えてください";
}

/** 録り始まるのを待っているときに、何を待っているか。重ねるなら、そのクリップが鳴るのを待つ。 */
const awaitedHere = (live: NoteRecording, view: View): string =>
  live.over && view.runtime.transport.playing ? "クリップを起動すると録りはじめます" : awaited(view);

function liveText(live: NoteRecording, view: View): Pick<BarText, "title" | "detail"> {
  const place = `${placeOf(live, view)}${live.over ? " に重ねる" : ""}`;
  const count = `${live.notes} 音`;
  if (live.stopping) return { title: "ノートを録り終えます", detail: `${place} · ${count} · 次の境界まで録ります` };
  return live.begun
    ? { title: "ノートを録音中", detail: `${place} · ${count}` }
    : { title: "ノートの録音待ち", detail: `${place} · ${awaitedHere(live, view)}` };
}

/** 人が、そうなると分かっていてした終わり方: 注意の色にはしない。 */
const WANTED: ReadonlySet<NoteRecorded["end"]> = new Set<NoteRecorded["end"]>([
  "asked",
  "transport_stopped",
  "punched_out",
]);

const isLost = ({ end }: NoteRecorded) => end === "document_replaced" || end === "quit";

function titleOf(result: NoteRecorded): string {
  if (result.problem !== undefined) return "弾いた音を、クリップに置けませんでした";
  if (result.scene !== null) return `ノートを録りました (${result.notes} 個)`;
  if (result.left_out === 0) return "何も弾いていないので、何も置いていません";
  return isLost(result) ? "弾いた音は、クリップに置かずに捨てました" : "クリップに入る音がありませんでした";
}

/** 入れなかったもの。捨てたときは、見出しがそう言うので、数だけを言う。 */
function leftOutText(result: NoteRecorded): string | null {
  const { left_out: left, problem } = result;
  if (left === 0) return null;
  return problem !== undefined || isLost(result)
    ? `弾いたのは ${left} 音です`
    : `${left} 音は、録る範囲の外か、上限を超えるので、入れていません`;
}

function placedText({ scene, as_asked: asked, new_scene: added }: NoteRecorded, name: string): string | null {
  if (scene === null) return null;
  const place = `${name} › シーン ${scene}`;
  if (asked) return place;
  return `頼んだところが埋まったか、なくなったので、${added ? "シーンを足して、" : ""}${place} に置きました`;
}

/** 録ったもの (ノートか演奏) を、文書に入れられなかった理由。データがあれば画面の文、なければアプリの文。 */
export const unplacedText = (
  { problem, why }: Pick<NoteRecorded, "problem" | "why">,
  { project }: Pick<View, "project">,
) => (why === undefined ? (problem ?? null) : reasonText(why, project));

function resultText(result: NoteRecorded, view: View): Omit<BarText, "label"> {
  const { lost, bent, end, scene } = result;
  const track = view.project.tracks.find(({ id }) => id === result.track);
  const unplaced = unplacedText(result, view);
  const notes = [
    unplaced === null ? null : `理由: ${unplaced}`,
    placedText(result, track?.name ?? "もう無いトラック"),
    ENDS[end],
    leftOutText(result),
    lost > 0 ? `鍵の動きが多すぎて、${lost} 回は、音にもノートにもなりませんでした` : null,
    bent ? "ベンドは、ノートに入りません" : null,
  ].filter((note) => note !== null);
  const whole = result.left_out === 0 && lost === 0 && !bent && result.as_asked && WANTED.has(end);
  const troubled = unplaced !== null || !whole || (scene === null && result.left_out > 0);
  return { title: titleOf(result), detail: notes.join(" · "), look: troubled ? "troubled" : "done" };
}

/**
 * ノートの録音の帯に出す文。進んでいれば、その進み。終わったら、片づけるまで、結果。前の文書に置いた結果は、別の文書では言わない
 * (置かずに捨てたことは、言う)。
 */
export function notingText(view: View, putAway: readonly string[]): BarText | null {
  const { note_recording: live, note_recorded: result, document } = view;
  if (live !== undefined) return { label: "ノートの録音", ...liveText(live, view), look: "live" };
  if (result === undefined || putAway.includes(result.take)) return null;
  const away = result.document !== document;
  if (away && (!isLost(result) || result.left_out === 0)) return null;
  return { label: "ノートの録音の結果", ...resultText(result, view) };
}
