// 曲の画面で、置いたものを直すテストの土台。
import { act, screen } from "@testing-library/react";
import { vi } from "vitest";
import type { Project } from "../types";
import { renderApp, requests, serve } from "./appHarness";
import { view } from "./fixtures";
import { placement } from "./songRoll";
import { songProject } from "./songTracks";

// 32 拍が 800 px: 1 拍 25 px、線は小節ごと。行は 28 px で、1 行めは 28 から。
export const FIRST = [placement(1, 0, 8), placement(2, 8, 16), placement(3, 24, 32)];
export const SECOND = [placement(4, 0, 16)];
const SONG = songProject(FIRST, SECOND);
export const ROW = 28;

/** 行の並ぶところの、見えている高さ (目盛りも入れて)。 */
export function showRows(height: number) {
  const stage = document.querySelector(".song-rows");
  if (stage) vi.spyOn(stage, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 1000, height));
}
export async function openSong(song: Project = SONG) {
  serve(view({ project: song }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Song" }));
  showRows(400);
  for (const [at, cell] of document.querySelectorAll(".song-cell").entries())
    vi.spyOn(cell, "getBoundingClientRect").mockReturnValue(new DOMRect(0, ROW * (at + 1), 800, ROW));
  return user;
}
export const lane = (name = "T1") => screen.getByRole("list", { name: new RegExp(`^${name} の曲`, "u") });
export const sent = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
/** 行 `row` (1 始まり) の中ほどの高さ。 */
export const inRow = (row: number) => ROW * row + 14;
export const boxes = (name: string) =>
  Array.from(document.querySelectorAll<HTMLElement>(name), ({ style }) => [style.left, style.width]);
export const names = (name: string) =>
  Array.from(lane(name).children, (item) => (item instanceof HTMLElement ? [item.textContent, item.style.left] : []));
/** 選んでいる配置: 行の名前と、枠のところ。 */
export const chosen = () =>
  Array.from(document.querySelectorAll<HTMLElement>(".song-chosen"), (own) => [
    own.closest(".song-row")?.querySelector(".song-head .fit")?.textContent,
    [own.style.left, own.style.width],
  ]);
export const live = () => document.querySelector("main.song output.spoken")?.textContent;
export const focusSong = () => {
  act(() => {
    screen.getByRole("main", { name: "曲" }).focus();
  });
};
