// 打ちかけの範囲 (ループ、MIDI の割り当て): 送るのは打った側だけで、答えが届いても、ほかの側の打ちかけとフォーカスは残る。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Command, Mapping, Project, Refusal, Request, View } from "../types";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { hold, settled } from "./chainHarness";
import { project, transport, view } from "./fixtures";

vi.mock(import("../api"));

const PAN: Mapping = {
  id: 90,
  source: { input: null, channel: 1, control: { cc: 10 } },
  target: { type: "track_mix", track: 10, param: "pan" },
  range: { from: -1, to: 1 },
};
const song = (start: number, end: number, range = PAN.range): Project =>
  project({ mappings: [{ ...PAN, range }], transport: transport({ loop: { enabled: true, start, end } }) });
const BEFORE = song(0, 4, { from: -1, to: 0.5 });

type Reply = Partial<View> | Refusal;
const beatsOf = (at: Extract<Command, { type: "loop_set" }>["start"]) =>
  typeof at === "number" ? at : (at.bar - 1) * 4 + at.beat - 1;
/** 範囲を中身に当てるアプリ役。逆さのループは断り、Undo は `BEFORE` に戻す。 */
function app(request: Request, { project: now, revision }: View): Reply {
  if (request.op !== "dispatch") return {};
  const { command } = request;
  const next = (changed: Project) => ({ project: changed, revision: revision + 1 });
  if (command.type === "undo") return next(BEFORE);
  if (command.type === "loop_set") {
    const [start, end] = [beatsOf(command.start), beatsOf(command.end)];
    if (start >= end) return { kind: "rejected", message: "the loop is empty" };
    return next({ ...now, transport: { ...now.transport, loop: { enabled: true, start, end } } });
  }
  if (command.type !== "mapping_set_range") return {};
  return next({ ...now, mappings: [{ ...PAN, range: { from: command.from, to: command.to } }] });
}
const sentRanges = () =>
  requests().flatMap((request) =>
    request.op === "dispatch" && (request.command.type === "loop_set" || request.command.type === "mapping_set_range")
      ? [request.command]
      : [],
  );

async function openMappings() {
  fireEvent.click(screen.getByRole("button", { name: "音声の設定" }));
  fireEvent.click(screen.getByRole("button", { name: "Map" }));
  await settled();
}
const RANGES = [
  {
    what: "the loop",
    open: settled,
    first: () => screen.getByRole<HTMLInputElement>("textbox", { name: "ループの始まり" }),
    second: () => screen.getByRole<HTMLInputElement>("textbox", { name: "ループの終わり" }),
    typed: ["2:1", "4:1"],
    shown: ["2:1:000", "3:1:000"],
    changed: { start: { bar: 2, beat: 1, tick: 0 }, end: 4 },
  },
  {
    what: "a MIDI mapping",
    open: openMappings,
    first: () => screen.getByRole<HTMLInputElement>("textbox", { name: /左端の値/u }),
    second: () => screen.getByRole<HTMLInputElement>("textbox", { name: /右端の値/u }),
    typed: ["-0.5", "0.25"],
    shown: ["-0.5", "1"],
    changed: { from: -0.5, to: 0.5 },
  },
] as const;

beforeEach(() => {
  serve(view({ project: song(0, 8) }));
  answering(app);
});

test.each(RANGES)("Enter in a field of $what keeps the focus there when the answer arrives", async (range) => {
  const user = await renderApp();
  await range.open();
  const field = range.first();
  await user.clear(field);
  await user.type(field, `${range.typed[0]}{Enter}`);
  await settled();
  expect(range.first().value).toBe(range.shown[0]);
  expect(document.activeElement).toBe(range.first());
});

test.each(RANGES)("the answer for one side of $what does not throw away what is typed in the other", async (range) => {
  const user = await renderApp();
  await range.open();
  const deliver = hold();
  await user.clear(range.first());
  await user.type(range.first(), range.typed[0]);
  await user.tab();
  await user.clear(range.second());
  await user.type(range.second(), range.typed[1]);
  await deliver();
  expect(range.second().value).toBe(range.typed[1]);
  expect(document.activeElement).toBe(range.second());
});

test.each(RANGES)("one side of $what typed behind an undo leaves the other side as the undo left it", async (range) => {
  const user = await renderApp();
  await range.open();
  const deliver = hold();
  await user.click(screen.getByRole("button", { name: "Undo" }));
  await user.clear(range.first());
  await user.type(range.first(), `${range.typed[0]}{Enter}`);
  await deliver();
  expect(sentRanges()).toMatchObject([range.changed]);
});

test("a side that somebody else changed gives up what was typed in it", async () => {
  const user = await renderApp();
  const [loop] = RANGES;
  await user.clear(loop.first());
  await user.type(loop.first(), "2:1");
  act(() => {
    external({ project: song(1, 8), revision: 1 }, { op: "show" });
  });
  expect(loop.first().value).toBe("1:2:000");
  await user.keyboard("{Enter}");
  expect(sentRanges()).toEqual([]);
});

test("a side that was refused goes out again together with the other", async () => {
  const user = await renderApp();
  const [loop] = RANGES;
  await user.clear(loop.first());
  await user.type(loop.first(), "5:1");
  await user.tab();
  await user.clear(loop.second());
  await user.type(loop.second(), "9:1{Enter}");
  await settled();
  const [start, end] = [5, 9].map((bar) => ({ bar, beat: 1, tick: 0 }));
  expect(sentRanges()).toMatchObject([
    { start, end: 8 },
    { start, end },
  ]);
});

test("a refused side is marked while the other one can still be typed, and Enter sends it once more", async () => {
  const user = await renderApp();
  const [loop] = RANGES;
  await user.clear(loop.first());
  await user.type(loop.first(), "5:1{Enter}");
  await settled();
  expect([loop.first().value, loop.first().getAttribute("aria-invalid")]).toEqual(["5:1", "true"]);
  await user.keyboard("{Enter}");
  await settled();
  expect(sentRanges()).toHaveLength(2);
  await user.tab();
  expect(loop.first().getAttribute("aria-invalid")).toBe("true");
  await user.tab();
  expect([loop.first().value, loop.first().getAttribute("aria-invalid")]).toEqual(["1:1:000", "false"]);
  expect(sentRanges()).toHaveLength(2);
});

test("turning a mapping around keeps the focus on its button", async () => {
  await renderApp();
  await openMappings();
  const turn = within(screen.getByRole("region", { name: "MIDI の割り当て" })).getByRole("button", {
    name: /向きを逆に/u,
  });
  turn.focus();
  fireEvent.click(turn);
  await settled();
  expect(document.activeElement).toBe(turn);
});
