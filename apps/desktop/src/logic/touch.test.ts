// つまみの動きを、エンベロープに書くための依頼: いつ、どの値だったかを、まとめても失わない。
import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { at as shownAt, drive, DRIVE, HANDLE, OUTPUT } from "../test/handStage";
import { armed, ARMED, desk, touches } from "../test/touchDesk";
import type { Command, Request } from "../types";
import { requestToCli } from "./cli";
import { stepMix } from "./mixer";
import { touchedOnce } from "./touch";
import { armWriting } from "./writing";

const PAN_UP = stepMix(track({ id: shownAt(1).project.tracks[0]?.id ?? 0 }), "pan", 1);

test("the values that were merged while waiting are told with their times", async () => {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  at.move("g", 0.2);
  at.move("g", 0.3);
  expect(at.sent).toHaveLength(1);
  await at.answer(armed(2, ARMED, drive(4.8)));
  const [first, second] = touches(at.sent);
  expect(first).toMatchObject({ grip: { type: "held" }, moves: [{ command: 1, at: 1010 }] });
  expect(second?.moves.map((move) => move.at)).toEqual([1020, 1030]);
  expect(second?.commands).toHaveLength(1);
  expect(second?.gesture).toBe(first?.gesture);
  at.end("g");
  await at.answer(armed(3));
  const last = touches(at.sent).at(-1);
  expect(last).toMatchObject({
    grip: { type: "released", at: 1040 },
    commands: [],
    moves: [],
    gesture: first?.gesture,
  });
  expect(last).not.toHaveProperty("expected_revision");
  expect(last).toHaveProperty("expected_document");
});

test("a handle of two values tells both, each with its own command", () => {
  const at = desk(armed(1, ARMED, shownAt(1).project.tracks[0]?.devices));
  at.press("g", HANDLE);
  at.move("g", 0.1, 0.1);
  const [first] = touches(at.sent);
  expect(first?.commands).toHaveLength(2);
  expect(first?.moves.map((move) => [move.command, move.at])).toEqual([
    [1, 1010],
    [2, 1010],
  ]);
});

test.each(["release", "gone", "cancel"] as const)("a drag that ends by %s says when it let go, once", async (kind) => {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  await at.answer(armed(2, ARMED, drive(4.8)));
  at.end("g", kind);
  at.end("g", kind);
  await at.answer(armed(3));
  await at.answer(armed(4));
  const grips = touches(at.sent).map((request) => request.grip.type);
  // Escape は、値を戻すぶんも、手の動き。
  expect(grips.filter((type) => type === "released")).toHaveLength(1);
  expect(grips.at(-1)).toBe("released");
});

test("a hand that let go while its answer was pending is told with the moment it let go, after its last value", async () => {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  at.move("g", 0.2);
  at.end("g");
  at.press("h", OUTPUT);
  at.move("h", 0.1);
  at.clock.ms += 500;
  await at.answer(armed(2, ARMED, drive(4.8)));
  await at.answer(armed(3, ARMED, drive(9.6)));
  await at.answer(armed(4, ARMED, drive(9.6)));
  await at.answer(armed(5, ARMED, drive(9.6)));
  const sent = touches(at.sent);
  const first = sent.filter((request) => request.gesture === sent[0]?.gesture);
  expect(first.map((request) => request.grip)).toEqual([
    { type: "held" },
    { type: "held" },
    { type: "released", at: 1030 },
  ]);
  expect(first[1]?.moves.map((move) => move.at)).toEqual([1020]);
  const second = sent.find((request) => request.gesture !== sent[0]?.gesture);
  expect(second?.moves.map((move) => move.at)).toEqual([1040]);
});

test("a release that a refusal swept out of the queue is told again", async () => {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  await at.answer(armed(2, ARMED, drive(4.8)));
  at.run(armWriting(true));
  at.end("g");
  await at.answer({ ok: false, refusal: { kind: "stale", message: "no" } });
  expect(touches(at.sent).at(-1)?.grip).toEqual({ type: "released", at: 1020 });
});

const STALE = { ok: false, refusal: { kind: "stale", message: "no" } } as const;

