// コマンドが断られた理由 (Rust の `CommandError`) の、画面での文。何が悪いかと、直し方。Rust に理由が増えると、ここに文を足すまで型が通らない。
import { LIMITS } from "../../parameters";
import type { CommandError, Project, Refusal, Supply, TrackRole } from "../../types";
import { MIX_NAMES } from "../laneValues";
import { appText } from "./app";
import { innerText, isInner, type InnerReason } from "./inner";
import { missingText, type MissingReason } from "./missing";
import { namesIn, type Names } from "./names";
import { valueText } from "./value";
import { clipParamText, mixText } from "./values";

const SUPPLIES: Readonly<Record<Supply, string>> = {
  ids: " ID ",
  revisions: "版の番号",
  history_positions: "履歴の番号",
};
const ROLES: Readonly<Record<TrackRole, string>> = {
  track: "トラック",
  audio: "オーディオトラック",
  return: "リターン",
  group: "グループ",
};

const isMissing = (why: CommandError): why is MissingReason => why.name.startsWith("no_such_");

type TrackReason = Extract<
  CommandError,
  {
    name:
      | "no_clips"
      | "no_empty_slot_below"
      | "no_instrument"
      | "needs_audio_track"
      | "needs_instrument_track"
      | "nothing_to_monitor"
      | "too_many_launches";
  }
>;
const TRACK_REASONS: Readonly<Record<TrackReason["name"], true>> = {
  no_clips: true,
  no_empty_slot_below: true,
  no_instrument: true,
  needs_audio_track: true,
  needs_instrument_track: true,
  nothing_to_monitor: true,
  too_many_launches: true,
};
const isOfTrack = (why: CommandError): why is TrackReason => Object.hasOwn(TRACK_REASONS, why.name);

/** トラックの種類や空きで、できないこと。 */
function trackText(why: TrackReason, names: Names): string {
  switch (why.name) {
    case "no_clips":
      return `${names.track(why.of.track)}は${ROLES[why.of.role]}です。クリップも音源もなく、録音もできません`;
    case "no_instrument":
      return `${names.track(why.of.track)}はオーディオトラックなので、音源がありません`;
    case "needs_instrument_track":
      return `${names.track(why.of.track)}はオーディオトラックです。ノートのクリップは、音源のあるトラックに置いてください`;
    case "needs_audio_track":
      return `${names.track(why.of.track)}はノートを鳴らすトラックです。オーディオクリップは、オーディオトラックに置いてください`;
    case "nothing_to_monitor":
      return `${names.track(why.of.track)}はノートを鳴らすトラックです。入力を聞けるのは、オーディオトラックだけです`;
    case "no_empty_slot_below":
      return `${names.track(why.of.track)}の、そのシーンより下に、空のスロットがありません。先にシーンを足してください`;
    case "too_many_launches":
      return `${names.trackId(why.of.track)}の起動と停止が、音声エンジンの受け取りを ${why.of.limit} 個待っています。少し待って、もう 1 度押してください`;
    default:
      return why satisfies never;
  }
}

type OwnReason = Exclude<CommandError, InnerReason | MissingReason | TrackReason>;

function ownText(why: OwnReason, names: Names): string {
  switch (why.name) {
    case "in_the_song":
      return "曲に置いたクリップは、起動もスロットへの移動もできません。スロットのクリップを選んでください";
    case "no_placements_named":
      return "配置が選ばれていません。1 つ以上選んでください";
    case "empty_song":
      return "曲に何も置いていないので、直すものがありません";
    case "placement_named_twice":
      return "同じ配置を 2 度選んでいます";
    case "not_in_the_song":
      return "その配置は、もう曲にありません";
    case "too_many_parts":
      return `ノートと、エンベロープの点と、ワープのマーカーは、プロジェクト全体で ${LIMITS.parts} 個までです (この操作のあとは ${why.of.found} 個)`;
    case "no_notes_named":
      return "ノートが選ばれていません。1 つ以上選んでください";
    case "nothing_to_edit":
      return "このクリップにはノートがないので、直すものがありません";
    case "note_named_twice":
      return "同じノートを 2 度選んでいます";
    case "empty_slot":
      return `${names.slot(why.of.track, why.of.scene)}は空です`;
    case "asset_in_use":
      return `その音は、${names.place(why.of.by)}で使っています。先に、そちらを外してください`;
    case "sound_leaving":
      return `「${why.of.name}」のファイルは、どこからも使われていなかったので、いま片付けているところです。少し待って、もう一度試してください`;
    case "invalid_mix":
      return mixText(MIX_NAMES[why.of.param], why.of.param, why.of.found);
    case "slot_taken":
      return "そのスロットには、もうクリップがあります。先に消すか、空のスロットを選んでください";
    case "not_a_note_clip":
      return "オーディオクリップなので、ノートはありません";
    case "not_an_audio_clip":
      return "ノートのクリップなので、変える音がありません";
    case "invalid_clip_param":
      return clipParamText(why.of.param, why.of.found);
    case "invalid_value":
      return valueText(why.of, names);
    case "stale_revision":
      return "画面の外で変更されていたので、実行していません";
    case "exhausted":
      return `このプロジェクトでは、新しい${SUPPLIES[why.of]}を、もう作れません`;
    case "in_batch":
      return `まとめて実行した ${why.of.position} 番目: ${commandText(why.of.source, names)}。何も変えていません`;
    case "not_an_edit":
      return "まとめて実行できるのは編集だけです。Undo・Redo と再生は入れられません";
    case "empty_batch":
      return "まとめて実行するものがありません";
    case "gesture_needs_edit":
      return "Undo・Redo と再生は、続けた操作としてまとめられません";
    case "broken_history":
      return "履歴がプロジェクトと合わないので、実行できません";
    case "nothing_to_undo":
      return "取り消すものがありません";
    case "nothing_to_redo":
      return "やり直すものがありません";
    default:
      return why satisfies never;
  }
}

function commandText(why: CommandError, names: Names): string {
  if (isInner(why)) return innerText(why, names);
  if (isMissing(why)) return missingText(why, names);
  return isOfTrack(why) ? trackText(why, names) : ownText(why, names);
}

/** 理由 `why` の文。名前は、いま画面にある `project` のもの。 */
export const reasonText = (why: CommandError, project: Project): string => commandText(why, namesIn(project));

/** 断りと、理由がデータで付いていれば、その文 (`said`)。`message` (英語) は、そのまま残る。 */
export type Refused = Refusal & { said?: string };

/** 断り `refusal` に、画面の文を付ける。`project` は、いま画面にあるもの。 */
export function explained(refusal: Refusal, project?: Project): Refused {
  if (refusal.app !== undefined) return { ...refusal, said: appText(refusal.app) };
  return refusal.why === undefined || project === undefined
    ? refusal
    : { ...refusal, said: reasonText(refusal.why, project) };
}
