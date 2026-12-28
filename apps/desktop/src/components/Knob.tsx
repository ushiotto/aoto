import type { RefObject } from "react";
import { useDriven } from "../hooks/useDriven";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Turning } from "../hooks/useTurn";
import type { KnobParam } from "../logic/chain";
import { keyParams } from "../logic/keyFocus";
import { mappable, type ScreenTarget } from "../logic/mapTargets";
import { exact, fillOf, showParam, spokenRange } from "../logic/paramValue";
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
}
interface Props extends Shown {
  ref: RefObject<HTMLDivElement | null>;
  edit: () => void;
  reset: () => void;
}

/** 端から端までドラッグする長さ (px)。欄の幅によらない。 */
const TRAVEL = 200;

/** 数の値のつまみの、打ち込んでいないときの姿。 */
export function Knob({ ref, param, caption, value, label, map, turning, edit, reset }: Props) {
  const target = useKeyTarget({ edit });
  const shown = showParam(param, value);
  const driven = useDriven(map);
  const { min, max } = spokenRange(param);
  return (
    <div
      ref={ref}
      className={`dial${turning.holding.includes(param) ? " dragging" : ""}${driven.pickable}`}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、⇧ の細かい動きと、対数の目盛りと、オフの位置を持てない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={exact(value)}
      aria-valuetext={driven.say(shown.full)}
      title={driven.say(`${label}: ${shown.full} — ドラッグ (⇧ で細かく)、ダブルクリックで入力、⌥ クリックで既定値`)}
      onPointerDown={(e) => {
        if (e.altKey) reset();
        else turning.begin(e, [param], (at) => [at.clientX / TRAVEL]);
      }}
      onDoubleClick={(e) => {
        if (!e.altKey) edit();
      }}
      {...turning.handlers}
      {...mappable(map)}
      {...keyParams(param)}
      {...target}
    >
      <span className="dial-fill" style={{ width: fillOf(param, value) }} />
      {driven.swing && <SwingMark swing={driven.swing} value={value} />}
      <span className="dial-name">{caption}</span>
      <span className={driven.classOf("dial-value")}>{shown.text}</span>
    </div>
  );
}
