import { useKeyNames } from "../hooks/useKeys";
import { useId, useMemo } from "react";
import type { MarkerHand } from "../hooks/useMarkers";
import { keyArea } from "../logic/keyFocus";
import { flagsPath, hitsPath, markerMarks, type MarkerRow } from "../logic/warpMarkers";

interface Props {
  row: MarkerRow;
  hand: MarkerHand;
}

/** 波形の上の、ワープのマーカーの帯。押すと足し、マーカーを押すと選んで、掴む。フォーカスは帯に 1 つだけ置く。 */
export function MarkerStrip({ row, hand }: Props) {
  const { shortcutOf } = useKeyNames();
  const keys = `${shortcutOf("warp_marker_previous")} / ${shortcutOf("warp_marker_next")} で選び、${shortcutOf("warp_marker_step_left", "warp_marker_step_right")} で動かし (${shortcutOf("warp_marker_hop_left", "warp_marker_hop_right")} で打音の頭へ)、Enter で拍を打ち込み、${shortcutOf("warp_marker_remove")} で消す`;
  const id = useId();
  const path = useMemo(() => flagsPath(row), [row]);
  const { seen, hits } = row;
  const heads = useMemo(() => hitsPath(seen, hits), [seen, hits]);
  const index = hand.picked?.index ?? null;
  const marks = markerMarks(row, index);
  return (
    <div
      ref={hand.root}
      className={`marker-strip${hand.drag === null ? "" : " dragging"}`}
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <select> は、選ぶものを音の場所に置けない
      role="listbox"
      aria-label="ワープのマーカー"
      aria-activedescendant={index !== null && marks.some(({ chosen }) => chosen) ? `${id}${index + 1}` : undefined}
      tabIndex={0}
      title={`押すと、そこにマーカーを足す (足しただけでは、音は変わらない)。マーカーは左右にドラッグ (打音の頭に合う。⌘ で合わせない) — ${keys}`}
      onPointerDown={hand.press}
      {...hand.handlers}
      {...hand.target}
      {...keyArea("warp")}
    >
      <svg viewBox="0 0 1000 10" preserveAspectRatio="none" aria-hidden="true">
        <path className="marker-hits" d={heads} />
        <path className="marker-flags" d={path} />
      </svg>
      {marks.map(({ number, chosen, left, label }) => (
        <div
          key={number}
          id={`${id}${number}`}
          className={`marker${chosen ? " chosen" : ""}`}
          // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- 上の listbox の中身。<option> は、<select> の外に置けない
          role="option"
          aria-selected={chosen}
          aria-label={label}
          aria-posinset={number}
          aria-setsize={row.markers.length}
          style={{ left }}
        />
      ))}
    </div>
  );
}
