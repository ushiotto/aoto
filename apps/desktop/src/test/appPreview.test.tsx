// 見つけた音を、取り込む前に聞く。鳴るのは、いつも選んでいる音で、0 dB を超える音は、もう 1 度頼むまで鳴らない。
import { act, fireEvent, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { REST_MS, TWICE_MS } from "../logic/preview";
import { renderApp, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { FOUND_SONG } from "./foundScene";
import {
  choose,
  heard,
  list,
  loseOutput,
  openHearing,
  pathOf,
  refusePlaying,
  soundBecomes,
  startRecording,
  tellPreview,
} from "./hearScene";
import { press } from "./screenSteps";

vi.mock(import("../api"));

beforeEach(async () => {
  serve(view({ project: FOUND_SONG }));
  await renderApp();
});
afterEach(() => {
  vi.useRealTimers();
});

const key = async (name: string) => {
  fireEvent.keyDown(list(), { key: name });
  await settled();
};
const said = () => document.querySelector(".found-sound p.error")?.textContent;
const playButton = () => screen.getByRole("button", { name: "Kick.wav を鳴らす" });
const peak = () => document.querySelector(".found-head output")?.textContent;
/** 時計を止めたまま、下の音を選ぶ。 */
const down = () =>
  act(async () => {
    fireEvent.keyDown(list(), { key: "ArrowDown" });
    await vi.advanceTimersByTimeAsync(0);
  });
/** 時計を止めたまま、キーを押して、選び替えるのが止まったと見なすまで待つ。 */
const thenRest = async (name: string) => {
  fireEvent.keyDown(list(), { key: name });
  await act(() => vi.advanceTimersByTimeAsync(REST_MS));
};
/** 押して、答えを待つ。 */
const click = async (name: string) => {
  await press(name);
  await settled();
};
/** 時計だけを進められるようにする。 */
const holdClock = () => vi.useFakeTimers({ toFake: ["Date"] });
const PASSED = { state: "playing" } as const;

test("the chosen sound is heard and stopped with a button and with keys, and the list keeps the focus", async () => {
  await openHearing();
  await choose(/Kick/u);
  expect(heard(), "選んだだけでは鳴らない").toEqual([]);
  await click("Kick.wav を鳴らす");
  await soundBecomes(PASSED, -6);
  await click("Kick.wav を止める");
  act(() => {
    list().focus();
  });
  await key("ArrowRight");
  await key("ArrowRight");
  await key("ArrowLeft");
  expect(heard()).toEqual(["Kick", "stop", "Kick", "Kick", "stop"]);
  expect(document.activeElement).toBe(list());
});

test("another sound, or closing the panel, ends the sound that plays, and only that one", async () => {
  await openHearing();
  await choose(/Kick/u);
  await click("Kick.wav を鳴らす");
  await choose(/Snare/u);
  expect(heard()).toEqual(["Kick", "stop"]);
  await choose(/Tom/u);
  expect(heard(), "鳴っていなければ、何も送らない").toHaveLength(2);
  await click("Tom.wav を鳴らす");
  await click("音を探す欄を閉じる");
  expect(heard()).toEqual(["Kick", "stop", "Tom", "stop"]);
});

test("with hearing on choosing, a click plays at once and the sound before it is not stopped after it", async () => {
  await openHearing({ on_choosing: true });
  await choose(/Kick/u);
  await choose(/Snare/u);
  expect(heard()).toEqual(["Kick", "Snare"]);
});

test("with hearing on choosing, the arrows play only where they come to rest", async () => {
  await openHearing({ on_choosing: true });
  await choose(/Kick/u);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await down();
  await act(() => vi.advanceTimersByTimeAsync(REST_MS - 10));
  await down();
  await act(() => vi.advanceTimersByTimeAsync(REST_MS - 10));
  expect(heard(), "離れた音は、止まる").toEqual(["Kick", "stop"]);
  await act(() => vi.advanceTimersByTimeAsync(10));
  expect(heard()).toEqual(["Kick", "stop", "Tom"]);
  await down();
  await act(() => vi.advanceTimersByTimeAsync(REST_MS));
  expect(heard(), "端では、鳴らし直さない").toHaveLength(3);
});

test("a key that plays or stops takes the place of the sound that waits for the arrows to rest", async () => {
  await openHearing({ on_choosing: true });
  await choose(/Kick/u);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await down();
  await thenRest("ArrowRight");
  expect(heard()).toEqual(["Kick", "stop", "Snare"]);
  await down();
  await thenRest("ArrowLeft");
  expect(heard().slice(3), "止めたら、あとから鳴り出さない").toEqual(["stop", "stop"]);
});

test("choosing the same sound again is not an answer to that it was too loud", async () => {
  holdClock();
  await openHearing({ on_choosing: true });
  await choose(/Kick/u);
  await soundBecomes({ state: "too_loud" }, 40);
  vi.setSystemTime(Date.now() + TWICE_MS);
  await choose(/Kick/u);
  expect(heard()).toEqual(["Kick", "Kick"]);
});

test("a sound over 0 dB is played as it is only after the panel said so, by a later press", async () => {
  holdClock();
  await openHearing({ on_choosing: true });
  await choose(/Kick/u);
  await soundBecomes({ state: "too_loud" }, 40);
  expect(said()).toBe("0 dB を超えるので止めました。もう 1 度押すと、このまま鳴らします");
  // 続けて 2 度押しただけなら、まだ、手前で止める。
  vi.setSystemTime(Date.now() + TWICE_MS - 1);
  fireEvent.click(playButton());
  await settled();
  await soundBecomes({ state: "too_loud" }, 40);
  vi.setSystemTime(Date.now() + TWICE_MS);
  await click("Kick.wav を鳴らす");
  expect(heard()).toEqual(["Kick", "Kick", "over Kick"]);
  // 1 度頼めば、選んでいるあいだは続く。大きくしたら、もう 1 度聞く。
  await key("ArrowRight");
  await click("取り込む前の音を鳴らす大きさを上げる");
  await key("ArrowRight");
  expect(heard().slice(3)).toEqual(["over Kick", { level: -9, choosing: undefined }, "Kick"]);
  // 離れて戻っても、続きにしない。画面がひとりでに鳴らすときも、手前で止める。
  await choose(/Snare/u);
  await choose(/Kick/u);
  expect(heard().slice(6)).toEqual(["Snare", "Kick"]);
});

test("a refusal says why, and what cannot be heard now cannot be pressed", async () => {
  await openHearing();
  await choose(/Kick/u);
  refusePlaying({ kind: "sound_gone", message: `${pathOf("Kick")}: gone` });
  await click("Kick.wav を鳴らす");
  expect(said()).toContain("ファイル");
  await loseOutput();
  expect(said()).toContain("音声の出力が動いていない");
  expect(playButton()).toHaveProperty("disabled", true);
  await key("ArrowRight");
  expect(heard()).toEqual(["Kick"]);
});

test("the level and hearing on choosing are settings of the app", async () => {
  await openHearing({ level_db: -2 });
  await choose(/Kick/u);
  await click("取り込む前の音を鳴らす大きさを上げる");
  await click("取り込む前の音を鳴らす大きさを上げる");
  await click("取り込む前の音を鳴らす大きさを下げる");
  await click("選んだら鳴らす");
  expect(heard()).toEqual([
    { level: 0, choosing: undefined },
    { level: -3, choosing: undefined },
    { level: undefined, choosing: true },
  ]);
  expect(screen.getByRole("button", { name: "選んだら鳴らす" }).getAttribute("aria-pressed")).toBe("true");
});

test("the peak follows the meters of the sound that plays", async () => {
  await openHearing();
  await choose(/Kick/u);
  await click("Kick.wav を鳴らす");
  await soundBecomes(PASSED, -6);
  expect(peak()).toBe("ピーク -6.0 dB");
  const loud = { seconds: 1, peak_db: 6, samples_over_0db: 1200, gaps: 2 };
  await tellPreview({ turn: 1, ...loud });
  expect(peak()).toBe("ピーク +6.0 dB、0 dB 超え 1,200、途切れ 2 回");
  await tellPreview({ turn: 9, ...loud });
  expect(peak(), "ほかの頼みのメーターは見ない").toBe("ピーク -6.0 dB");
});

test("nothing is heard while a take is recorded", async () => {
  await openHearing({ on_choosing: true });
  startRecording();
  await choose(/Kick/u);
  expect(said()).toContain("録音しているあいだ");
  expect(playButton()).toHaveProperty("disabled", true);
  expect(heard()).toEqual([]);
});
