// オーディオクリップの欄と、空のスロットの欄: 値の動かし方、音の置き方、状態、キーボードだけの操作。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { gripLeft } from "../logic/waveform";
import * as api from "../api";
import { lastRequest, live, requests, seen } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { changed, commandsSent, face, grip, openClip, openEmpty, picker, sentAll, song } from "./clipHarness";
import { scrollIntoView } from "./scrolling";

vi.mock(import("../api"));

const AT = { track: { id: 90 }, scene: { clip: 51 } };
/** 波形の上のハンドルの名前。 */
const names = () =>
  within(face().getByRole("figure"))
    .getAllByRole("slider")
    .map((handle) => handle.getAttribute("aria-label")?.replace("Loops Break ", ""));
const SLOT = { track: { id: 90 }, scene: { id: 2 } };
beforeEach(() => {
  vi.mocked(api.pickAudioFile).mockReset().mockResolvedValue("/tmp/found.wav");
});

test("a sound of the project is put into the empty slot, and the slot then shows its clip", async () => {
  const user = await openEmpty();
  await user.click(picker().getByRole("button", { name: /pad\.wav/u }));
  expect(lastRequest()).toEqual({
    op: "dispatch",
    command: { type: "clip_set_audio", ...SLOT, asset: { id: 72 }, name: null },
    ...seen(0),
  });
  await settled();
  expect(face().getByRole("figure")).toBeDefined();
  expect(screen.getByText(live("clip-set-audio id:90 id:2 id:72"))).toBeDefined();
});

test("a WAV is imported straight into the empty slot with one request", async () => {
  const user = await openEmpty();
  await user.click(picker().getByRole("button", { name: "取り込む…" }));
  await settled();
  expect(requests()).toEqual([
    { op: "asset_import", into: { type: "slot", ...SLOT }, path: "/tmp/found.wav", ...seen(0) },
  ]);
  expect(screen.getByText(live("asset-import /tmp/found.wav --track id:90 --scene id:2"))).toBeDefined();
});

test("a drag of the region start is one gesture that sends the whole region in frames", async () => {
  await openClip();
  const start = grip("区間の始点");
  down(start, 0);
  move(start, 60);
  await settled();
  move(start, 90);
  up(start, 90);
  await settled();
  expect(commandsSent()).toEqual([
    { type: "clip_set_region", ...AT, start: 9600, end: 48_000 },
    { type: "clip_set_region", ...AT, start: 14_400, end: 48_000 },
  ]);
  const [first, second] = sentAll();
  expect(first?.gesture).toBeDefined();
  expect(first?.gesture).toBe(second?.gesture);
  expect(start.style.left).toBe(gripLeft(0.3));
  expect(start.getAttribute("aria-valuetext")).toBe("300 ms (フレーム 14400)");
});

test("the two edges of the region, moved by key right after each other, are two gestures", async () => {
  const user = await openClip();
  grip("区間の始点").focus();
  await user.keyboard("{ArrowRight}{ArrowRight}");
  grip("区間の終点").focus();
  await user.keyboard("{ArrowLeft}");
  await settled();
  const [one, two, three] = sentAll();
  expect(one?.gesture).toBe(two?.gesture);
  expect(three?.gesture).not.toBe(two?.gesture);
  // 終点は、動かしたばかりの始点を戻さない。
  expect(three?.command).toEqual({ type: "clip_set_region", ...AT, start: 960, end: 47_520 });
});

test("the loop has handles only while the clip loops; the fade at the end only while it does not", async () => {
  const user = await openClip();
  expect(names()).toEqual(["区間の始点", "区間の終点", "鳴り始め", "フェードイン", "フェードアウト"]);
  await user.click(face().getByRole("button", { name: "ループ" }));
  expect(commandsSent()).toEqual([{ type: "clip_set_loop_enabled", ...AT, enabled: true }]);
  await settled();
  expect(names()).toEqual([
    "区間の始点",
    "区間の終点",
    "鳴り始め",
    "ループの始点",
    "ループの終点",
    "フェードイン",
    "ループのクロスフェード",
  ]);
  await user.click(face().getByRole("button", { name: "ループ" }));
  expect(commandsSent().at(-1)).toMatchObject({ enabled: false });
});

test("a fade is drawn out of the end, and gain, transpose and fine are dials", async () => {
  const user = await openClip();
  const out = grip("フェードアウト");
  down(out, 300);
  move(out, 240);
  up(out, 240);
  await settled();
  expect(commandsSent()).toEqual([{ type: "clip_set_sound", ...AT, param: "fade_out_ms", value: 200 }]);
  face().getByRole("slider", { name: "Loops Break Transp" }).focus();
  await user.keyboard("{ArrowUp}{Shift>}{ArrowUp}{/Shift}{Delete}");
  await settled();
  expect(commandsSent().slice(1)).toEqual(
    [1, 1.1, 0].map((value) => ({
      type: "clip_set_sound",
      track: AT.track,
      scene: AT.scene,
      param: "transpose",
      value,
    })),
  );
  face().getByRole("slider", { name: "Loops Break Gain" }).focus();
  await user.keyboard("{Enter}-6{Enter}");
  await settled();
  expect(commandsSent().at(-1)).toEqual({ type: "clip_set_sound", ...AT, param: "gain_db", value: -6 });
});

test("the whole way works from the keyboard: choose the slot, find a sound, put it, move its start", async () => {
  const user = await openClip();
  screen.getByRole("main").focus();
  await user.keyboard("{ArrowDown}");
  picker().getByRole("textbox").focus();
  await user.keyboard("PAD{Tab}{Enter}");
  await settled();
  expect(commandsSent()).toEqual([{ type: "clip_set_audio", ...SLOT, asset: { id: 72 }, name: null }]);
  // 選ぶ欄は、置いたクリップの欄に替わった。フォーカスは、その欄にある。
  expect(document.activeElement).toBe(screen.getByRole("region", { name: "Loops Break の音" }));
  grip("鳴り始め").focus();
  await user.keyboard("{ArrowRight}");
  await settled();
  expect(commandsSent().at(-1)).toEqual({
    type: "clip_set_start",
    track: { id: 90 },
    scene: { clip: 60 },
    frame: 480,
  });
});

test("a slot chosen with the arrows is brought into view, once", async () => {
  const user = await openClip();
  scrollIntoView.mockClear();
  screen.getByRole("main").focus();
  await user.keyboard("{ArrowDown}");
  expect(scrollIntoView.mock.contexts).toEqual([document.querySelector(".clip.selected")]);
});

test("choosing an empty slot with the keyboard does not take the focus from the grid", async () => {
  const user = await openClip();
  screen.getByRole("main").focus();
  await user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(screen.getByRole("main"));
  await user.keyboard("{ArrowUp}");
  expect(face().getByRole("figure")).toBeDefined();
});

test("the audio track button adds an audio track, named by its number", async () => {
  const user = await openClip();
  await user.click(screen.getByRole("button", { name: "+ Audio" }));
  expect(commandsSent()).toEqual([{ type: "audio_track_add", name: "Audio 2" }]);
});

test("a drag ends when its clip is deleted, and nothing more is sent", async () => {
  await openClip();
  const start = grip("鳴り始め");
  down(start, 0);
  move(start, 60);
  await settled();
  changed(3, { project: song({}, null) });
  move(start, 150);
  up(start, 150);
  await settled();
  expect(commandsSent()).toEqual([{ type: "clip_set_start", ...AT, frame: 9600 }]);
});
