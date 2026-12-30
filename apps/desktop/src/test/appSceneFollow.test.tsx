// シーンのフォローアクションの欄: 開け閉め、送る依頼、下の帯の CLI の行、進んでいる行の印。
import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { SceneFollow } from "../types";
import { live, renderApp, requests, sent, serve } from "./appHarness";
import { project, view } from "./fixtures";

vi.mock(import("../api"));

const FOLLOW: SceneFollow = {
  count: 8,
  unit: "bars",
  a: { type: "next" },
  chance_a: 70,
  b: { type: "stop" },
  chance_b: 30,
};
const song = (follow?: SceneFollow) =>
  project({
    scenes: [
      { id: 1, name: "Intro", ...(follow && { follow }) },
      { id: 2, name: "Drop" },
    ],
  });

const button = (name: string) => screen.getByRole("button", { name });
const opener = (name: string) => button(`${name} のフォローアクション`);
const panel = (name: string) => screen.queryByRole("region", { name: `${name} のフォローアクションの設定` });
const select = (name: string) => screen.getByRole("combobox", { name });

beforeEach(() => {
  serve(view({ project: song(FOLLOW) }));
});

test("the panel opens for one scene at a time, and closing it gives the focus back to its button", async () => {
  const user = await renderApp();
  const before = requests().length;
  await user.click(opener("Intro"));
  expect(panel("Intro")).not.toBeNull();
  await user.click(opener("Drop"));
  expect(panel("Intro")).toBeNull();
  expect(opener("Intro").getAttribute("aria-expanded")).toBe("false");
  select("行のフォローアクション A").focus();
  await user.keyboard("{Escape}");
  expect(panel("Drop")).toBeNull();
  expect(document.activeElement).toBe(opener("Drop"));
  await user.click(opener("Drop"));
  await user.click(button("欄を閉じる"));
  expect(document.activeElement).toBe(opener("Drop"));
  await user.click(opener("Drop"));
  await user.click(opener("Drop"));
  expect(panel("Drop")).toBeNull();
  expect(requests()).toHaveLength(before);
});

test("a scene without an action shows only what to choose, and choosing it sets one", async () => {
  const user = await renderApp();
  await user.click(opener("Drop"));
  expect(select("行のフォローアクション A")).toHaveProperty("value", "none");
  expect(screen.queryByRole("button", { name: "行のフォローアクションの間隔を上げる" })).toBeNull();
  await user.selectOptions(select("行のフォローアクション A"), "→ 1 Intro");
  expect(sent()).toMatchObject({ type: "scene_set_follow", scene: { id: 2 }, a: { type: "scene", scene: { id: 1 } } });
  expect(await screen.findByText(live("scene-set-follow id:2 4 bars id:1 100 nothing 0"))).toBeDefined();
});

test("every part of the action is edited in the panel, and none removes it", async () => {
  const user = await renderApp();
  await user.click(opener("Intro"));
  await user.click(button("行のフォローアクションの間隔を上げる"));
  expect(sent()).toMatchObject({ type: "scene_set_follow", count: 9, unit: "bars" });
  await user.click(button("行のフォローアクション A の割合を下げる"));
  expect(sent()).toMatchObject({ chance_a: 60, chance_b: 40 });
  await user.selectOptions(select("行のフォローアクション B"), "頭から");
  expect(sent()).toMatchObject({ b: { type: "again" } });
  await user.selectOptions(select("行のフォローアクションの間隔の単位"), "拍");
  expect(sent()).toMatchObject({ unit: "beats" });
  await user.selectOptions(select("行のフォローアクション A"), "なし");
  expect(sent()).toEqual({ type: "scene_clear_follow", scene: { id: 1 } });
});

test("the row that runs and the row that waits are marked, and the button says what will happen", async () => {
  const shown = view({ project: song(FOLLOW) });
  const row = { origin: null, target: null };
  const rows = [
    { scene: 1, phase: "playing" as const, ...row },
    { scene: 2, phase: "queued" as const, ...row },
  ];
  serve({ ...shown, playhead: { ...shown.playhead, rows } });
  await renderApp();
  expect(button("Intro").title).toBe("Intro — この行が進んでいる");
  expect(button("Drop").title).toBe("Drop — 次の境界で始まる");
  expect(button("Intro").className).toContain("row-playing");
  expect(button("Drop").className).toContain("row-queued");
  expect(opener("Intro").title).toBe("8 小節ごとに 次へ 70% / 止める 30%");
  expect(opener("Intro").className).toContain("on");
  expect(opener("Drop").className).not.toContain("on");
});
