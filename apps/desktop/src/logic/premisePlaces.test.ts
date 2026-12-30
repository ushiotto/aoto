import { expect, test } from "vitest";
import { bus, project, track, view } from "../test/fixtures";
import type { SentCommand } from "./action";
import { checkedRequest } from "./premise";

const [KICK, BASS, BAND] = [track({ id: 1, output: 3 }), track({ id: 2 }), bus("group", { id: 3 })];
const SEEN = project({ tracks: [KICK, BASS, BAND] });
const NOW = [
  SEEN,
  project({ tracks: [KICK, track({ id: 2, output: 3 }), BAND] }),
  project({ tracks: [BAND, BASS, KICK] }),
  project({ tracks: [KICK, BASS] }),
];
const sent = (command: SentCommand) =>
  NOW.map((now) => checkedRequest([command], view({ project: SEEN }), view({ project: now })) !== null);

test("a copy takes the members that were seen, wherever they stand", () => {
  expect(sent({ type: "track_duplicate", track: { id: 3 } })).toEqual([true, false, true, false]);
});

test("a move counts places, so the order must be the one that was seen, too", () => {
  expect(sent({ type: "track_move", track: { id: 3 }, position: 1 })).toEqual([true, false, false, false]);
});
