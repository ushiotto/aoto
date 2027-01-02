import type { RefObject } from "react";
import { useDriven } from "../hooks/useDriven";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { useShownValue } from "../hooks/useShownValue";
import type { Turning } from "../hooks/useTurn";
import type { KnobParam } from "../logic/chain";
import { keyParams } from "../logic/keyFocus";
import { mappable, type ScreenTarget } from "../logic/mapTargets";
import { exact, fillOf, markOn, showParam, showRunning, spokenRange } from "../logic/paramValue";
import { SwingMark } from "./SwingMark";

/** つまみ 1 つが見せるもの。 */
export interface Shown {
  /** 動かす値と、つまみに出す短い名前。 */
  param: KnobParam;
  caption: string;
  value: number;
  turning: Turning;
  /** 読み上げの名前 (どのトラックの、どのデバイスの、何か。どこへのセンドか)。 */
  label: string;
  /** 割り当ての先としての名前。MIDI で動かせない値 (オーディオクリップ) には、ない。 */
  map?: ScreenTarget | undefined;
  /** 回す先が、つまみの位置からずれていれば、そのこと (値の頭に「≠」を出し、文は、ツールチップと読み上げに足す)。 */
  drift?: string | undefined;
}
interface Props extends Shown {
  ref: RefObject<HTMLDivElement | null>;
  /** 打ち込みはじめる。`from` は、いま見せている値。 */
  edit: (from: number) => void;
  reset: () => void;
}

/** 端から端までドラッグする長さ (px)。欄の幅によらない。 */
const TRAVEL = 200;

/** 数の値のつまみの、打ち込んでいないときの姿。 */
export function Knob({ ref, param, caption, value, label, map, drift = "", turning, edit, reset }: Props) {
  const driven = useDriven(map);
  const held = turning.holding.includes(param);
  const now = useShownValue(map, { value, byHand: held || driven.overridden });
  const type = () => {
    edit(now.shown);
  };
  const target = useKeyTarget({ edit: type });
  const running = now.stored === null ? null : showRunning(param, now.shown);
  // LFO の揺れのまん中。線が動かしていて、鳴っている値がまだ届いていなければ、分からない。
  const unheard = driven.swing?.lined === true && !held && now.stored === null;
  const base = unheard ? null : now.shown;
  const number = running?.text ?? showParam(param, value).text;
  const said = showParam(param, now.said).full;
  const stored =
    now.stored === null
      ? ""
      : `。□ は、しまってある値 (${showParam(param, now.stored).full})。線がなくなると、この値に戻ります`;
  const { min, max } = spokenRange(param);
  const say = (text: string) => `${driven.say(drift === "" ? text : `${text}。${drift}`)}${stored}`;
  return (
    <div
      ref={ref}
      className={`dial${held ? " dragging" : ""}${driven.pickable}`}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、⇧ の細かい動きと、対数の目盛りと、オフの位置を持てない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={exact(now.said)}
      aria-valuetext={say(said)}
      title={say(`${label}: ${said} — ドラッグ (⇧ で細かく)、ダブルクリックで入力、⌥ クリックで既定値`)}
      onPointerDown={(e) => {
        if (e.altKey) reset();
        else turning.begin(e, [param], (at) => [at.clientX / TRAVEL]);
      }}
      onDoubleClick={(e) => {
        if (!e.altKey) type();
      }}
      {...turning.handlers}
      {...mappable(map)}
      {...keyParams(param)}
      {...target}
      {...now.focus}
    >
      <span className="dial-fill" style={{ width: fillOf(param, now.shown) }} />
      {now.stored !== null && <span className="stored-mark" style={{ left: markOn(param, now.stored) }} />}
      {driven.swing && <SwingMark swing={driven.swing} base={base} />}
      <span className="dial-name">
        {caption}
        {driven.macro !== undefined && <span className="macro-mark">{driven.macro}</span>}
      </span>
      <span className={driven.classOf("dial-value")} {...(running && { style: { minWidth: `${running.width}ch` } })}>
        {drift === "" ? number : `≠ ${number}`}
      </span>
    </div>
  );
}
