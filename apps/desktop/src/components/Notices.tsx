import { aftermathText } from "../logic/aftermath";
import { isLatest, type BounceEnd } from "../logic/bounceReport";
import { currentNotice } from "../logic/protection";
import { reopeningNote } from "../logic/reopening";
import type { SessionState } from "../logic/report";
import { refusalNote } from "../logic/writing";

interface Props {
  status: Pick<SessionState, "view" | "told">;
  /** 帯に出ている、バウンスの結果。いちばん新しい編集がそれなら、外れたものは、その帯が言う: 2 か所では言わない。 */
  bounced: BounceEnd | null;
}

/**
 * 下の帯に、そのあいだずっと出す断り: 保存していない編集が書き留められていない、前回のプロジェクトを開き直せなかった、つまみの動きを線に書かなかった。その横に、いちばん新しい編集で
 * 外れたもの・消えたもの・もとに残したもの (次の編集で消える)。なければ、何も出さない。
 */
export function Notices({ status, bounced }: Props) {
  const notes = [currentNotice(status), ...(status.view ? [reopeningNote(status.view), refusalNote(status.view)] : [])];
  const after = status.view && !isLatest(bounced, status.view) ? aftermathText(status.view) : null;
  return (
    <>
      {notes.map(
        (note) =>
          note !== null && (
            <span key={note} className="guard fit error" title={note}>
              {note}
            </span>
          ),
      )}
      {after !== null && (
        <output className="guard fit aftermath" title={after}>
          {after}
        </output>
      )}
    </>
  );
}
