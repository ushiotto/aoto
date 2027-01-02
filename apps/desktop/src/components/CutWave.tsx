import { useMemo } from "react";
import { useKeyNames } from "../hooks/useKeys";
import { useRangeGrips, useRangeKeys, type RangeGrips } from "../hooks/useRangeGrips";
import { keyArea } from "../logic/keyFocus";
import { marksOf, marksPath, type CutChoices } from "../logic/tableCut";
import { gripOf, rangeOf, type CutRange, type RangeSide } from "../logic/tableRange";
import { outlinePath, overText, PLOT } from "../logic/waveform";
import type { TableCutReport } from "../types";

/** 枠の左右の余白 (styles.css の --wave-gutter)。両端のつまみの場所。 */
const GUTTER = 14;

interface GripProps {
  range: CutRange;
  side: RangeSide;
  grips: RangeGrips;
  prefix: string;
  choose: (to: Partial<CutChoices>) => void;
}

function RangeGrip({ range, side, grips, prefix, choose }: GripProps) {
  const { shortcutOf } = useKeyNames();
  const target = useRangeKeys(range, side, choose);
  const { name, left, value, most, text } = gripOf(range, side);
  return (
    <div
      className={`wave-handle ${side}${grips.holding === side ? " dragging" : ""}`}
      style={{ left }}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <input type="range"> は、波形の上に 2 つ重ねて置けない
      role="slider"
      tabIndex={0}
      aria-label={`${prefix} の${name}`}
      aria-valuemin={0}
      aria-valuemax={most}
      aria-valuenow={value}
      aria-valuetext={text}
      title={`${name}: ${text} — 左右にドラッグ、${shortcutOf("table_range_step_left", "table_range_step_right")} でも動く (細かくは ${shortcutOf("table_range_fine_left", "table_range_fine_right")})`}
      onPointerDown={(e) => {
        grips.grab(e, side);
      }}
      {...grips.handlers}
      {...target}
      {...keyArea("table")}
    >
      {side === "start" ? "[" : "]"}
    </div>
  );
}

interface Props {
  report: TableCutReport;
  /** 印が、いま選んでいるものの答えではない。 */
  stale: boolean;
  choices: CutChoices;
  choose: (to: Partial<CutChoices>) => void;
  prefix: string;
}

/** 切る音の全体の波形と、切るところの印、範囲の両端のつまみ。 */
export function CutWave({ report, stale, choices, choose, prefix }: Props) {
  const range = rangeOf(choices, { frames: report.frames, rate: report.sample_rate });
  const grips = useRangeGrips(range, GUTTER, choose);
  const drawn = grips.moving === null ? range : rangeOf({ ...choices, ...grips.moving }, range);
  const { outline } = report;
  const path = useMemo(() => outlinePath(outline ?? []), [outline]);
  const marks = useMemo(() => marksOf(report), [report]);
  const x = (frame: number) => (frame / range.frames) * PLOT.width;
  return (
    <figure className="wave cut-wave" aria-label={`${prefix} の切る音 ${report.name} の波形`} aria-busy={stale}>
      <div className="wave-stage">
        <div className="wave-plot" title={overText(outline ?? []) ?? undefined}>
          <svg viewBox={`0 0 ${PLOT.width} ${PLOT.height}`} preserveAspectRatio="none" aria-hidden="true">
            <rect
              className="wave-played"
              x={x(drawn.start)}
              y={0}
              width={x(drawn.end - drawn.start)}
              height={PLOT.height}
            />
            <line className="wave-zero" x1={0} x2={PLOT.width} y1={PLOT.height / 2} y2={PLOT.height / 2} />
            <path className="wave-shape" d={path} />
            <g className={stale ? "cut-marks stale" : "cut-marks"}>
              <path className="cut-pitched" d={marksPath(marks, "pitched")} />
              <path className="cut-unpitched" d={marksPath(marks, "unpitched")} />
              <path className="cut-open" d={marksPath(marks, "open")} />
            </g>
          </svg>
          <RangeGrip range={drawn} side="start" grips={grips} prefix={prefix} choose={choose} />
          <RangeGrip range={drawn} side="end" grips={grips} prefix={prefix} choose={choose} />
        </div>
      </div>
    </figure>
  );
}
