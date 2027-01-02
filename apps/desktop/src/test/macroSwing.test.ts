// マクロの線が動かしているつまみの、LFO の帯。
import { expect, test } from "vitest";
import type { LaneTarget } from "../logic/laneScale";
import { swingsOf } from "../logic/swing";
import { playhead } from "./fixtures";
import { lfo } from "./lfoFixtures";
import { MACRO, RESONANCE, song } from "./macroLineFixtures";
import { present } from "./present";

test("a value that the line of a macro moves is known to be on a line", () => {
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
  expect([swingIn(MACRO).lined, swingIn().lined]).toEqual([true, false]);
});
