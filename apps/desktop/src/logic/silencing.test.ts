import { expect, test } from "vitest";
import type { Command } from "../types";
import { createTurns, startsOf, stopsOf, voiceOf } from "./silencing";

const STOP: Command = { type: "transport_stop" };
const START: Command = { type: "transport_start" };
const TOGGLE: Command = { type: "transport_toggle" };

test("the turns of a page count up and say what each request does to the sound", () => {
  const turn = createTurns("page");
  expect(turn({ op: "dispatch", command: STOP })).toEqual({ page: "page", number: 1, stops: ["song", "preview"] });
  expect(turn({ op: "dispatch", command: TOGGLE })).toEqual({ page: "page", number: 2, stops: [], starts: "song" });
  expect(turn({ op: "show" })).toEqual({ page: "page", number: 3, stops: [] });
  expect(voiceOf({ op: "batch", commands: [{ type: "undo" }, START, STOP] })).toEqual({ starts: "song" });
  expect(voiceOf({ op: "monitor_listen", listening: false })).toEqual({ stops: ["monitor"] });
});

test("one track, an edit, and what silences nothing wait in the queue", () => {
  for (const command of [
    { type: "track_stop_now", track: 1 },
    { type: "undo" },
    { type: "transport_seek", position: 1 },
  ] satisfies Command[]) {
    const voice = voiceOf({ op: "dispatch", command });
    expect([startsOf(voice), stopsOf(voice)]).toEqual([undefined, []]);
  }
});
