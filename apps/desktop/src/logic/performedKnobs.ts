// 演奏のあいだのつまみの動き: いくつ書いたかと、書けなかった値の名前と、わけと、どうすればよいか。React にも Tauri にも依存しない。
import type { KnobLeftOut, KnobLeftOutReason, Project, SongRecorded } from "../types";
import { lineText } from "./aftermath";
import { findHost } from "./host";

/** 1 つのわけに並べる名前の数。残りは、いくつあるかだけを言う (すべての名前は、CLI の答えにある)。 */
const SHOWN = 4;

/** 名前のあとに続ける、わけと、どうすればよいか。 */
const WHY: Readonly<Record<KnobLeftOutReason, string>> = {
  clip_line:
    "は、鳴ったクリップが自分の線を持つところには書いていません。クリップに書くには、WRITE を入れて、もう 1 度演奏します",
  not_automatable: "は、時間で動かせないので、書いていません",
  too_many_lines: "は、トラックの線が上限の数だけあるので、書いていません。要らない線を消して、もう 1 度演奏します",
  too_many_points: "は、線の点が上限に届いたので、入らなかった動きがあります",
  document_full: "は、曲全体のノートと点が上限の数に届くので、書いていません",
  gone: "は、トラックかデバイスがもう無いので、書いていません",
  outside_punch: "は、パンチの範囲の外では、触る前の値のままです。曲を鳴らすと、つまみはそこへ戻ります",
};

/** 「Lead · Filter Cutoff」。もう無いトラックの名前は、引けない。 */
function nameOf(project: Project, { track, target }: KnobLeftOut): string {
  const value = lineText(project, target);
  const own = findHost(project, track);
  return own === undefined ? `「${value}」` : `「${own.name} · ${value}」`;
}

/** 書けなかった値を、わけごとに 1 文ずつ。 */
export function leftOutNotes(project: Project, { knobs_left_out: left = [] }: SongRecorded): readonly string[] {
  return [...new Set(left.map(({ reason }) => reason))].map((reason) => {
    const names = left.filter((own) => own.reason === reason).map((own) => nameOf(project, own));
    const rest = names.length > SHOWN ? `、ほか ${names.length - SHOWN} つ` : "";
    return `${names.slice(0, SHOWN).join("")}${rest}${WHY[reason]}`;
  });
}

/** 書けなかった値があるか。パンチの外が触る前の値のままなのは、頼んだとおりのこと。 */
export const isTroubling = ({ knobs_left_out: left = [] }: Pick<SongRecorded, "knobs_left_out">): boolean =>
  left.some(({ reason }) => reason !== "outside_punch");

/** 数に添える、書いた (書くことになる) 値の数。なければ、何も言わない。 */
export const knobsText = (knobs: number): string => (knobs === 0 ? "" : ` · つまみ ${knobs} つ`);
