// マクロの線とその先の線の、どちらが動かすか。数と先は、アプリとの突き合わせ (driven.test.ts、rackEdits.test.ts) が見る。ここは、言葉と、画面だけの決まり。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { CUTOFF, PAN } from "../test/laneFixtures";
import { MACRO, MACRO_NAME, named, RACKS, RESONANCE, song } from "../test/macroLineFixtures";
import { present } from "../test/present";
import type { LaneTarget } from "./laneScale";
import { beatens, markOf } from "./driven";
import { songLaneOf } from "./lane";
import { laneKey } from "./laneValues";
import { aimsOf, overfull, rivalText, taken } from "./macroLines";
import { lineView, LINE_CLOSED } from "./songLine";

/** 曲に線 `lines` があるとき、マクロの位置が言うこと。 */
const said = (...lines: LaneTarget[]) => beatens(view({ project: song(...lines) }), []).get(MACRO_NAME);

test("the line of a macro moves the targets that have no line of their own", () => {
  expect(aimsOf(RACKS, named(MACRO, CUTOFF)).map(({ target, macro }) => [target, macro])).toEqual([
    [RESONANCE, 80],
    [CUTOFF, null],
  ]);
  expect(aimsOf([], named(MACRO))).toEqual([]);
});

test("a macro whose line is beaten says by what, at the macro and in both lanes", () => {
  expect(said(MACRO)).toBeUndefined();
  expect(said(CUTOFF)).toBeUndefined();
  expect(said(MACRO, CUTOFF)).toMatch(/^「Filter Cutoff」は、自分の線のほうが先/u);
  expect(said(MACRO, CUTOFF, RESONANCE)).toMatch(/^マクロの線は、いま何も動かしません.*「Filter Resonance」/u);
  expect(markOf("driven", undefined, said(MACRO, CUTOFF)).say("50 %")).toContain("自分の線のほうが先");
  const both = song(MACRO, CUTOFF);
  const sight = { sight: { start: 0, end: 8 }, step: 1 };
  const own = { ...both, open_line: { track: 10, line: { target: MACRO, points: [] } } };
  const lane = songLaneOf(own, present(own.tracks[0]), laneKey(MACRO), sight);
  expect(lane).toMatchObject({ name: "ラック 1 Push", stored: 0.5, rival: said(MACRO, CUTOFF) });
  expect(rivalText(RACKS, named(MACRO), RESONANCE)).toMatch(/マクロの線が動かしています。ここに線を描くと/u);
  expect(rivalText(RACKS, named(MACRO), PAN)).toBeNull();
});

test("macros come right after the strip in the list of values, with the mark of a line", () => {
  const shown = lineView(song(MACRO), { ...LINE_CLOSED, open: true }, null);
  expect(shown?.groups.slice(0, 2).map(({ label }) => label)).toEqual(["Bass", "ラック 1"]);
  expect(shown?.groups[1]?.options).toMatchObject([{ label: "Push", drawn: true, target: MACRO }]);
});

test("a placement takes all of a macro, a part of it, or nothing", () => {
  const host = { racks: RACKS, lines: named(MACRO) };
  expect(taken(named(MACRO), host, MACRO)).toBe("all");
  expect(taken(named(CUTOFF), host, MACRO)).toBe("some");
  expect(taken(named(CUTOFF, RESONANCE), host, MACRO)).toBe("all");
  expect(taken(named(PAN), host, MACRO)).toBeNull();
  expect(taken([{ target: MACRO, sounds: false }], host, MACRO)).toBeNull();
  // 先だけの曲の線も、クリップの中のマクロの線に負ける。
  expect(taken(named(MACRO), { racks: RACKS, lines: named(CUTOFF) }, CUTOFF)).toBe("all");
});

test("a rack without the line of a macro never has too many lines", () => {
  const [host] = song(CUTOFF).tracks;
  const [rack] = RACKS;
  expect(overfull(present(host), present(rack))).toBeNull();
});
