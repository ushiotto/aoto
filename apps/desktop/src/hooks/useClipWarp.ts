import type { Action } from "../logic/action";
import { clipSoundOf, type SoundClip } from "../logic/clips";
import { clipWith, draggedMarkers } from "../logic/markerDrag";
import type { WarpAt } from "../logic/warpCommands";
import { hitsNote, markerRow, stuckNote, type MarkerRow } from "../logic/warpMarkers";
import type { Asset, SampleOutline, TrackId, View } from "../types";
import type { Turning } from "./useTurn";
import { useMarkers, type MarkerHand } from "./useMarkers";
import { outlineOf, useOutline, useOutlinePart } from "./useOutline";
import { useWaveHand, useWaveWindow, type WaveHand } from "./useWaveWindow";

/** 離したドラッグを、送らなかったときの知らせ。 */
const DROPPED =
  "ドラッグは送っていません: 前の操作を待つあいだに、マーカーか音が変わりました。いまの場所から、もう 1 度動かしてください";

interface ClipWarping {
  at: WarpAt;
  hand: MarkerHand;
  /** 帯と波形に描くもの。マーカーを動かしているあいだは、途中の姿。 */
  row: MarkerRow | null;
  drawn: SoundClip;
  /** 見ている範囲と、その動かし方。 */
  sight: WaveHand;
  /** 音の全体の絵と、見ている範囲の細かい絵。まだ無ければ null。 */
  outline: SampleOutline | null;
  part: SampleOutline | null;
  /** 波形の下に添える知らせ。 */
  notes: readonly string[];
}

/** オーディオクリップの、ワープのマーカーの帯と、それに合わせて描く波形。 */
export function useClipWarp(
  view: View,
  track: TrackId,
  clip: SoundClip,
  asset: Asset,
  turning: Turning,
  run: (action: Action) => void,
): ClipWarping {
  const at = { track, clip: clip.id, sound: clipSoundOf(view.project, clip) };
  const { content, frames } = asset.source;
  const [seen, look] = useWaveWindow({ sha256: content.sha256, frames });
  const of = outlineOf(view, asset);
  const outline = useOutline(of);
  const part = useOutlinePart(of, seen);
  const row = markerRow(at, asset.source, clip.audio, outline, part, seen);
  const hand = useMarkers(row, run);
  // 掴んでいるあいだは、範囲を動かさない: 同じポインターの位置が、別の場所になる。
  const frozen = hand.drag !== null || turning.holding.length > 0;
  const sight = useWaveHand(seen, look, frozen, hand.picked?.marker.frame ?? null);
  const shared = { at, hand, sight, outline, part };
  const dropped = hand.dropped ? [DROPPED] : [];
  const notes = row === null ? [] : [...dropped, ...stuckNote(row), ...hitsNote(row, outline)];
  if (row === null || hand.drag === null) return { ...shared, row, drawn: clip, notes };
  const markers = draggedMarkers(hand.drag);
  return { ...shared, row: { ...row, markers }, drawn: clipWith(clip, markers), notes };
}
