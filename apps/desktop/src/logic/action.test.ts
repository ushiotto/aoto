import { expect, expectTypeOf, test } from "vitest";
import { project } from "../test/fixtures";
import type { Command } from "../types";
import {
  commandsOf,
  isFromNow,
  refusedBy,
  type Intent,
  type IntentCommand,
  type ScreenCommand,
  type SentCommand,
} from "./action";
import { tempoAtStart } from "./timed";

const faster: Intent = (now) => ({ type: "tempo_set", bpm: tempoAtStart(now) + 1 });
const gone: Intent = () => null;
interface Setting<P> {
  type: "device_set_param";
  track: { id: number };
  device: { id: number };
  param: P;
  value: number;
}

test("a fixed command is itself, an intent is resolved against the project it is given", () => {
  const undo: ScreenCommand = { type: "undo" };
  expect(commandsOf(undo, project())).toEqual([undo]);
  expect(commandsOf(faster, project({ tempo: 120 }))).toEqual([{ type: "tempo_set", bpm: 121 }]);
  expect(commandsOf(faster, project({ tempo: 121 }))).toEqual([{ type: "tempo_set", bpm: 122 }]);
  expect(commandsOf(gone, project())).toEqual([]);
  expect(commandsOf({ together: [undo, undo] }, project())).toEqual([undo, undo]);
  expect(commandsOf({ alone: undo }, project())).toEqual([undo]);
  expect(commandsOf({ alone: faster }, project({ tempo: 120 }))).toEqual([{ type: "tempo_set", bpm: 121 }]);
});

test("the screen can only address things by id: a number does not type-check", () => {
  // どの SentCommand も、そのまま Command として送れる。部品が作れる ScreenCommand は、その一部。
  expectTypeOf<SentCommand>().toExtend<Command>();
  expectTypeOf<SentCommand["type"]>().toEqualTypeOf<Command["type"]>();
  // ドラムのパッドも、パッドのパラメータも、ID で指す。
  type OnPad<P> = Omit<Setting<"pad_pan">, "device"> & { device: { pad: P } };
  expectTypeOf<OnPad<{ id: number }>>().toExtend<ScreenCommand>();
  expectTypeOf<OnPad<number>>().toExtend<Command>();
  expectTypeOf<OnPad<number>>().not.toExtend<SentCommand>();
  expectTypeOf<{ type: "pad_remove"; track: { id: number }; pad: { id: number } }>().toExtend<ScreenCommand>();
  expectTypeOf<{ type: "pad_remove"; track: { id: number }; pad: number }>().not.toExtend<SentCommand>();
  expectTypeOf<ScreenCommand>().toExtend<SentCommand>();
  // オーディオクリップの値と、サンプラーの音の中の場所は、どの音の値かを言わないと作れない (src/logic/held.ts)。
  expectTypeOf<Exclude<SentCommand["type"], IntentCommand["type"]>>().toEqualTypeOf<
    "clip_set_region" | "clip_set_start" | "clip_set_loop" | "clip_set_sound"
  >();
  expectTypeOf<Setting<"gain_db">>().toExtend<ScreenCommand>();
  expectTypeOf<Setting<"smp_start">>().toExtend<SentCommand>();
  expectTypeOf<Setting<"smp_start">>().not.toExtend<IntentCommand>();
  // いまの値から決まるもの (刻み、裏返し、触っていない側も運ぶ範囲) は、送る直前の中身を受け取る Intent からだけ。
  expectTypeOf<{ type: "loop_set"; start: number; end: number }>().toExtend<IntentCommand>();
  expectTypeOf<{ type: "loop_set"; start: number; end: number }>().not.toExtend<ScreenCommand>();
  expectTypeOf<{ type: "tempo_set"; bpm: number }>().not.toExtend<ScreenCommand>();
  expectTypeOf<{ type: "track_set_mute"; track: { id: number }; muted: boolean }>().not.toExtend<ScreenCommand>();
  // ID で指す形は通る。
  expectTypeOf<{ type: "track_remove"; track: { id: number } }>().toExtend<ScreenCommand>();
  expectTypeOf<{ type: "clip_launch"; track: { id: number }; scene: { clip: number } }>().toExtend<ScreenCommand>();
  // 番号で指す形は、Command としては正しいが、画面からは作れない (トラック・シーン・ノート・デバイスのどれも)。
  expectTypeOf<{ type: "track_remove"; track: number }>().toExtend<Command>();
  expectTypeOf<{ type: "track_remove"; track: number }>().not.toExtend<ScreenCommand>();
  expectTypeOf<{ type: "scene_launch"; scene: number }>().not.toExtend<ScreenCommand>();
  expectTypeOf<{ type: "clip_launch"; track: { id: number }; scene: number }>().not.toExtend<ScreenCommand>();
  expectTypeOf<{
    type: "note_remove";
    track: { id: number };
    scene: { clip: number };
    note: number;
  }>().not.toExtend<ScreenCommand>();
  expectTypeOf<{
    type: "device_set_param";
    track: { id: number };
    device: number;
    param: "gain_db";
    value: number;
  }>().not.toExtend<ScreenCommand>();
});

test("an explained operation is made from the state at the time of sending, and gives its reason only if it has one", () => {
  const explained = { explained: faster, refusal: () => "わけ" };
  expect(isFromNow(explained)).toBe(true);
  expect(commandsOf(explained, project())).toEqual(commandsOf(faster, project()));
  expect(refusedBy(explained, project())).toEqual({ refused: "わけ" });
  expect(refusedBy({ ...explained, refusal: () => null }, project())).toBeNull();
  expect(refusedBy(faster, project())).toBeNull();
});
