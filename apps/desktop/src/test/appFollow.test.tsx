// クリップのフォローアクションの欄: 開け閉め、送る依頼、下の帯の CLI の行、スロットの印。
import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { FollowAction } from "../types";
import { live, renderApp, requests, sent, serve } from "./appHarness";
import { clip, FOLLOW, project, track, view } from "./fixtures";

vi.mock(import("../api"));

const song = (follow?: FollowAction) => {
  const launch = { mode: "trigger", quantize: null, ...(follow && { follow }) } as const;
  return project({ tracks: [track({ clips: [clip({ name: "Riff", launch }), clip({ id: 51, name: "Fill" })] })] });
};

const button = (name: string) => screen.getByRole("button", { name });
const opener = () => button("フォローアクション");
const panel = () => screen.queryByRole("region", { name: "フォローアクションの設定" });
const select = (name: string) => screen.getByRole("combobox", { name });

/** クリップを開いて、欄を開く。 */
async function openPanel() {
  const user = await renderApp();
  await user.click(button("Bass シーン1 Riff"));
  await user.click(opener());
  return user;
}

beforeEach(() => {
  serve(view({ project: song(FOLLOW) }));
});

test("the panel takes the place of the launch settings of the clip, and closes with Escape", async () => {
  const user = await openPanel();
  const before = requests().length;
  expect(opener().getAttribute("aria-expanded")).toBe("true");
  expect(screen.queryByRole("combobox", { name: "鳴っているときの起動" })).toBeNull();
  button("フォローアクションの間隔を上げる").focus();
  await user.keyboard("{Escape}");
  expect(panel()).toBeNull();
  expect(document.activeElement).toBe(opener());
  expect(select("鳴っているときの起動")).toBeDefined();
  await user.click(opener());
  await user.click(opener());
  expect(panel()).toBeNull();
  expect(requests()).toHaveLength(before);
});

test("a clip without an action shows only what to choose, and choosing it sets one", async () => {
  serve(view({ project: song() }));
  const user = await openPanel();
  expect(select("フォローアクション A")).toHaveProperty("value", "none");
  expect(screen.queryByRole("button", { name: "フォローアクションの間隔を上げる" })).toBeNull();
  await user.selectOptions(select("フォローアクション A"), "→ 2 Fill");
  expect(sent()).toMatchObject({ type: "clip_set_follow", count: 1, a: { type: "clip", clip: { clip: 51 } } });
  expect(await screen.findByText(live("clip-set-follow id:10 clip:50 1 loops clip:51 100 nothing 0"))).toBeDefined();
});

test("every part of the action is edited in the panel, and none removes it", async () => {
  const user = await openPanel();
  await user.click(button("フォローアクションの間隔を上げる"));
  expect(sent()).toMatchObject({ type: "clip_set_follow", count: 3, unit: "loops" });
  await user.click(button("フォローアクション A の割合を下げる"));
  expect(sent()).toMatchObject({ chance_a: 60, chance_b: 40 });
  await user.selectOptions(select("フォローアクション B"), "頭から");
  expect(sent()).toMatchObject({ b: { type: "again" } });
  await user.selectOptions(select("フォローアクションの間隔の単位"), "小節");
  expect(sent()).toMatchObject({ unit: "bars" });
  await user.selectOptions(select("フォローアクション A"), "なし");
  expect(sent()).toEqual({ type: "clip_clear_follow", track: { id: 10 }, scene: { clip: 50 } });
});

test("only the slot of a clip with an action is marked, and its title says what will happen", async () => {
  await renderApp();
  expect(button("Bass シーン1 Riff").textContent).toBe("▶Riff»");
  expect(button("Bass シーン1 Riff").title).toContain("2 回ごとに 次へ 70% / 止める 30%");
  expect(button("Bass シーン2 Fill").textContent).toBe("▶Fill");
});
