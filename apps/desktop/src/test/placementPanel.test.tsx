// 同じクリップは、スロットで開いても、曲の配置で開いても、下の欄のどのボタンも同じものを送ること。
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Clip, Project } from "../types";
import { renderApp, requests, serve } from "./appHarness";
import { down, settled, up } from "./chainHarness";
import { audioClip, BREAK } from "./clipFixtures";
import { clip, note, project, track, view } from "./fixtures";
import { nameOf } from "./screenSteps";
import { summaryOf } from "./summary";

vi.mock(import("../api"));
afterEach(cleanup);

const NOTES = clip({
  id: 60,
  name: "Own",
  notes: [note({ id: 600, pitch: 60 }), note({ id: 601, pitch: 64, start: 1 })],
});
const SOUND: Clip = { ...audioClip({ id: 60 }), name: "Own" };

type Where = "slot" | "placement";
function songWith(own: Clip, where: Where): Project {
  const { song: _, ...plain } = track({
    id: 10,
    name: "Bass",
    ...(own === SOUND && { role: "audio" as const }),
    clips: [where === "slot" ? own : null, null],
  });
  const { launch: __, ...placed } = summaryOf(own);
  const placements = where === "slot" ? [] : [{ start: 0, end: 32, offset: 0, fade_in: 0, fade_out: 0, clip: placed }];
  return project({ tracks: [{ ...plain, song: { at: 1, list: placements } }], assets: [BREAK] });
}

const panel = () => [...document.querySelectorAll<HTMLButtonElement>(".roll-place button")];

async function open(own: Clip, where: Where) {
  cleanup();
  serve(view({ project: songWith(own, where) }));
  const user = await renderApp();
  if (where === "slot") await user.click(screen.getByText("Own"));
  else {
    await user.click(screen.getByRole("button", { name: "Song" }));
    const row = screen.getByRole("list", { name: /^Bass の曲/u });
    down(row, 100);
    up(row, 100);
  }
  await settled();
}

/** ボタンの名前ごとの、押したときに送ったもの。押すたびに、同じ画面を作り直す。 */
async function sentBy(own: Clip, where: Where): Promise<Record<string, unknown>> {
  await open(own, where);
  const sent: Record<string, unknown> = {};
  for (const index of panel().keys()) {
    // oxlint-disable-next-line no-await-in-loop -- 1 つ押すたびに、同じ画面を作り直す
    await open(own, where);
    const button = panel()[index];
    if (button === undefined) throw new Error(`ボタン ${index} がありません`);
    const before = requests().length;
    act(() => {
      fireEvent.click(button);
    });
    // oxlint-disable-next-line no-await-in-loop -- 同上
    await settled();
    sent[nameOf(button)] = requests()
      .slice(before)
      .map((request) => (request.op === "dispatch" ? request.command : request.op));
  }
  return sent;
}

test.each([
  ["notes", NOTES, ["フォローアクション", "クリップを曲の終わりに置く", "クリップ削除"]],
  ["sound", SOUND, ["フォローアクション", "クリップを曲の終わりに置く", "クリップ削除"]],
] as const)("the panel of %s sends the same from a placement as from a slot", async (_, own, gone) => {
  const [slot, placement] = [await sentBy(own, "slot"), await sentBy(own, "placement")];
  const only = Object.keys(slot).filter((name) => !(name in placement));
  expect(only).toEqual(gone);
  expect(placement["長さ ×2"]).toHaveLength(1);
  // 切り分けは、スロットのクリップだけ: 配置では、押せない。
  expect([undefined, []]).toContainEqual(placement["スライス"]);
  delete slot["スライス"];
  delete placement["スライス"];
  expect(placement).toEqual(Object.fromEntries(Object.entries(slot).filter(([name]) => name in placement)));
});
