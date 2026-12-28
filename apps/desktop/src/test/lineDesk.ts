// 並びの中のものの取り違えの性質テスト (src/test/lineWalk.test.tsx) の画面に共通のもの。
import { screen } from "@testing-library/react";
import { vi } from "vitest";
import type { Action } from "../logic/action";
import { PLOT } from "../logic/laneDrawing";
import type { View } from "../types";

/** いま描いているもの。 */
export interface Shown<Item> {
  line: readonly Item[];
  /** 選んでいるものの番号 (0 始まり)。 */
  picked: number | null;
  /** 掴んでいるか、選んでいるものの番号。 */
  head: number | null;
  /** 選んでいるものへの、キーの操作。押したときに聞く。 */
  keys: () => readonly Action[];
}
export interface DeskProps<Item> {
  view: View;
  run: (action: Action) => void;
  seen: (shown: Shown<Item>) => void;
}

/** 掴むところ。帯は 480 px が 1 秒、エンベロープは 400 px が 4 拍。 */
export function deskPlace(): HTMLElement {
  const found = screen.getByRole("listbox");
  const box = found.classList.contains("lane-plot") ? new DOMRect(0, 0, 400, PLOT.height) : new DOMRect(0, 0, 480, 16);
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(box);
  return found;
}
