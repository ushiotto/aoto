import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { eqDevice, saturatorDevice } from "../test/deviceFixtures";
import { bus, fullChain, project, track } from "../test/fixtures";
import { resetKnobs, setKnob, settled, stepKnob } from "./knobAction";
import { holding } from "./held";
import { clipKey, sendKey, type Owner } from "./owner";
import type { KnobParam } from "./chain";
import { commandOf } from "../test/onlyCommand";

const { gain } = fullChain();
const room = bus("return");
const hall = bus("return", { id: 21, name: "Hall" });
const devices = [gain, eqDevice(), saturatorDevice()];
const sends = [
  { to: 20, level_db: -6, pre: false },
  { to: 21, level_db: 6, pre: true },
];
const song = project({ tracks: [track({ devices, sends }), track({ id: 11 }), room, hall] });
const SEND = sendKey(10, 20);

const stepped = (owner: Owner, param: KnobParam, direction: 1 | -1, fine: boolean) => (now: typeof song) =>
  commandOf(stepKnob(holding(now, owner), param, direction, fine), now);
const reset = (owner: Owner, param: KnobParam) => commandOf(resetKnobs(holding(song, owner), [param]), song);

test("a step is taken from the value at the time it is sent, and stops at the ends", () => {
  expect(stepped(SEND, "level_db", 1, false)(song)).toMatchObject({ level_db: -5 });
  expect(stepped(SEND, "level_db", -1, true)(song)).toMatchObject({ level_db: -6.1 });
  expect(stepped(sendKey(10, 21), "level_db", 1, false)(song)).toBeNull();
  expect(stepped(sendKey(11, 20), "level_db", 1, false)(song)).toBeNull();
  expect(stepped(gain.id, "gain_db", 1, false)(song)).toMatchObject({ value: 1 });
  const loudest = project({ tracks: [track({ gain_db: 24 })] });
  expect(stepped(gain.id, "gain_db", 1, false)(loudest)).toBeNull();
});

test("resetting gives the value a new device or send has", () => {
  expect(reset(SEND, "level_db")).toMatchObject({ type: "send_set", level_db: 0 });
  expect(reset(1006, "eq_low_cut_hz")).toMatchObject({ value: 80 });
  expect(reset(1006, "eq_low_cut_q")).toMatchObject({ value: 0.70710677 });
  // 数でない値と、もう無いもの。
  expect(reset(1006, "eq_low_cut")).toBeNull();
  expect(reset(sendKey(11, 20), "level_db")).toBeNull();
});

test("a value decided on a sound is not set on the one that replaced it; at the end there is just nothing to do", () => {
  const playing = (asset: number) =>
    project({ tracks: [loops([audioClip({ id: 51, asset })])], assets: [BREAK, { ...BREAK, id: 71 }] });
  const louder = setKnob(holding(playing(70), clipKey(51)), "clip_gain_db", 3);
  expect(settled(louder, playing(70)).setting?.values).toEqual([{ param: "clip_gain_db", value: 3 }]);
  expect(settled(louder, playing(71))).toEqual({ setting: null, otherwise: null });
  expect(settled(stepKnob(holding(song, sendKey(10, 21)), "level_db", 1, false), song)).toEqual({
    setting: null,
    otherwise: "nothing",
  });
});
