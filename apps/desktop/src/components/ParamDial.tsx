import { useState } from "react";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Turning } from "../hooks/useTurn";
import type { KnobParam } from "../logic/chain";
import { sameHeld, type Held } from "../logic/held";
import { keyParams } from "../logic/keyFocus";
import { resetKnobs, setKnob, type KnobAction } from "../logic/knobAction";
import { mappable, type ScreenTarget } from "../logic/mapTargets";
import { exact, fillOf, parseParam, showParam, spokenRange } from "../logic/paramValue";

interface Props {
  /** 動かす値と、つまみに出す短い名前。 */
  param: KnobParam;
  caption: string;
  value: number;
  turning: Turning;
  /** 読み上げの名前 (どのトラックの、どのデバイスの、何か。どこへのセンドか)。 */
  label: string;
  /** 割り当ての先としての名前。MIDI で動かせない値 (オーディオクリップ) には、ない。 */
  map?: ScreenTarget | undefined;
  run: (action: KnobAction) => void;
}

/** つまみの様子。打ち込みは、はじめたときに見ていたもの (`held`) に対してだけのもの。 */
type Mode = { kind: "idle" | "typed" } | { kind: "typing"; held: Held };

/** 端から端までドラッグする長さ (px)。欄の幅によらない。 */
const TRAVEL = 200;

/**
 * 数の値のつまみ。どのデバイスの、どの数も、センドの量も、これ 1 つで動かす。
 *
 * 打ちかけのあいだに、鳴らす音が替わったら、打ちかけは捨てる (別の音には当てない)。
 * 左右にドラッグ (⇧ で細かく)、矢印 (⇧ で細かく)、ダブルクリックか Enter で値を打つ、⌥ クリックか Delete で既定値に戻す。
 */
export function ParamDial({ param, caption, value, turning, label, map, run }: Props) {
  const [mode, setMode] = useState<Mode>({ kind: "idle" });
  const { held } = turning;
  const stale = mode.kind === "typing" && !sameHeld(mode.held, held, [param]);
  if (stale) setMode({ kind: "typed" });
  if (mode.kind === "typing" && !stale) {
    return (
      <ValueInput
        caption={caption}
        label={label}
        text={String(exact(value))}
        onCancel={() => {
          setMode({ kind: "typed" });
        }}
        onLeave={() => {
          setMode({ kind: "idle" });
        }}
        onCommit={(typed) => {
          setMode({ kind: "typed" });
          const next = parseParam(param, typed);
          if (next !== null) run(setKnob(mode.held, param, next));
        }}
      />
    );
  }
  return (
    <Knob
      key={mode.kind}
      refocus={mode.kind !== "idle"}
      param={param}
      caption={caption}
      value={value}
      label={label}
      map={map}
      turning={turning}
      edit={() => {
        setMode({ kind: "typing", held });
      }}
      reset={() => {
        run(resetKnobs(held, [param]));
      }}
    />
  );
}

interface KnobProps extends Omit<Props, "run"> {
  /** 値を打ち終えたところか (フォーカスを、つまみに戻す)。 */
  refocus: boolean;
  edit: () => void;
  reset: () => void;
}

function Knob({ param, caption, value, label, map, turning, refocus, edit, reset }: KnobProps) {
  const ref = useFocusOnMount<HTMLDivElement>(refocus);
  const target = useKeyTarget({ edit });
  const shown = showParam(param, value);
  const { min, max } = spokenRange(param);
  return (
    <div
      ref={ref}
      className={`dial${turning.holding.includes(param) ? " dragging" : ""}`}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、⇧ の細かい動きと、対数の目盛りと、オフの位置を持てない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={exact(value)}
      aria-valuetext={shown.full}
      title={`${label}: ${shown.full} — ドラッグ (⇧ で細かく)、ダブルクリックで入力、⌥ クリックで既定値`}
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
      <span className="dial-name">{caption}</span>
      <span className="dial-value">{shown.text}</span>
    </div>
  );
}

interface InputProps {
  caption: string;
  label: string;
  text: string;
  onCommit: (typed: string) => void;
  onCancel: () => void;
  /** 欄の外へ出た。フォーカスは、出た先に残す。 */
  onLeave: () => void;
}

/** 値の入力欄。「確定する」(Enter) と「やめる」(Escape) を引き受ける。 */
function ValueInput({ caption, label, text, onCommit, onCancel, onLeave }: InputProps) {
  const ref = useFocusOnMount<HTMLInputElement>();
  const target = useKeyTarget({
    commit: () => {
      if (ref.current !== null) onCommit(ref.current.value);
    },
    cancel: onCancel,
  });
  return (
    <div className="dial typing">
      <span className="dial-name">{caption}</span>
      <input
        ref={ref}
        className="dial-input"
        aria-label={`${label} の新しい値`}
        defaultValue={text}
        spellCheck={false}
        onBlur={onLeave}
        {...target}
      />
    </div>
  );
}
