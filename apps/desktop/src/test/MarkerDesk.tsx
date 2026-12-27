// マーカーの取り違えの性質テスト (src/test/markerWalk.test.tsx) の画面: アプリ役の並びを描く、マーカーの帯 1 つ。
import { screen } from "@testing-library/react";
import { vi } from "vitest";
import { MarkerStrip } from "../components/MarkerStrip";
import { useMarkers, type MarkerHand } from "../hooks/useMarkers";
import type { Action } from "../logic/action";
import { soundClipIn } from "../logic/clips";
import { markerRow } from "../logic/warpMarkers";
import { BREAK } from "./clipFixtures";
import type { MarkerWorld } from "./markerWorld";
import { AT } from "./warpFixtures";

interface DeskProps {
  world: MarkerWorld;
  run: (action: Action) => void;
  seen: (hand: MarkerHand) => void;
}
export function MarkerDesk({ world, run, seen }: DeskProps) {
  const found = soundClipIn(world.drawn().project, AT.clip);
  const row = found && markerRow(AT, BREAK.source, found.clip.audio, null);
  const hand = useMarkers(row, run);
  seen(hand);
  return row && <MarkerStrip row={row} hand={hand} />;
}

/** 帯。480 px が 1 秒。 */
export function deskStrip(): HTMLElement {
  const found = screen.getByRole("listbox");
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 480, 16));
  return found;
}
