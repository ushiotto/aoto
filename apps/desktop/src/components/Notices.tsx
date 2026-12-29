import { aftermathText } from "../logic/aftermath";
import { currentNotice } from "../logic/protection";
import type { SessionState } from "../logic/report";
import { refusalNote } from "../logic/writing";

interface Props {
  status: Pick<SessionState, "view" | "told">;
}

/**
 * 下の帯に、そのあいだずっと出す断り: 保存していない編集が書き留められていない、つまみの動きを線に書かなかった。その横に、いちばん新しい編集で
 * 外れたもの・消えたもの・もとに残したもの (次の編集で消える)。なければ、何も出さない。
 */
export function Notices({ status }: Props) {
  const notes = [currentNotice(status), status.view && refusalNote(status.view)];
  const after = status.view && aftermathText(status.view);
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
