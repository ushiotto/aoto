import { useKeyNames } from "../hooks/useKeys";
import { useId, useMemo } from "react";
import type { SliceHand } from "../hooks/useSliceHand";
import { keyArea } from "../logic/keyFocus";
import { lineMarks, linesPath, type SliceRow } from "../logic/sliceStrip";
import { hitsPath } from "../logic/warpMarkers";
import { PLOT } from "../logic/waveform";

interface Props {
  /** 線。まだ引いていなければ null。 */
  row: SliceRow | null;
  hand: SliceHand;
}

/** 波形の上の、切れ目の線の帯。押すと足し、線を押すと選んで、掴む。フォーカスは帯に 1 つだけ置く。 */
export function SliceStrip({ row, hand }: Props) {
  const { shortcutOf } = useKeyNames();
  const keys = `${shortcutOf("slice_previous")} / ${shortcutOf("slice_next")} で選び、${shortcutOf("slice_step_left", "slice_step_right")} で動かし (${shortcutOf("slice_hop_left", "slice_hop_right")} で打音の頭へ)、Enter で聞き、${shortcutOf("slice_remove")} で消す`;
  const id = useId();
  const { chosen } = hand;
  const marks = row === null ? [] : lineMarks(row, chosen);
  const isMarked = marks.some((mark) => mark.chosen);
  const heads = useMemo(() => (row === null ? "" : hitsPath(row.seen, row.hits)), [row]);
  return (
    <div
      className={`marker-strip${hand.grab === null ? "" : " dragging"}`}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <select> は、選ぶものを音の場所に置けない
      role="listbox"
      aria-label="切れ目"
      aria-activedescendant={chosen !== null && isMarked ? `${id}${chosen + 1}` : undefined}
      tabIndex={0}
      title={`押すと、そこに切れ目を足す。切れ目は左右にドラッグ (打音の頭に合う。⌘ で合わせない)。濃い線は、いつも切れるところ — ${keys}`}
      onPointerDown={hand.press}
      {...hand.handlers}
      {...hand.target}
      {...keyArea("slice")}
    >
      <svg viewBox="0 0 1000 10" preserveAspectRatio="none" aria-hidden="true">
        <path className="marker-hits" d={heads} />
        <path className="slice-fixed" d={row === null ? "" : linesPath(row, true, 10)} />
        <path className="marker-flags" d={row === null ? "" : linesPath(row, false, 10)} />
      </svg>
      {marks.map(({ number, left, label, ...mark }) => (
        <div
          key={number}
          id={`${id}${number}`}
          className={`marker${mark.chosen ? " chosen" : ""}`}
          // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- 上の listbox の中身。<option> は、<select> の外に置けない
          role="option"
          aria-selected={mark.chosen}
          aria-label={label}
          aria-posinset={number}
          aria-setsize={row?.held.lines.length}
          style={{ left }}
        />
      ))}
    </div>
  );
}

/** 波形の絵に重ねる、切れ目の線。 */
export function SliceCuts({ row }: { row: SliceRow }) {
  return (
    <>
      <path className="slice-cuts" d={linesPath(row, false, PLOT.height)} />
      <path className="slice-cuts slice-fixed" d={linesPath(row, true, PLOT.height)} />
    </>
  );
}
