// 音を探す欄と、次に押したものの持ち主 (src/logic/pressOwner.ts)。欄は、トラックの欄と同じところに出るので、LFO の Map は終わる。
// 探す欄は割り当ての先ではないので、割り当てを待つあいだも、いつもどおり打てる。
import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { renderApp } from "./appHarness";
import { settled } from "./chainHarness";
import { openStrip } from "./lfoScreens";
import { lowWindow } from "./lowWindow";
import { button, cliLearns, key, kinds, LOUDER, MAP, pressOn, serveLfos } from "./pressHarness";
import { press as open } from "./screenSteps";
import { openSounds, searchBox, typeWords } from "./soundScene";

vi.mock(import("../api"));

beforeEach(() => {
  serveLfos();
});

const pickable = () => document.querySelectorAll(".pickable").length;
const sounds = () => screen.queryByRole("region", { name: "音を探す" });
/** 欄で使うキーを押す。どれが欄に届いたか。 */
const typing = () => ["Backspace", "ArrowLeft", "k", "Enter"].map((name) => key(name));
const words = () => searchBox().getAttribute("value");
const escape = async () => {
  key("Escape");
  await settled();
};

test("the Map ends when the sounds take the place of the track, and the next press only edits", async () => {
  await renderApp();
  await openStrip();
  await open(MAP);
  expect(pickable()).toBeGreaterThan(0);
  await openSounds();
  expect(pickable()).toBe(0);
  const before = kinds();
  pressOn(button(LOUDER));
  await settled();
  expect(kinds().slice(before.length)).toEqual(["track_set_mix"]);
  // 欄を戻しても、Map は続いていない。
  await openStrip();
  expect(pickable()).toBe(0);
});

test("beside the track the sounds do not end the Map: they are searched as ever, and Escape ends the Map first", async () => {
  lowWindow.widen("wide");
  await renderApp();
  await openStrip();
  await openSounds();
  const usual = typing();
  await open(MAP);
  expect(pickable()).toBeGreaterThan(0);
  expect(typing()).toEqual(usual);
  await typeWords("kick");
  expect(words()).toBe("kick");
  expect(pickable()).toBeGreaterThan(0);
  await escape();
  expect(pickable()).toBe(0);
  expect(words()).toBe("kick");
  expect(sounds()).not.toBeNull();
});

test("while MIDI waits, the search is typed as ever; Escape ends the wait first, then clears the words, then closes", async () => {
  await renderApp();
  await openSounds();
  const usual = typing();
  expect(usual.slice(0, 3)).toEqual([true, true, true]);
  cliLearns();
  await typeWords("kick");
  expect(typing()).toEqual(usual);
  expect(words()).toBe("kick");
  expect(kinds()).not.toContain("midi_learn");
  await escape();
  expect(kinds().filter((kind) => kind === "midi_learn")).toHaveLength(1);
  expect(document.body.classList.contains("mapping")).toBe(false);
  expect(words()).toBe("kick");
  await escape();
  expect(words()).toBe("");
  expect(sounds()).not.toBeNull();
  await escape();
  expect(sounds()).toBeNull();
});
