import type { Action } from "../logic/action";
import { clipSoundOf, type SoundClip } from "../logic/clips";
import { clipWith, draggedMarkers } from "../logic/markerDrag";
import type { WarpAt } from "../logic/warpCommands";
import { hitsNote, markerRow, stuckNote, type MarkerRow } from "../logic/warpMarkers";
import type { Asset, TrackId, View } from "../types";
import { useMarkers, type MarkerHand } from "./useMarkers";
import { outlineOf, useOutline } from "./useOutline";

/** 離したドラッグを、送らなかったときの知らせ。 */
const DROPPED =
  "ドラッグは送っていません: 前の操作を待つあいだに、マーカーか音が変わりました。いまの場所から、もう 1 度動かしてください";

interface ClipWarping {
  at: WarpAt;
  hand: MarkerHand;
  /** 帯と波形に描くもの。マーカーを動かしているあいだは、途中の姿。 */
  row: MarkerRow | null;
  drawn: SoundClip;
  /** 波形の下に添える知らせ。 */
  notes: readonly string[];
}

/** オーディオクリップの、ワープのマーカーの帯と、それに合わせて描く波形。 */
export function useClipWarp(
  view: View,
  track: TrackId,
  clip: SoundClip,
  asset: Asset,
  run: (action: Action) => void,
): ClipWarping {
  const at = { track, clip: clip.id, sound: clipSoundOf(view.project, clip) };
  const outline = useOutline(outlineOf(view, asset));
  const row = markerRow(at, asset.source, clip.audio, outline);
  const hand = useMarkers(row, run);
  const dropped = hand.dropped ? [DROPPED] : [];
  const notes = row === null ? [] : [...dropped, ...stuckNote(row), ...hitsNote(row, outline)];
  if (row === null || hand.drag === null) return { at, hand, row, drawn: clip, notes };
  const markers = draggedMarkers(hand.drag);
  return { at, hand, row: { ...row, markers }, drawn: clipWith(clip, markers), notes };
}
