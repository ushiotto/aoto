// 1 度の押しは、押し下げたときに決まった 1 人 (編集、LFO の Map、MIDI の割り当て) だけに届く。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { external, holdNextAnswer, renderApp, requests } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { HOLD, lfo, lfoSong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";
import {
  button,
  cliLearns,
  dial,
  key,
  kinds,
  learned,
  LOUDER,
  MAP,
  midi,
  press,
  pressOn,
  serveLfos,
  waitedAlready,
} from "./pressHarness";
import { press as open } from "./screenSteps";

vi.mock(import("../api"));

beforeEach(() => {
  serveLfos();
});

const CUTOFF = "Bass 4 Filter Cutoff";
const pickable = () => document.querySelectorAll(".pickable").length;
const mapping = () => document.body.classList.contains("mapping");
async function opened() {
  await renderApp();
  await openStrip();
}

test("while the stop of MIDI is unanswered, a press goes to nobody; then it goes to the Map alone", async () => {
  await opened();
  await open("音声の設定");
  await open("Map");
  cliLearns();
  const release = holdNextAnswer();
  await open(MAP);
  pressOn(button(LOUDER));
  await settled();
  expect(kinds()).toEqual(["midi_learn"]);
  release();
  await settled();
  expect(kinds()).toEqual(["midi_learn"]);
  pressOn(button(LOUDER));
  await settled();
  expect(kinds()).toEqual(["midi_learn", "lfo_set_depth"]);
});

test("a refused stop gives the press back to MIDI", async () => {
  await opened();
  cliLearns();
  midi.refusing = true;
  await open(MAP);
  await settled();
  expect([mapping(), pickable()]).toEqual([true, 0]);
  pressOn(button(LOUDER));
  await settled();
  expect(kinds()).toEqual(["midi_learn", "midi_learn"]);
});

test("a learn that the CLI begins ends the Map with the settings closed, says so, and can be stopped", async () => {
  await opened();
  await open(MAP);
  cliLearns();
  expect([mapping(), pickable()]).toEqual([true, 0]);
  expect(screen.getByText(/LFO の Map は終えた。/u)).toBeTruthy();
  pressOn(button(LOUDER));
  await settled();
  expect(requests()).toMatchObject([{ op: "midi_learn", target: { param: "volume_db" } }]);
  await open("やめる");
  await settled();
  expect(mapping()).toBe(false);
  cliLearns();
  key("Escape");
  await settled();
  expect(mapping()).toBe(false);
  cliLearns();
  learned();
  expect(mapping()).toBe(false);
});

test("a wait that was on before the screen began is known", async () => {
  waitedAlready();
  await renderApp();
  await settled();
  expect(mapping()).toBe(true);
});

test("in Map, the keys of a marked knob do not turn it, and Enter chooses it", async () => {
  await opened();
  await open("Bass 4 Filter");
  await open(MAP);
  dial(CUTOFF).focus();
  key("ArrowRight");
  key("ArrowUp", { shiftKey: true });
  key("Delete");
  key("F2");
  await settled();
  expect(requests()).toEqual([]);
  expect(screen.queryByRole("textbox", { name: `${CUTOFF} の新しい値` })).toBeNull();
  dial("Bass 4 Filter Resonance").focus();
  expect(key("Enter")).toBe(false);
  key("Enter", { repeat: true });
  await settled();
  expect(requests()).toMatchObject([{ command: { type: "lfo_set_depth", target: { param: "resonance" } } }]);
});

test("an arrow held when the Map ends does not go on to turn the knob", async () => {
  await opened();
  await open("Bass 4 Filter");
  await open(MAP);
  dial(CUTOFF).focus();
  key("ArrowRight");
  key("Escape");
  key("ArrowRight", { repeat: true });
  await settled();
  expect(requests()).toEqual([]);
  key("ArrowRight");
  await settled();
  expect(kinds()).toEqual(["device_set_param"]);
});

test("an arrow held on a chip that the CLI removes does not go on to its neighbour", async () => {
  await opened();
  dial("LFO 1 が 4 Filter Cutoff を動かす量").focus();
  key("ArrowRight");
  await settled();
  act(() => {
    external({ project: lfoSong([lfo({ targets: lfo().targets.slice(1) }), HOLD]), revision: 9 }, { op: "show" });
  });
  expect(document.activeElement).toBe(dial("LFO 1 が パン を動かす量"));
  key("ArrowRight", { repeat: true });
  await settled();
  expect(requests()).toHaveLength(1);
  key("ArrowRight");
  await settled();
  expect(requests()).toHaveLength(2);
});

test("a press that began in the Map does nothing when the Map ends before it is let go", async () => {
  await opened();
  await open(MAP);
  press.down(button(LOUDER));
  key("Escape");
  press.up(button(LOUDER));
  await settled();
  expect(requests()).toEqual([]);
  pressOn(button(LOUDER));
  await settled();
  expect(kinds()).toEqual(["track_set_mix"]);
});

test("in Map, neither a drag nor ⌥ nor a double click turns a marked knob", async () => {
  await opened();
  await open("Bass 4 Filter");
  await open(MAP);
  down(dial(CUTOFF), 100);
  move(dial(CUTOFF), 160);
  up(dial(CUTOFF), 160);
  press.down(dial(CUTOFF), { altKey: true });
  fireEvent.doubleClick(dial(CUTOFF));
  await settled();
  expect(requests()).toEqual([]);
  expect(dial(CUTOFF).classList.contains("dragging")).toBe(false);
});

test("what the field shows, left as it is, sends nothing: the value keeps what the field rounds away", async () => {
  serveLfos(lfoSong([lfo({ rate: { beats: 1 / 3 }, phase: 0.123456 }), HOLD]));
  await opened();
  fireEvent.change(screen.getByRole("combobox", { name: "LFO 1 の速さ" }), { target: { value: "beats" } });
  key("Enter");
  await settled();
  expect(requests()).toEqual([]);
  // 単位を替えたときは、出ている文字が案なので、そのまま確定できる。
  fireEvent.change(screen.getByRole("combobox", { name: "LFO 1 の速さ" }), { target: { value: "hz" } });
  key("Enter");
  await settled();
  expect(requests()).toMatchObject([{ command: { type: "lfo_set_rate", rate: { hz: 6 } } }]);
  fireEvent.doubleClick(dial("LFO 1 の始まり"));
  key("Enter");
  await settled();
  expect(requests()).toHaveLength(1);
});
