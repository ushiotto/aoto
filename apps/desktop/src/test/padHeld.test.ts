// パッドのつまみを掴んでいるあいだに、パッドが分からなくなる (src/logic/hand.ts)。
import { expect, test } from "vitest";
import { EMPTY_HAND, step, type Hand, type HandEvent } from "../logic/hand";
import { holding } from "../logic/held";
import { padKey } from "../logic/owner";
import type { View } from "../types";
import { project, view } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";

const KIT = drumTrack([padOn(1, 36, null)]);
const SEEN = project({ tracks: [KIT] });
const at = (revision: number, own = SEEN): View => view({ sequence: String(revision), revision, project: own });
const after = (events: readonly HandEvent[]): Hand =>
  events.reduce((hand, event) => step(hand, event).hand, EMPTY_HAND);
const HOLD: readonly HandEvent[] = [
  { kind: "foreign", view: at(1) },
  { kind: "press", grip: "a", held: holding(SEEN, padKey(1)), params: ["pad_pan"], pointer: [0] },
];

test("a pad that is being turned is let go when nobody can say whether somebody else turned it", () => {
  expect(after(HOLD).drag?.grip).toBe("a");
  // ほかのところが変わっただけなら、掴んだまま。
  expect(after([...HOLD, { kind: "foreign", view: at(2) }]).drag?.grip).toBe("a");
  const unread = project({ tracks: [{ ...KIT, pads: { at: 2, list: null } }] });
  expect(after([...HOLD, { kind: "foreign", view: at(2, unread) }]).drag).toBeNull();
});
