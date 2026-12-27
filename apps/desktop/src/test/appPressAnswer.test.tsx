// 待ちをやめる依頼の答えと、状態の知らせは、どちらが先に届いても、頼んだ LFO の Map が始まる。
import { beforeEach, expect, test, vi } from "vitest";
import { holdNextAnswer, renderApp } from "./appHarness";
import { settled } from "./chainHarness";
import { openStrip } from "./lfoScreens";
import { cliLearns, kinds, learnedUnheard, MAP, midi, serveLfos, tellMidi } from "./pressHarness";
import { press as open } from "./screenSteps";

vi.mock(import("../api"));

beforeEach(() => {
  serveLfos();
});

const pickable = () => document.querySelectorAll(".pickable").length;
const mapping = () => document.body.classList.contains("mapping");
async function opened() {
  await renderApp();
  await openStrip();
}

test("the answer to the stop brings the state with it: the Map begins before the notice, and stays after it", async () => {
  await opened();
  cliLearns();
  await open(MAP);
  await settled();
  expect([mapping(), pickable()]).toEqual([false, 8]);
  tellMidi(midi.status);
  expect([mapping(), pickable()]).toEqual([false, 8]);
});

test("a wait found to be over when the stop is about to be sent lets the Map begin", async () => {
  await opened();
  await open("音声の設定");
  await open("MIDI");
  cliLearns();
  const release = holdNextAnswer();
  learnedUnheard();
  await open("Keys");
  await open(MAP);
  release();
  await settled();
  // やめる依頼は、もう要らないので送らない。
  expect(kinds()).toEqual(["midi_set"]);
  expect([mapping(), pickable()]).toEqual([false, 8]);
  tellMidi(midi.status);
  expect(pickable()).toBe(8);
});
