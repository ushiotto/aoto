import { expect, test } from "vitest";
import { fullChain, project, view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import { commandsOf } from "./action";
import type { Focus, Press } from "./keyPress";
import { CHAIN_KEYS } from "./keymapChain";

const { crush, gain } = fullChain();
const song = project();
const STATE = { view: view({ project: song }), selected: null, lifted: null };
const IDLE = { metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, isComposing: false, repeat: false };

/** デバイスチェーンの欄で押したときの、操作の名前と、送るもの。 */
function pressed(key: string, held: Partial<Press>, focus: Partial<Focus>) {
  const found = resolve(
    { key, ...IDLE, ...held },
    { area: "chain", field: null, note: null, local: [], ...focus },
    STATE,
  );
  const actions = found?.effect?.kind === "actions" ? found.effect.actions : [];
  return [found?.id, actions.flatMap((action) => commandsOf(action, song))];
}

test("each arrow is a row of its own on a dial, and shift makes the step fine", () => {
  const dial = { owner: gain.id, params: ["gain_db"] } as const;
  expect(pressed("ArrowLeft", {}, dial)).toMatchObject(["param_step_left", [{ value: -1 }]]);
  expect(pressed("ArrowUp", {}, dial)).toMatchObject(["param_step_up", [{ value: 1 }]]);
  expect(pressed("ArrowRight", { shiftKey: true }, dial)).toMatchObject(["param_step_fine_right", [{ value: 0.1 }]]);
});

test("command and an arrow move the device, one row for each direction", () => {
  const device = { owner: crush.id };
  expect(pressed("ArrowUp", { metaKey: true }, device)).toMatchObject(["device_shift_up", [{ position: 2 }]]);
  expect(pressed("ArrowDown", { metaKey: true }, device)).toMatchObject(["device_shift_down", [{ position: 4 }]]);
});

test("the keys of the chain never work outside it, but for the dials of an audio clip", () => {
  expect(new Set(CHAIN_KEYS.flatMap(({ areas }) => areas))).toEqual(new Set(["chain", "clip"]));
});
