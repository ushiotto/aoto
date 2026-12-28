// サンプラーの欄: 音を選ぶ・外す、波形の上のハンドル、読み込みの状態。
import { act, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { gripLeft } from "../logic/waveform";
import * as api from "../api";
import { external, lastRequest, live, requests, seen, sent, tellSamples } from "./appHarness";
import { down, hold, move, settled, turnsSent, up } from "./chainHarness";
import {
  drawn,
  face,
  grip,
  KICK,
  loaded,
  openSampler,
  outlinesAsked,
  PAD,
  SAMPLER,
  shape,
  song,
  wave,
} from "./samplerHarness";
import { asset } from "./samplerFixture";

vi.mock(import("../api"));

const list = () => within(face().getByRole("list", { name: "プロジェクトの音声ファイル" }));
const names = () =>
  list()
    .getAllByRole("button")
    .map((button) => button.querySelector("span")?.textContent);

test("a track chooses its sample from the project's files, found by name, and can take it off", async () => {
  const user = await openSampler({ project: song(null), samples: [] });
  expect(face().getByText("音を選ぶまで、このトラックは鳴りません")).toBeDefined();
  await user.click(face().getByRole("button", { name: "音を選ぶ…" }));
  expect(names()).toEqual(["pad.wav", "kick.wav"]);
  await user.keyboard("KICK");
  expect(names()).toEqual(["kick.wav"]);
  await user.click(list().getByRole("button", { name: /kick\.wav/u }));
  expect(lastRequest()).toEqual({
    op: "dispatch",
    command: { type: "track_set_sample", track: { id: 10 }, asset: { id: 40 } },
    ...seen(0),
  });
  expect(await screen.findByText(live("track-set-sample id:10 id:40"))).toBeDefined();
  await drawn();
  // 選んだものをもう 1 度押しても、何も送らない (Undo の段を増やさない)。
  await user.click(list().getByRole("button", { name: /kick\.wav/u }));
  expect(requests()).toHaveLength(1);
  await user.click(face().getByRole("button", { name: "外す" }));
  expect(sent()).toEqual({ type: "track_clear_sample", track: { id: 10 } });
  await settled();
  expect(face().getByText("音を選んでいない")).toBeDefined();
});

test("escape closes the list and gives the focus back; nothing is sent", async () => {
  const user = await openSampler();
  await user.click(face().getByRole("button", { name: "音を選ぶ…" }));
  expect(document.activeElement).toBe(face().getByRole("textbox"));
  await user.keyboard("{Escape}");
  expect(face().queryByRole("textbox")).toBeNull();
  expect(document.activeElement).toBe(face().getByRole("button", { name: "音を選ぶ…" }));
  expect(requests()).toEqual([]);
});

test("the outline is asked for once when the sound is ready, and again only for another content", async () => {
  await openSampler({ samples: [loaded(40, "loading")] });
  await settled();
  expect(outlinesAsked()).toBe(0);
  expect(shape()).toBe("");
  expect(face().getByText(/読み込んでいます/u)).toBeDefined();
  tellSamples({ samples: [loaded(40)] });
  await drawn();
  expect(outlinesAsked()).toBe(1);
  // 値を動かしても、ほかの変更が届いても、尋ね直さない。
  act(() => {
    external({ revision: 1, project: song(40, { smp_start: 0.2 }) }, { op: "show" });
  });
  await settled();
  expect(outlinesAsked()).toBe(1);
  // 同じアセットの中身が替わった: 前の絵を、新しい音のものとして見せない。
  const swapped = { ...song(), assets: [asset(40, "kick.wav", "cc"), PAD] };
  act(() => {
    external({ revision: 2, project: swapped, samples: [loaded(40, "loading")] }, { op: "show" });
  });
  expect(shape()).toBe("");
  tellSamples({ samples: [loaded(40)] });
  await drawn();
  expect(outlinesAsked()).toBe(2);
});

test("a content replaced in one step does not show the old outline while the new one is asked for", async () => {
  await openSampler();
  await drawn();
  const swapped = { ...song(), assets: [asset(40, "kick.wav", "cc"), PAD] };
  act(() => {
    external({ revision: 1, project: swapped }, { op: "show" });
  });
  // 新しい絵が届くまでは、何も描かない。
  expect(shape()).toBe("");
  await drawn();
  expect(outlinesAsked()).toBe(2);
});

test("a drag of the start is one gesture of absolute values, shown at once in the dial too", async () => {
  await openSampler();
  const start = grip("始点");
  down(start, 0);
  move(start, 60);
  await settled();
  move(start, 90);
  up(start, 90);
  await settled();
  const [first, second] = turnsSent();
  expect([first?.values, second?.values]).toEqual(["smp_start=0.2", "smp_start=0.3"]);
  expect(first?.gesture).toBe(second?.gesture);
  expect(first?.gesture).toBeDefined();
  expect(
    face()
      .getByRole("slider", { name: `${SAMPLER} 始点` })
      .getAttribute("aria-valuetext"),
  ).toBe("0.3 (600 ms)");
  expect(start.style.left).toBe(gripLeft(0.3));
});

test("arrows move a handle, finer with shift, and delete puts the default back", async () => {
  const user = await openSampler();
  grip("終点").focus();
  await user.keyboard("{ArrowLeft}{Shift>}{ArrowLeft}{/Shift}{Delete}");
  await settled();
  expect(turnsSent().map(({ values }) => values)).toEqual(["smp_end=0.99", "smp_end=0.989", "smp_end=1"]);
});

test("the loop and its crossfade have handles only while the sound loops", async () => {
  await openSampler();
  expect(face().getAllByRole("slider")).toHaveLength(2);
  act(() => {
    const looped = { smp_loop: "enabled", smp_loop_start: 0.5, smp_loop_fade_ms: 200 } as const;
    external({ revision: 1, project: song(40, looped) }, { op: "show" });
  });
  expect(face().getAllByRole("slider")).toHaveLength(5);
  const fade = grip("ループのクロスフェード");
  // 枠は 2 秒。左へ 30 px = 0.2 秒ぶん、長くなる。
  down(fade, 270);
  move(fade, 240);
  up(fade, 240);
  await settled();
  expect(turnsSent().map(({ values }) => values)).toEqual(["smp_loop_fade_ms=400"]);
});

test("a sample the command line replaces during a drag ends it: no place of the old sound is sent", async () => {
  await openSampler();
  const start = grip("始点");
  down(start, 0);
  move(start, 60);
  await settled();
  act(() => {
    external({ revision: 2, project: song(41, { smp_start: 0.2 }), samples: [loaded(41)] }, { op: "show" });
  });
  move(start, 150);
  up(start, 150);
  await settled();
  expect(turnsSent().map(({ values }) => values)).toEqual(["smp_start=0.2"]);
});

test("a value waiting behind the choice of another sound is not sent to that sound", async () => {
  const user = await openSampler();
  await user.click(face().getByRole("button", { name: "音を選ぶ…" }));
  const deliver = hold();
  await user.click(list().getByRole("button", { name: /pad\.wav/u }));
  const start = grip("始点");
  down(start, 0);
  move(start, 60);
  await deliver();
  expect(turnsSent()).toEqual([]);
  expect(start.style.left).toBe(gripLeft(0));
});

test.each([
  ["missing", "探す…", { op: "asset_locate", asset: { id: 40 }, path: "/tmp/found.wav", ...seen(0) }],
  ["damaged", "確かめ直す", { op: "asset_verify" }],
  ["no_memory", "確かめ直す", { op: "asset_verify" }],
] as const)("a %s sample says so and offers what helps", async (state, label, request) => {
  vi.mocked(api.pickAudioFile).mockResolvedValue("/tmp/found.wav");
  const user = await openSampler({ samples: [loaded(40, state)] });
  expect(face().getByRole("status").className).toBe("error");
  await user.click(face().getByRole("button", { name: label }));
  await settled();
  expect(lastRequest()).toEqual(request);
  // 音が無くても、区間は動かせる。
  expect(wave().querySelectorAll("[role=slider]")).toHaveLength(2);
});

test("a sample over the budget offers another choice, and the missing one leads to the list of files", async () => {
  const user = await openSampler({ samples: [loaded(40, "over_budget")] });
  await user.click(face().getByRole("button", { name: "別の音を選ぶ…" }));
  expect(
    list()
      .getByRole("button", { name: /kick\.wav/u })
      .getAttribute("aria-pressed"),
  ).toBe("true");
  tellSamples({ samples: [loaded(40, "missing")] });
  await user.click(face().getByRole("button", { name: "足りないファイル…" }));
  expect(screen.getByRole("alertdialog", { name: "音声ファイル" })).toBeDefined();
  expect(requests()).toEqual([]);
  expect(KICK.source.name).toBe("kick.wav");
});

test("a file that is no longer the one that was missing is not located, and the panel says why", async () => {
  vi.mocked(api.pickAudioFile).mockResolvedValue("/tmp/found.wav");
  const user = await openSampler({ samples: [loaded(40, "missing")] });
  const swapped = { ...song(), assets: [asset(40, "kick.wav", "cc"), PAD] };
  external({ revision: 1, project: swapped }, { op: "show" }, false);
  await user.click(face().getByRole("button", { name: "探す…" }));
  await settled();
  expect(requests()).toEqual([]);
  expect(face().getByRole("alert").textContent).toContain("別の中身");
});
