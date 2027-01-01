// 見つけた音を、曲のテンポに合わせて聞く: 切り替えは設定で、どの速さで鳴らしたかを、名前の横で言う。
import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { FOUND_SONG } from "./foundScene";
import { choose, openHearing, soundBecomes } from "./hearScene";
import { press } from "./screenSteps";

vi.mock(import("../api"));

beforeEach(async () => {
  serve(view({ project: FOUND_SONG }));
  await renderApp();
});

const sets = () => requests().filter(({ op }) => op === "sound_play_set");
const pace = () => document.querySelector(".found-tempo")?.textContent;
const FOLLOWED = { speed: "followed", from: 174, by: "name", song: 128 } as const;

test("the switch is a setting of the app, and is off at first", async () => {
  await openHearing();
  await choose(/Kick/u);
  const button = screen.getByRole("button", { name: "曲に合わせる" });
  expect(button.getAttribute("aria-pressed")).toBe("false");
  await press("曲に合わせる");
  await settled();
  expect(button.getAttribute("aria-pressed")).toBe("true");
  await press("曲に合わせる");
  await settled();
  expect(button.getAttribute("aria-pressed")).toBe("false");
  expect(sets()).toEqual([
    { op: "sound_play_set", follow_tempo: true },
    { op: "sound_play_set", follow_tempo: false },
  ]);
});

test("the speed of the sound is said beside its name, and not beside the next one", async () => {
  await openHearing({ follow_tempo: true });
  await choose(/Kick/u);
  const own = pace();
  expect(own).toContain("名前 174");
  await press("Kick.wav を鳴らす");
  expect(pace(), "まだ読んでいる").toBe(own);
  await soundBecomes({ state: "playing" }, -6, FOLLOWED);
  expect(pace()).toBe("174 → 128 BPM");
  await choose(/Snare/u);
  expect(pace()).toBe(own);
});

test("a sound that cannot follow says that it plays at its own speed", async () => {
  await openHearing({ follow_tempo: true });
  await choose(/Kick/u);
  await press("Kick.wav を鳴らす");
  await soundBecomes({ state: "playing" }, -6, { speed: "own", why: { reason: "too_long" } });
  expect(pace()).toBe("もとの速さ (長すぎる)");
});
