import { useId, useMemo, type ReactNode } from "react";
import type { LaneHand } from "../hooks/useLane";
import { keyPoints } from "../logic/keyFocus";
import { shortcutOf } from "../logic/keyHelp";
import type { Lane } from "../logic/lane";
import { dotsPath, laneEdges, lanePath, marksOf, PLOT, restLine } from "../logic/laneDrawing";
import { shownCount } from "../logic/lanePoints";
import { gridLines, stepCount } from "../logic/rollMath";

interface Props {
  lane: Lane;
  hand: LaneHand;
  /** 絵の上に重ねるもの (再生位置の線)。 */
  children?: ReactNode;
}

const KEYS = `${shortcutOf("envelope_previous")} / ${shortcutOf("envelope_next")} で点を選び、矢印で動かす (⇧ で細かく)、${shortcutOf("envelope_remove")} で消す`;

/** 線と点の絵。押すと点を足し、点を掴むと動く。 */
export function LanePlot({ lane, hand, children }: Props) {
  const id = useId();
  const { points, span, head } = hand;
  const { length, scale, target } = lane;
  // 点は 4096 個まである。線を作り直すのは、点が変わったときだけ。
  const path = useMemo(() => lanePath(points, length, scale), [points, length, scale]);
  const dots = useMemo(() => dotsPath(points, length, scale), [points, length, scale]);
  const marks = marksOf(points, lane, span, head);
  const { top, bottom } = laneEdges(lane);
  return (
    <div className="roll-body">
      <div className="roll-keys lane-edges dim" style={{ height: PLOT.height }} aria-hidden="true">
        <span title={top.full}>{top.text}</span>
        <span title={bottom.full}>{bottom.text}</span>
      </div>
      <div
        className={`lane-plot${hand.dragging ? " dragging" : ""}`}
        style={{ height: PLOT.height, ...gridLines(stepCount(length)) }}
        // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <select> は、点を線の上に置けず、位置と値を掴んで動かせない
        role="listbox"
        aria-label="エンベロープの点"
        aria-multiselectable="true"
        aria-activedescendant={head === null ? undefined : `${id}${head + 1}`}
        tabIndex={0}
        data-target={target.type}
        title={`押すと点を足す、点をドラッグで動かす (⇧ で細かく) — ${KEYS}`}
        onPointerDown={hand.press}
        {...hand.handlers}
        {...hand.target}
        {...keyPoints(span && { lane: lane.key, ...span, count: lane.points.length })}
      >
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
    </div>
  );
}
