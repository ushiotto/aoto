// ラックのあるチェーンの欄のテストの土台: 開いた欄と、並んでいるものの高さ。
import { screen } from "@testing-library/react";
import { vi } from "vitest";
import type { Device, Rack } from "../types";
import { answering, renderApp, serve } from "./appHarness";
import { CHAIN, chainApp, down, move, panel, up } from "./chainHarness";
import { project, track, view } from "./fixtures";

export const songWith = (racks: Rack[], devices: readonly Device[] = CHAIN) =>
  project({ tracks: [track({ devices: [...devices], racks }), track({ id: 11, name: "Drums" })] });

/** Bass のチェーンの欄を開く。 */
export async function openRacks(racks: Rack[], devices: readonly Device[] = CHAIN) {
  serve(view({ project: songWith(racks, devices) }));
  answering(chainApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  return user;
}

export const grip = (name: string | RegExp) =>
  panel().getByRole("button", { name: typeof name === "string" ? `Bass ${name} を並べ替える` : name });
/** チェーンの行。`at` は、画面の上から数えた番号 (1 始まり)。 */
export const rowOf = (at: number): HTMLElement =>
  Array.from(document.querySelectorAll<HTMLElement>("[data-rack-chain]"))[at - 1] ?? document.body;
export const opened = () =>
  Array.from(document.querySelectorAll("[data-rack-chain]"), (row) => row.getAttribute("aria-expanded"));

/** 見えている見出しと行を、上から 20 px ずつの高さに置く。囲むものは、中のものをすべて含む。`middle(要素)` が、その中央の高さを返す。 */
export function layOut(): (of: Element) => number {
  const heads = Array.from(document.querySelectorAll(".chain-list :is(.device-head, .rack-head, .rack-row)"));
  const span = (of: Element) => {
    const inside = heads.flatMap((head, at) => (of === head || of.contains(head) ? [at] : []));
    const first = inside.at(0) ?? 0;
    return new DOMRect(0, first * 20, 100, ((inside.at(-1) ?? first) - first + 1) * 20);
  };
  for (const item of document.querySelectorAll(".chain-list li, .rack-row"))
    vi.spyOn(item, "getBoundingClientRect").mockReturnValue(span(item));
  return (of) => {
    const { top } = span(of.closest(".device-head, .rack-head, .rack-row") ?? of);
    return top + 10;
  };
}

/** `name` のデバイスかラックを掴んで、`to` の中央から `by` px のところまで動かす。離すのは、返したもの。 */
export function dragTo(name: string, to: () => Element, by = 0): () => void {
  const held = grip(name);
  const middle = layOut();
  down(held, 0, middle(held));
  const y = middle(to()) + by;
  move(held, 0, y);
  return () => {
    up(held, 0, y);
  };
}
