import { expect, expectTypeOf, test } from "vitest";
import { project } from "../test/fixtures";
import type { Command } from "../types";
import { commandsOf, type Intent, type ScreenCommand } from "./action";

const faster: Intent = (now) => ({ type: "tempo_set", bpm: now.tempo + 1 });
const gone: Intent = () => null;

test("a fixed command is itself, an intent is resolved against the project it is given", () => {
  const undo: ScreenCommand = { type: "undo" };
  expect(commandsOf(undo, project())).toEqual([undo]);
  expect(commandsOf(faster, project({ tempo: 120 }))).toEqual([{ type: "tempo_set", bpm: 121 }]);
  expect(commandsOf(faster, project({ tempo: 121 }))).toEqual([{ type: "tempo_set", bpm: 122 }]);
  expect(commandsOf(gone, project())).toEqual([]);
  expect(commandsOf({ together: [undo, undo] }, project())).toEqual([undo, undo]);
});

test("the screen can only address things by id: a number does not type-check", () => {
  // どの ScreenCommand も、そのまま Command として送れる。
  expectTypeOf<ScreenCommand>().toExtend<Command>();
  expectTypeOf<ScreenCommand["type"]>().toEqualTypeOf<Command["type"]>();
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