test("moves that a refusal swept out of the queue are dropped with their drag, and the release still goes out", async () => {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  await at.answer(armed(2, ARMED, drive(4.8)));
  at.move("g", 0.2);
  at.move("g", 0.3);
  at.end("g");
  // 2 つめが断られ、待っていた 3 つめは、作られないまま除かれる。
  await at.answer(STALE);
  await at.answer(armed(3));
  await at.answer(armed(4));
  const sent = touches(at.sent);
  expect(sent.map((request) => request.grip.type)).toEqual(["held", "held", "released"]);
  expect(sent.at(-1)).toMatchObject({ grip: { at: 1040 }, moves: [], gesture: sent[0]?.gesture });
  // 次に掴んだものは、前の動きを引き継がない。
  at.press("g", DRIVE);
  at.move("g", 0.1);
  expect(
    touches(at.sent)
      .at(-1)
      ?.moves.map((move) => move.at),
  ).toEqual([1050]);
});

test("every one of many hands is told that it let go", async () => {
  const at = desk(armed(1));
  const names = Array.from({ length: 20 }, (_, index) => `g${index}`);
  names.forEach((name) => {
    at.press(name, DRIVE);
    at.move(name, 0.02);
    at.end(name);
  });
  await names.reduce(async (before) => {
    await before;
    await at.answer(armed(2));
    await at.answer(armed(2));
    await at.answer(armed(2));
  }, Promise.resolve());
  const sent = touches(at.sent);
  const by = (type: string) => sent.filter((request) => request.grip.type === type).map((request) => request.gesture);
  expect(new Set(by("held")).size).toBe(20);
  expect(by("released").toSorted()).toEqual([...new Set(by("held"))].toSorted());
});

test("a press alone tells nothing", () => {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.end("g");
  expect(at.sent).toEqual([]);
});

test("one step is a loose hand, and a disarmed screen sends what it always did", () => {
  const loose = desk(armed(1));
  loose.run(PAN_UP);
  expect(touches(loose.sent)[0]).toMatchObject({ grip: { type: "loose" }, moves: [{ command: 1, at: 1000 }] });
  const off = desk(shownAt(1, drive(0)));
  off.press("g", DRIVE);
  off.move("g", 0.1);
  off.run(PAN_UP);
  off.end("g");
  expect(off.sent.map(({ op }) => op)).toEqual(["dispatch"]);
});

const lineOf = (param: "pan" | "volume_db") =>
  ({ type: "envelope_set", track: 1, scene: 1, target: { type: "track_mix", param }, points: [] }) satisfies Command;

test.each([
  ["this hand", (key: string) => key, true],
  ["another", () => "midi:1", false],
] as const)("the line written from %s: the knob stays in the hand only if it is its own", (_, gesture, stays) => {
  const told = (request: (key: string) => Request) => {
    const at = desk(armed(1));
    at.press("g", DRIVE);
    at.move("g", 0.1);
    const [key = ""] = touches(at.sent).map((sent) => sent.gesture);
    at.editor.heard(armed(2, ARMED, drive(4.8)), request(gesture(key)));
    return at.dragging();
  };
  expect(told((key) => ({ op: "dispatch", command: lineOf("pan"), gesture: key }))).toBe(stays);
  // いくつもの線は、1 つにまとめて書かれる。
  expect(told((key) => ({ op: "batch", commands: [lineOf("pan"), lineOf("volume_db")], gesture: key }))).toBe(stays);
  const tempo: Command = { type: "tempo_set", bpm: 90 };
  expect(told((key) => ({ op: "batch", commands: [lineOf("pan"), tempo], gesture: key }))).toBe(false);
});

test("the CLI line of a touch carries the grip, the commands and the moves", () => {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  expect(at.sent.map((request) => requestToCli(request))[0]).toMatch(
    /^aoto --live touch held '\[\{"type":"device_set_param".*"at":1010/u,
  );
});

test("a turned macro is told as one move, of its position", () => {
  const command = { type: "macro_set", track: { id: 1 }, macro: { id: 90 }, value: 0.75 } as const;
  const request: Request = { op: "dispatch", command, gesture: "g" };
  expect(touchedOnce(request, armed(1), 1000, [command])).toMatchObject({
    op: "touch",
    commands: [command],
    moves: [{ command: 1, at: 1000, value: 0.75 }],
  });
});
