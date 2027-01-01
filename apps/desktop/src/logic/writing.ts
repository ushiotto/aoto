// つまみの動きを、エンベロープに書くところの、画面の文。React にも時計にも依存しない。
import type { Project, TrackId, View, WriteRefusal } from "../types";
import type { ScreenCommand } from "./action";
import { macroText } from "./macros";
import { macroWrittenText } from "./macrosWritten";
import { isWriting } from "./touch";

/** 書く・書かないを切り替える。 */
export const armWriting = (armed: boolean): ScreenCommand => ({ type: "envelope_arm", armed });

const REASONS: Readonly<Record<WriteRefusal["reason"], string>> = {
  stopped: "曲が止まっています",
  no_clip: "このトラックでは、起動したクリップが鳴っていません",
  not_automatable: "時間で動かせない値です",
  master: "マスターの値は、クリップに書けません",
  too_many_envelopes: "このクリップのエンベロープが、上限の数だけあります",
  too_many_points: "点が上限に届いたので、そこまでを書きました",
  document_full: "曲全体のノートと点が、上限の数に届きます",
  gone: "書く前に、クリップかつまみがなくなりました",
  late: "動かしたときのクリップは、もう終わっていました",
};

/** 先の名前の、パラメータのところ。 */
function paramOf(project: Project, target: NonNullable<WriteRefusal["target"]>): string {
  if (target.type === "macro") return macroText(project, target.macro);
  return target.type === "send_level" ? "Send" : target.param;
}

const trackName = (project: Project, id: TrackId): string | undefined =>
  project.tracks.find((track) => track.id === id)?.name;

/** 書かなかった (途中までしか書かなかった) 理由。いちばん新しいもの。なければ null。 */
export function refusalNote({ project, playhead }: Pick<View, "project" | "playhead">): string | null {
  const all = playhead.writing?.refused ?? [];
  const refused = all.at(-1);
  if (refused === undefined) return null;
  const where = refused.track === null ? undefined : trackName(project, refused.track);
  const what = refused.target === null ? undefined : paramOf(project, refused.target);
  const names = [where, what].filter((name) => name !== undefined).join(" ");
  const others = all.length > 1 ? ` (ほかに ${all.length - 1} つ)` : "";
  return `線に書いていません${names === "" ? "" : ` (${names})`}: ${REASONS[refused.reason]}${others}`;
}

/** 書くボタンに添える文。 */
export function writingTitle(view: Pick<View, "project" | "playhead" | "song_recording">): string {
  const hands = view.playhead.writing?.hands.length ?? 0;
  if (hands > 0) return `${hands} つのつまみの動きを、エンベロープに書いています`;
  const note = refusalNote(view);
  if (note !== null) return note;
  const written = view.playhead.writing?.macros?.at(-1);
  if (written !== undefined) return macroWrittenText(view.project, written);
  if (view.song_recording !== undefined) {
    return isWriting(view)
      ? "演奏のつまみの動きを、起動したクリップが鳴っていればクリップに、ほかは曲の線に書く (いまは入)"
      : "演奏のつまみの動きを、どれも曲の線に書く (いまは切。入なら、起動したクリップが鳴っているところは、クリップに)";
  }
  return isWriting(view)
    ? "つまみの動きを、鳴っているクリップのエンベロープに書く (いまは入)"
    : "つまみの動きを、鳴っているクリップのエンベロープに書く (いまは切)";
}
