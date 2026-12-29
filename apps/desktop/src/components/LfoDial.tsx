import { useLfoDial } from "../hooks/useLfoDial";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { dialFill, leastOf, partText, type LfoPart } from "../logic/lfo";
import { percentEdit } from "../logic/percent";
import { EditInput } from "./TextFields";

interface Props {
  at: LfoPart;
  /** 読み上げの名前。 */
  label: string;
  caption: string;
  value: number;
  /** いま動かしても聞こえない理由。 */
  idle?: string | null;
  run: (action: Action) => void;
}

/** LFO の始まりか量のつまみ。量は、まん中が 0。ほかのつまみと同じく、左右にドラッグ、矢印、Enter で打ち込む。 */
export function LfoDial({ at, label, caption, value, idle = null, run }: Props) {
  const hand = useLfoDial(at, value, run);
  const { root, value: shown, dragging, press, handlers, edit, typing, target } = hand;
  if (typing.open)
    return (
      <div className="dial typing">
        <span className="dial-name">{caption}</span>
        <EditInput
          className="dial-input"
          label={`${label} の新しい値 (%)`}
          text={percentEdit(shown)}
          onCancel={typing.cancel}
          onLeave={typing.leave}
          onCommit={typing.commit}
        />
      </div>
    );
  const text = partText(at, shown);
  const why = idle === null ? "" : `。${idle}`;
  return (
    <div
      ref={root}
      className={`dial${dragging ? " dragging" : ""}${idle === null ? "" : " idle"}`}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、⇧ の細かい動きと、まん中からの塗りを持てない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={leastOf(at) * 100}
      aria-valuemax={100}
      aria-valuenow={Number(percentEdit(shown))}
      aria-valuetext={`${text}${why}`}
      title={`${label}: ${text}${why} — ドラッグ (⇧ で細かく)、ダブルクリックか Enter で入力`}
      onPointerDown={press}
      onDoubleClick={edit}
      {...handlers}
      {...keyArea("lfo")}
      {...target}
    >
      <span className="dial-fill" style={dialFill(at, shown)} />
      <span className="dial-name">{caption}</span>
      <span className="dial-value">{text}</span>
    </div>
  );
}
