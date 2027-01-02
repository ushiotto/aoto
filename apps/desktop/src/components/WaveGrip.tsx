import { useFollowed } from "../hooks/useFollowed";
import { useKeyNames } from "../hooks/useKeys";
import type { Turning } from "../hooks/useTurn";
import { insideOf } from "../hooks/useWaveWindow";
import { keyParams } from "../logic/keyFocus";
import { spokenNow, spokenRange } from "../logic/paramValue";
import { gripLeft, handleReading, type WaveHandle } from "../logic/waveform";
import { edgedShare, isSeen, partSeen, type WaveWindow } from "../logic/waveWindow";

interface GripProps {
  handle: WaveHandle;
  text: string;
  turning: Turning;
  label: string;
  /** 見ている範囲。 */
  seen: WaveWindow;
  /** 場所 (フレーム) が見えるように動かす。 */
  reveal: (frame: number) => void;
}

/**
 * 波形のハンドル 1 つ。左右にドラッグ、矢印でも動く (⇧ で細かく)。見ている範囲の外にあるものは、描かない (端に寄せると、場所を偽る)。
 * フォーカスは受け、そこで範囲がついていく。
 */
export function WaveGrip({ handle, text, turning, label, seen, reveal }: GripProps) {
  const { shortcutOf } = useKeyNames();
  const { param, kind, at, value } = handle;
  const frame = at * seen.frames;
  const away = !isSeen(seen, frame);
  const held = turning.holding.includes(param);
  const followed = useFollowed<HTMLDivElement>({ at: frame, away, held }, reveal);
  const { min, max } = spokenRange(param);
  return (
    <div
      {...followed}
      className={`wave-handle ${kind}${held ? " dragging" : ""}${away ? " away" : ""}`}
      style={{ left: gripLeft(edgedShare(seen, frame)) }}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、波形の上にいくつも重ねて置けない
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={spokenNow(param, value)}
      aria-valuetext={text}
      title={`${handle.name}: ${text} — 左右にドラッグ (⇧ で細かく)、${shortcutOf("param_step_left", "param_step_right")} でも動く`}
      onPointerDown={(e) => {
        const plot = e.currentTarget.parentElement;
        if (plot === null) return;
        const { width } = insideOf(plot);
        const from = e.clientX;
        turning.begin(e, [param], (pointer) => handleReading(handle, (pointer.clientX - from) * partSeen(seen), width));
      }}
      {...turning.handlers}
      {...keyParams(param)}
    >
      {away ? null : handle.mark}
    </div>
  );
}
