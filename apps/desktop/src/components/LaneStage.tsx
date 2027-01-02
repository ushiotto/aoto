import { useKeyNames } from "../hooks/useKeys";
import { useId, useMemo, type CSSProperties, type ReactNode } from "react";
import type { LaneHand } from "../hooks/useLane";
import type { Lane } from "../logic/lane";
import { dotsPath, lanePath, marksOf, PLOT, restLine } from "../logic/laneDrawing";
import { shownCount } from "../logic/lanePoints";
import type { gridLines } from "../logic/rollMath";

interface Props {
  lane: Lane;
  hand: LaneHand;
  /** 格子の線の間 (背景に描く)。曲の線は、`back` に描く。 */
  grid?: CSSProperties & ReturnType<typeof gridLines>;
  /** 線のうしろに見せるもの。 */
  back?: ReactNode;
  /** 絵の上に重ねるもの (再生位置の線)。 */
  children?: ReactNode;
}

/** 線と点の絵。押すと点を足し、点を掴むと動く。 */
export function LaneStage({ lane, hand, grid, back, children }: Props) {
  const { shortcutOf } = useKeyNames();
  const keys = `${shortcutOf("envelope_previous")} / ${shortcutOf("envelope_next")} で点を選び、${shortcutOf("envelope_step_left", "envelope_step_right", "envelope_step_up", "envelope_step_down")} で動かす、${shortcutOf("envelope_remove")} で消す`;
  const id = useId();
  const { points, span, head } = hand;
  const { length, scale, target } = lane;
  const { start, end } = lane.sight;
  // 点は 4096 個まである。線を作り直すのは、点が変わったときだけ。
  const path = useMemo(() => lanePath(points, length, scale, { start, end }), [points, length, scale, start, end]);
  const dots = useMemo(() => dotsPath(points, length, scale, { start, end }), [points, length, scale, start, end]);
  const marks = marksOf(points, lane, span, head);
  return (
    <div
      className={`lane-plot${hand.dragging ? " dragging" : ""}${hand.bends ? " bending" : ""}`}
      style={grid}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <select> は、点を線の上に置けず、位置と値を掴んで動かせない
      role="listbox"
      aria-label="エンベロープの点"
      aria-multiselectable="true"
      aria-activedescendant={head === null ? undefined : `${id}${head + 1}`}
      tabIndex={0}
      data-target={target.type}
      title={`押すと点を足す、点をドラッグで動かす (⇧ で細かく)、⌥ を押しながら線を上・下へ引くと曲がる (2 度押すと、まっすぐ) — ${keys}`}
      onPointerDown={hand.press}
      {...hand.handlers}
      {...hand.target}
    >
      {back}
      <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
        {path === "" && <path className="lane-rest" d={restLine(lane)} />}
        <path className="lane-line" d={path} />
        <path className="lane-dots" d={dots} />
      </svg>
      {marks.map(({ number, chosen, active, left, top: y, label }) => (
        <div
          key={number}
          id={`${id}${number}`}
          className={`lane-point${chosen ? " chosen" : ""}${active ? " active" : ""}`}
          // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- 上の listbox の中身。<option> は、<select> の外に置けない
          role="option"
          aria-selected={chosen}
          aria-label={label}
          aria-posinset={number}
          aria-setsize={shownCount(points, length)}
          style={{ left, top: y }}
        />
      ))}
      {children}
    </div>
  );
}
