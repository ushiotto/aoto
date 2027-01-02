// デバイスチェーンの欄のキー (src/logic/keymap.ts の表の一部)。効くのは、フォーカスのあるつまみ・デバイス・ラック。
import { crossBorder, KNOB_COMMANDS, nudgeDevice, nudgeParam, resetFocused } from "./chainKeys";
import { DELETE, type Operation, type Produces } from "./keyPress";
import { turns, type Arrow } from "./keyTurns";
import type { Direction } from "./trackCommands";

const DIAL = "フォーカスのあるつまみ";
const knob = (way: Arrow, fine: boolean): Produces => ({
  kind: "actions",
  commands: KNOB_COMMANDS,
  build: nudgeParam(way, fine),
});
const DEVICE_OR_RACK = "フォーカスのあるデバイスか、見出しにフォーカスのあるラック";
const shiftHost = (direction: Direction): Produces => ({
  kind: "actions",
  commands: ["device_move", "rack_move"],
  build: nudgeDevice(direction),
});
const cross = (direction: Direction): Produces => ({
  kind: "actions",
  commands: ["device_move"],
  build: crossBorder(direction),
});

export const CHAIN_KEYS = [
  ...turns("param_step", { areas: ["chain", "clip"] }, [
    { way: "left", label: `${DIAL}を 1 刻み下げる (EQ のハンドルでは、周波数)`, produces: knob("left", false) },
    { way: "right", label: `${DIAL}を 1 刻み上げる (EQ のハンドルでは、周波数)`, produces: knob("right", false) },
    { way: "up", label: `${DIAL}を 1 刻み上げる (EQ のハンドルでは、ゲイン)`, produces: knob("up", false) },
    { way: "down", label: `${DIAL}を 1 刻み下げる (EQ のハンドルでは、ゲイン)`, produces: knob("down", false) },
  ]),
  ...turns("param_step_fine", { areas: ["chain", "clip"], held: { shift: true } }, [
    { way: "left", label: `${DIAL}を細かく下げる (EQ のハンドルでは、周波数)`, produces: knob("left", true) },
    { way: "right", label: `${DIAL}を細かく上げる (EQ のハンドルでは、周波数)`, produces: knob("right", true) },
    { way: "up", label: `${DIAL}を細かく上げる (EQ のハンドルでは、ゲイン)`, produces: knob("up", true) },
    { way: "down", label: `${DIAL}を細かく下げる (EQ のハンドルでは、ゲイン)`, produces: knob("down", true) },
  ]),
  {
    id: "param_reset",
    label: "フォーカスのあるつまみを既定値に戻す",
    chords: DELETE,
    areas: ["chain", "clip"],
    repeat: false,
    produces: { kind: "actions", commands: KNOB_COMMANDS, build: resetFocused },
  },
  ...turns("device_shift", { areas: ["chain"], held: { meta: true } }, [
    { way: "up", label: `${DEVICE_OR_RACK}を、1 つ前へ動かす`, produces: shiftHost(-1) },
    { way: "down", label: `${DEVICE_OR_RACK}を、1 つうしろへ動かす`, produces: shiftHost(1) },
  ]),
  ...turns("device_cross", { areas: ["chain"], held: { meta: true, shift: true } }, [
    {
      way: "up",
      label: "フォーカスのあるデバイスに、ラックの境を前へ 1 つ越えさせる (入れる・移す・出す)",
      produces: cross(-1),
    },
    {
      way: "down",
      label: "フォーカスのあるデバイスに、ラックの境をうしろへ 1 つ越えさせる (入れる・移す・出す)",
      produces: cross(1),
    },
  ]),
] as const satisfies readonly Operation[];
