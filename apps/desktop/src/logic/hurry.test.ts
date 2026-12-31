// 追い越すことそのものは、列と一緒に確かめる (src/logic/outboxStop.test.ts)。
import { expect, test } from "vitest";
import { meant } from "./hurry";
import type { Voice } from "./silencing";

const TURN: Voice = { turns: "song" };
const queued = (...voices: Voice[]) => voices.map((voice) => ({ voice: () => voice }));

test("a toggle means what the song will be doing after the presses that still wait", () => {
  expect(meant(TURN, [], true)).toEqual({ stops: ["song"] });
  expect(meant(TURN, [], false)).toEqual({ starts: "song" });
  expect(meant(TURN, queued({ stops: ["song", "preview"] }, null), true)).toEqual({ starts: "song" });
  expect(meant(TURN, queued({ stops: ["song"] }, { starts: "song" }), false)).toEqual({ stops: ["song"] });
  // 試し聞きは、曲とは別。
  expect(meant(TURN, queued({ starts: "preview" }), false)).toEqual({ starts: "song" });
  expect(meant({ starts: "song" }, [], true)).toEqual({ starts: "song" });
});
