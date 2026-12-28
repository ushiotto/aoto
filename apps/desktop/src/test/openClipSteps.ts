// 2 つのトラックにノートのクリップが 1 つずつある曲で、開いているクリップの中身を試す手順 (src/test/appOpenClip*.test.tsx)。
import { fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { Note } from "../types";
import { renderApp, serve } from "./appHarness";
import { clipBy, REFUSED } from "./appRole";
import { settled } from "./chainHarness";
import { tick } from "./closeHarness";
import { clip, note, project, track, view } from "./fixtures";
import { press } from "./screenSteps";

export const songOf = (lead: Note[]) =>
  project({
    tracks: [
      track({ clips: [clip({ id: 50, name: "Riff", notes: [note({ id: 101, pitch: 48 })] }), null] }),
      track({ id: 11, name: "Lead", clips: [clip({ id: 51, name: "Hook", notes: lead }), null] }),
    ],
  });
export const HOOK = [note({ id: 201, pitch: 50, start: 2 })];
export const notes = () =>
  screen
    .queryAllByRole("button", { name: /拍目のノート/u })
    .map((one) => one.getAttribute("aria-label")?.split(" ")[0]);
/** 隣のトラックのクリップを、鳴らさずに選ぶ。 */
export async function choose(key: "ArrowLeft" | "ArrowRight") {
  screen.getByRole("main").focus();
  fireEvent.keyDown(screen.getByRole("main"), { key });
  await tick();
}
export const contentReads = () => vi.mocked(api.readClip).mock.calls.length;
export const isWaiting = () => document.querySelector(".roll")?.getAttribute("aria-busy") === "true";

/** 次の読みの答えを、止めておく。戻り値を呼ぶと届く。答えは、`refused` でなければ、届けるときの中身。 */
export function holdRead() {
  let open: ((refused: boolean) => void) | undefined;
  const gate = new Promise<boolean>((resolve) => {
    open = resolve;
  });
  vi.mocked(api.readClip).mockImplementationOnce(async (request) => {
    const kept = clipBy(request);
    return (await gate) ? REFUSED : kept;
  });
  return async (refused = false) => {
    open?.(refused);
    await settled();
  };
}

export const undo = () => fireEvent.keyDown(document.body, { key: "z", metaKey: true });
export const onlyNote = () => screen.getByRole("button", { name: /拍目のノート/u });

/** ノートのクリップが 2 つある曲で、はじめのもの (C2) を開いたところ。ここまでの依頼は、数えない。 */
export async function openRiff() {
  serve(view({ project: songOf(HOOK) }));
  await renderApp();
  await press("Bass シーン1 Riff");
  await settled();
  vi.mocked(api.readClip).mockClear();
  vi.mocked(api.execute).mockClear();
}
