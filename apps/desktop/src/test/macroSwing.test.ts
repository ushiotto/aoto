// マクロの線が動かしているつまみの、LFO の帯。
import { expect, test } from "vitest";
import type { LaneTarget } from "../logic/laneScale";
import { bandAt, swingsOf } from "../logic/swing";
import { playhead } from "./fixtures";
import { lfo } from "./lfoFixtures";
import { MACRO, RESONANCE, song } from "./macroLineFixtures";
import { present } from "./present";

const START = { beats: 0, unwrapped: 0, played: null, countingIn: false };

test("a value that the line of a macro moves has no band: what it lies around is not known here", () => {
  const own = lfo({ targets: [{ target: RESONANCE, depth: 0.5 }] });
  const swingIn = (...lines: LaneTarget[]) => {
    const project = song(...lines);
    const tracks = project.tracks.map((track) => Object.assign({}, track, { lfos: [own] }));
    return present(
      swingsOf({ project: { ...project, tracks }, playhead: playhead() })
        .values()
        .next().value,
    );
  };
  expect(bandAt(swingIn(MACRO), 0.5, START)).toBeNull();
  expect(bandAt(swingIn(), 0.5, START)).not.toBeNull();
});
