import { currentNotice } from "../logic/protection";
import type { SessionState } from "../logic/report";
import { refusalNote } from "../logic/writing";

interface Props {
  status: Pick<SessionState, "view" | "told">;
}

/** 下の帯に、そのあいだずっと出す断り: 保存していない編集が書き留められていない、つまみの動きを線に書かなかった。なければ、何も出さない。 */
export function Notices({ status }: Props) {
  const notes = [currentNotice(status), status.view && refusalNote(status.view)];
  return notes.map(
    (note) =>
      note !== null && (
        <span key={note} className="guard fit error" title={note}>
          {note}
        </span>
      ),
  );
}
