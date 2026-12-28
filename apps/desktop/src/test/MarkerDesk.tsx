// マーカーの取り違えの性質テストの画面: アプリ役の並びを描く、マーカーの帯 1 つ。480 px が 1 秒。
import { MarkerStrip } from "../components/MarkerStrip";
import { KEY_TARGETS } from "../hooks/useKeyTarget";
import { useMarkers } from "../hooks/useMarkers";
import { soundClipIn } from "../logic/clips";
import { removeMarker, setBeat, stepMarker } from "../logic/warpCommands";
import { markerRow } from "../logic/warpMarkers";
import type { WarpMarker } from "../types";
import { BREAK } from "./clipFixtures";
import type { DeskProps } from "./lineDesk";
import { AT } from "./warpFixtures";

export function MarkerDesk({ view, run, seen }: DeskProps<WarpMarker>) {
  const found = soundClipIn(view.project, AT.clip);
  const row = found && markerRow(AT, BREAK.source, found.clip.audio, null);
  const hand = useMarkers(row, run);
  const keys = () => {
    const marker = KEY_TARGETS.markerIn(Object.values(hand.target)[0] ?? null);
    if (marker === null) return [];
    const [right, left] = [stepMarker(marker, 1, false), stepMarker(marker, -1, false)];
    return [right, left, setBeat(marker, marker.marker.beat + 1 / 8), removeMarker(marker)];
  };
  seen({ line: hand.row?.markers ?? [], picked: hand.picked?.index ?? null, head: hand.picked?.index ?? null, keys });
  return hand.row && <MarkerStrip row={hand.row} hand={hand} />;
}
