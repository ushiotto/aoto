import { useState } from "react";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Turning } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { descriptor } from "../logic/chain";
import { resetParam, setParam, valueOf, type Dial } from "../logic/devices";
import { keyParams } from "../logic/keyFocus";
import { exact, fillOf, parseParam, showParam, spokenRange } from "../logic/paramValue";
import type { Device, Track } from "../types";

interface Props {
  track: Track;
  /** アプリが持っているデバイス。 */
  device: Device;
  dial: Dial;
  turning: Turning<Device>;
  /** 読み上げの名前 (どのトラックの、どのデバイスの、何か)。 */
  label: string;
  run: (action: Action) => void;
}

/** 端から端までドラッグする長さ (px)。欄の幅によらない。 */
const TRAVEL = 200;

/**
 * 数のパラメータのつまみ。どのデバイスの、どの数も、これ 1 つで動かす。
 *
 * 左右にドラッグ (⇧ で細かく)、矢印 (⇧ で細かく)、ダブルクリックか Enter で値を打つ、⌥ クリックか Delete で既定値に戻す。
 */
export function ParamDial({ track, device, dial, turning, label, run }: Props) {
  const [mode, setMode] = useState<"idle" | "typing" | "typed">("idle");
  const value = valueOf(turning.shown, dial.param);
  if (typeof value !== "number") return null;
  if (mode === "typing") {
    return (
      <ValueInput
        caption={dial.caption}
        label={label}
        text={String(exact(value))}
        onCancel={() => {
          setMode("typed");
        }}
        onLeave={() => {
          setMode("idle");
        }}
        onCommit={(typed) => {
          setMode("typed");
          const next = parseParam(dial.param, typed);
          if (next !== null) run(setParam(track, device, dial.param, next));
        }}
      />
    );
  }
  return (
    <Knob
      key={mode}
      refocus={mode === "typed"}
      dial={dial}
      value={value}
      label={label}
      turning={turning}
      edit={() => {
        setMode("typing");
      }}
      reset={() => {
        run(resetParam(track, device, descriptor(dial.param)));
      }}
    />
  );
}

interface KnobProps extends Pick<Props, "dial" | "label" | "turning"> {
  value: number;
  /** 値を打ち終えたところか (フォーカスを、つまみに戻す)。 */
  refocus: boolean;
  edit: () => void;
  reset: () => void;
}

function Knob({ dial: { param, caption }, value, label, turning, refocus, edit, reset }: KnobProps) {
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
