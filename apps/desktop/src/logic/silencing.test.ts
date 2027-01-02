import { expect, test } from "vitest";
import type { Command, Request } from "../types";
import { createTurns, startsOf, stopsOf, unconditional, voiceOf } from "./silencing";

const STOP: Command = { type: "transport_stop" };
const START: Command = { type: "transport_start" };
const TOGGLE: Command = { type: "transport_toggle" };

test("the turns of a page count up and say what each request does to the sound", () => {
  const turn = createTurns("page");
  expect(turn({ op: "dispatch", command: STOP })).toEqual({ page: "page", number: 1, stops: ["song", "preview"] });
  expect(turn({ op: "dispatch", command: TOGGLE })).toEqual({ page: "page", number: 2, stops: [], starts: "song" });
  expect(turn({ op: "show" })).toEqual({ page: "page", number: 3, stops: [] });
  expect(turn({ op: "midi_set", inputs: "all" })).toEqual({ page: "page", number: 4, stops: [], sets: "midi" });
  expect(turn({ op: "audio_restart" })).toMatchObject({ number: 5, sets: "audio" });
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

test.each<[Request, Request]>([
  [
    { op: "dispatch", command: STOP },
    { op: "dispatch", command: STOP },
  ],
  [
    { op: "monitor_listen", listening: false },
    { op: "monitor_listen", listening: false },
  ],
  [
    { op: "monitor_listen", listening: true },
    { op: "monitor_listen", listening: true, expected_document: "a.0", expected_revision: 3 },
  ],
  [
    { op: "dispatch", command: START },
    { op: "dispatch", command: START, expected_document: "a.0", expected_revision: 3 },
  ],
])("only what surely stops a sound loses its premise: %o", (request, sent) => {
  const asked = { ...request, expected_document: "a.0", expected_revision: 3 };
  expect(unconditional(asked, voiceOf(asked))).toEqual(sent);
});
