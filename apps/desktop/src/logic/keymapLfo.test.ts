// LFO のつまみのキーは、フォーカスのあるつまみの値だけを動かす。Delete で外れるのは、先だけ。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { lfoSong, PAN } from "../test/lfoFixtures";
import { commandsOf } from "./action";
import { resolve } from "../test/defaultKeys";
import type { LfoPart } from "./lfo";

const project = lfoSong();
const state = { view: view({ project }), selected: { track: 10, scene: 1 }, lifted: null };
const PHASE: LfoPart = { track: 10, lfo: 30, part: "phase" };
const DEPTH: LfoPart = { track: 10, lfo: 30, part: "depth", target: PAN };
const PLAIN = { metaKey: false, shiftKey: false, altKey: false, ctrlKey: false, isComposing: false, repeat: false };

function sent(key: string, lfo: LfoPart, more: object = {}) {
  const effect = resolve(
    { key, ...PLAIN, ...more },
    { area: "lfo", field: null, note: null, lfo, local: [] },
    state,
  )?.effect;
  return effect?.kind === "actions" ? effect.actions.flatMap((action) => commandsOf(action, project)) : [];
}

test("arrows move the depth or the phase under the focus, ⇧ finely", () => {
  expect(sent("ArrowRight", DEPTH)).toMatchObject([{ type: "lfo_set_depth", depth: -0.45 }]);
  expect(sent("ArrowDown", DEPTH, { shiftKey: true })).toMatchObject([{ type: "lfo_set_depth", depth: -0.51 }]);
  expect(sent("ArrowUp", PHASE, { repeat: true })).toMatchObject([{ type: "lfo_set_phase", phase: 0.05 }]);
});

test("delete unmaps the target; on the phase it does nothing, and it never repeats", () => {
  expect(sent("Delete", DEPTH)).toMatchObject([{ type: "lfo_clear_target", target: { param: "pan" } }]);
  expect(sent("Backspace", PHASE)).toEqual([]);
  expect(sent("Delete", DEPTH, { repeat: true })).toEqual([]);
});
