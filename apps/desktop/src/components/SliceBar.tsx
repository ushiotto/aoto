import type { ReactNode } from "react";
import type { SliceHand } from "../hooks/useSliceHand";
import type { Slicing } from "../hooks/useSlicing";
import { countText, SLICE_BEATS, sliceReading, whyNotCut } from "../logic/sliceWords";
import type { AssetSource } from "../types";
import { OpButton } from "./OpButton";
import { SliceTools } from "./SliceTools";

interface Props {
  slicing: Slicing;
  hand: SliceHand;
  source: AssetSource;
  /** 波形の拡大のボタン。 */
  children: ReactNode;
}

/** 切り分ける段: 線の引き方、選んだ線の読みと、足す・消す・聞く、枚数、切り分けるボタン。 */
export function SliceBar({ slicing, hand, source, children }: Props) {
  const { held, hits, fades, rule, said, cut } = slicing;
  const reading = held && sliceReading(held, hand.chosen, hand.grab, source);
  const unready = whyNotCut(held);
  const isOver = held !== null && unready !== null;
  return (
    <div className="warp-bar slice-bar">
      <OpButton
        operation="slice_rule"
        className={held?.by?.type === "hits" ? "on" : undefined}
        disabled={!hits || fades !== null}
        title={
          fades ??
          (hits
            ? "見つけた打音の頭のすべてに、切れ目を引く (いまの線と入れ替わる)"
            : "音をまだ読み込めていないので、打音の頭が分からない。拍ごとか、帯を押して引く")
        }
        onClick={() => {
          rule({ type: "hits" });
        }}
      >
        打音
      </OpButton>
      <select
        aria-label="拍ごとに切る間隔"
        disabled={fades !== null}
        title={fades ?? "鳴り始めから、選んだ拍ごとに切れ目を引く (いまの線と入れ替わる)"}
        value={held?.by?.type === "grid" ? String(held.by.beats) : ""}
        onChange={(e) => {
          const beats = Number(e.target.value);
          if (beats > 0) rule({ type: "grid", beats });
        }}
      >
        <option value="">拍ごと…</option>
        {SLICE_BEATS.map(({ beats, label }) => (
          <option key={beats} value={beats}>
            {label}
          </option>
        ))}
      </select>
      <SliceTools slicing={slicing} hand={hand} />
      {said === null ? (
        <output className="fit" title={reading ?? undefined}>
          {reading}
        </output>
      ) : (
        <span className="fit error" role="alert" title={said}>
          {said}
        </span>
      )}
      <div className="spacer" />
      {held !== null && (
        <output className={isOver ? "error" : undefined}>
          {countText(held)}
          {isOver && "。"}
        </output>
      )}
      {isOver && (
        <span className="fit error" title={unready}>
          {unready}
        </span>
      )}
      <OpButton
        operation="slice_cut"
        disabled={fades !== null || unready !== null}
        title={
          fades ??
          unready ??
          "新しいドラムのトラックに、1 枚ずつパッドで並べ、同じに鳴らすノートを置く (もとのクリップは残る)"
        }
        onClick={cut}
      >
        切り分ける
      </OpButton>
      {children}
    </div>
  );
}
