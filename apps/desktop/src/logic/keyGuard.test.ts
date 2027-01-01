import { expect, test } from "vitest";
import { registeredCommands, registeredFileActions, registryProblems } from "./keyGuard";
import { AREA_NAMES } from "./keyHelp";
import { OPERATIONS } from "./keymap";
import { isArea } from "./localOp";
import { FILE_ACTIONS } from "./fileRequests";

const ui = { kind: "ui", reason: "欄を開け閉めするだけで、アプリの状態は変えない" } as const;
const undo = { kind: "actions", commands: ["undo"] } as const;
const z = { key: "z", meta: true } as const;

const row = (ops: readonly string[], cli: string) =>
  registryProblems([{ id: "restart", chords: [], areas: [], produces: { kind: "request", ops, cli } }]).join("\n");

test("the table itself has no problems", () => {
  expect(registryProblems(OPERATIONS)).toEqual([]);
});

test("the same chord on two operations in one area is a problem, with both names", () => {
  const problems = registryProblems([
    { id: "a", chords: [z], areas: ["grid"], produces: undo },
    { id: "b", chords: [z], areas: ["grid"], produces: undo },
  ]);
  expect(problems).toHaveLength(1);
  expect(problems[0]).toContain("⌘Z: セッションで、a と b の両方に付いています");
});

test("a global chord collides with the same chord in any area but a dialog", () => {
  const collide = (areas: ("grid" | "roll" | "dialog")[]) =>
    registryProblems([
      { id: "everywhere", chords: [z], areas: ["global"], produces: undo },
      { id: "local", chords: [z], areas, produces: undo },
    ]);
  expect(collide(["grid"]).join("\n")).toContain("セッションで、everywhere と local");
  expect(collide(["roll"]).join("\n")).toContain("ピアノロールで、everywhere と local");
  expect(collide(["dialog"])).toEqual([]);
  // 場所が違えば、同じキーでよい。⇧ の有無が違えば、別のキー。
  expect(
    registryProblems([
      { id: "a", chords: [z], areas: ["grid"], produces: undo },
      { id: "b", chords: [z], areas: ["roll"], produces: undo },
      { id: "c", chords: [{ ...z, shift: true }], areas: ["grid", "roll"], produces: undo },
    ]),
  ).toEqual([]);
});

test("a doubled chord is a problem in every area that exists", () => {
  const areas = Object.keys(AREA_NAMES).filter((name) => isArea(name));
  expect(areas).toHaveLength(Object.keys(AREA_NAMES).length - 1);
  for (const area of areas) {
    const problems = registryProblems([
      { id: "a", chords: [z], areas: [area], produces: undo },
      { id: "b", chords: [z], areas: [area], produces: undo },
    ]);
    expect(problems, area).toHaveLength(1);
  }
});

test("an operation sent to the app must have a CLI line", () => {
  const unknown = registryProblems([
    { id: "warp", chords: [], areas: [], produces: { kind: "actions", commands: ["warp_time"] } },
  ]);
  expect(unknown.join("\n")).toContain("warp: CLI の行が無い操作です (warp_time)");
  const empty = registryProblems([
    { id: "nothing", chords: [], areas: [], produces: { kind: "actions", commands: [] } },
  ]);
  expect(empty.join("\n")).toContain("nothing: CLI の行が無い操作です (Command が書いていない)");
  const file = registryProblems([{ id: "print", chords: [], areas: [], produces: { kind: "file", action: "print" } }]);
  expect(file.join("\n")).toContain("print: ファイル操作 print に、CLI の行がありません");
});

test("a request sent by a button must name its CLI line", () => {
  expect(row(["audio_restart"], "aoto --live audio-restart")).toBe("");
  expect(row(["audio_restart"], "")).toContain("restart: 送る依頼 (audio_restart) と同じことをする CLI の行");
  expect(row([], "aoto --live quit")).toContain("ops が書いていない");
});

test("a UI-only operation must say why, and a keyless one how to reach it", () => {
  const silent = registryProblems([{ id: "panel", chords: [], areas: [], produces: { kind: "ui", reason: " " } }]);
  expect(silent.join("\n")).toContain("panel: 画面だけの操作には、CLI に同じ操作が無い理由");
  expect(registryProblems([{ id: "panel", chords: [], areas: [], produces: ui }])).toEqual([]);
  const lost = registryProblems([
    { id: "drag", chords: [], areas: [], produces: { kind: "pointer", commands: ["note_move"], how: "" } },
  ]);
  expect(lost.join("\n")).toContain("drag: キーの無い操作には、キーボードでの行き方");
});

test("a chord without an area and a repeated name are problems", () => {
  expect(registryProblems([{ id: "a", chords: [z], areas: [], produces: undo }]).join("\n")).toContain(
    "a: キーがあるのに、効く場所 (areas) がありません",
  );
  expect(
    registryProblems([
      { id: "a", chords: [], areas: [], produces: undo },
      { id: "a", chords: [], areas: [], produces: ui },
    ]).join("\n"),
  ).toContain("a: 同じ名前の操作が 2 つあります");
});

test("the table lists the commands and the file actions it produces", () => {
  expect(registeredCommands()).toContain("undo");
  expect(registeredCommands()).toContain("device_set_param");
  expect(new Set(registeredCommands()).size).toBe(registeredCommands().length);
  expect(new Set(registeredFileActions())).toEqual(new Set(FILE_ACTIONS));
  expect(registeredFileActions()).toHaveLength(FILE_ACTIONS.length);
});
