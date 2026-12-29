import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { VOLUME } from "../test/laneFixtures";
import type { Job } from "../types";
import { completed, isNewer, isSame, jobSeen, sequenceOf } from "./viewOrder";

const job = (id: string, state: Job["state"]): Job => ({ id, kind: "import", state, done_bytes: 0 });
const at = (sequence: string, overrides = {}) => view({ sequence, ...overrides });

test("the first view is always shown", () => {
  expect(isNewer(at("0"), null)).toBe(true);
});

test("a view is newer only when its sequence number is greater", () => {
  expect(isNewer(at("8"), at("7"))).toBe(true);
  expect(isNewer(at("7"), at("7"))).toBe(false);
  expect(isNewer(at("6"), at("7"))).toBe(false);
  // 文字列として比べると "10" < "9" になる。桁の数として比べる。
  expect(isNewer(at("10"), at("9"))).toBe(true);
  expect(isNewer(at("9"), at("10"))).toBe(false);
});

test("revisions do not decide the order: saving keeps them and new / open rewind them", () => {
  // 保存: revision は同じまま、通し番号だけが進む。
  expect(isNewer(at("5", { revision: 3, dirty: false }), at("4", { revision: 3, dirty: true }))).toBe(true);
  // 再生の revision が大きくても、通し番号が小さければ古い。
  const played = at("4", { runtime: { revision: 9, requests: [] } });
  expect(isNewer(played, at("5"))).toBe(false);
});

test("a view of the previous document is older than any view of the current one", () => {
  // 前の文書 (世代 1) の revision 50 への遅れた応答。いまは新規のあとの文書 (世代 2) の revision 0。
  const late = at("7", { document: "00000000000000a1.1", revision: 50 });
  const current = at("9", { document: "00000000000000a1.2", revision: 0 });
  expect(isNewer(late, current)).toBe(false);
  expect(isNewer(current, late)).toBe(true);
});

test("sequence numbers are compared exactly up to the end of u64", () => {
  // 2⁵³ と 2⁵³ + 1 は、JavaScript の数にすると同じになる。
  expect(Number("9007199254740993")).toBe(Number("9007199254740992"));
  expect(isNewer(at("9007199254740993"), at("9007199254740992"))).toBe(true);
  expect(isNewer(at("9007199254740992"), at("9007199254740993"))).toBe(false);
  expect(isNewer(at("18446744073709551615"), at("18446744073709551614"))).toBe(true);
  expect(isNewer(at("18446744073709551615"), at("18446744073709551615"))).toBe(false);
});

test("a view from a restarted app is taken although its sequence number started over", () => {
  const before = at("900", { document: "00000000000000a1.4" });
  const restarted = at("0", { document: "00000000000000b2.0" });
  expect(isNewer(restarted, before)).toBe(true);
});

// レビュー (#86) の変異「別の文書で通し番号 0 なら、同じ出どころでも無条件に採る」が、どのテストにも落とされなかった。
test("within one run of the app the number decides, even across documents and even at zero", () => {
  const afterNew = at("1", { document: "00000000000000a1.1" });
  const firstRead = at("0", { document: "00000000000000a1.0" });
  expect(isNewer(firstRead, afterNew)).toBe(false);
  expect(isNewer(afterNew, firstRead)).toBe(true);
});

// レビュー (#86): BigInt に任せると、空の文字列は 0 になり、数字でない文字は例外になる。
test("a sequence number that the app would not write is not a number: such a view is never drawn", () => {
  expect(sequenceOf(at("0"))).toBe(0n);
  expect(sequenceOf(at("18446744073709551615"))).toBe(18446744073709551615n);
  for (const malformed of ["", " ", "-1", "+7", "07", "00", "1.0", "1e3", "0x10", "7n", " 7", "7 ", "seven", "１２"]) {
    expect(sequenceOf(at(malformed)), JSON.stringify(malformed)).toBeNull();
    expect(isNewer(at(malformed), at("0")), JSON.stringify(malformed)).toBe(false);
    expect(isNewer(at(malformed), null), JSON.stringify(malformed)).toBe(false);
    expect(isNewer(at(malformed, { document: "00000000000000b2.0" }), at("0")), JSON.stringify(malformed)).toBe(false);
  }
});

test("the job on screen is the one the view says, whatever was shown before", () => {
  const mine = job("a.1", "running");
  expect(jobSeen(null, view({ job: mine }))).toBe(mine);
  expect(jobSeen(mine, view({}))).toBeNull();
  // 終わった仕事のことを尋ねた答え: その仕事は消し、ほかの仕事には触らない。
  expect(jobSeen(mine, view({ job: job("a.1", "done") }))).toBeNull();
  expect(jobSeen(mine, view({ job: job("a.0", "done") }))).toBe(mine);
  expect(jobSeen(null, view({ job: job("a.0", "done") }))).toBeNull();
});

test("two views are the same state only with the same document and the same readable number", () => {
  const shown = view({ sequence: "5" });
  expect(isSame(view({ sequence: "5" }), shown)).toBe(true);
  expect(isSame(view({ sequence: "6" }), shown)).toBe(false);
  expect(isSame(view({ sequence: "5", document: "00000000000000b1.0" }), shown)).toBe(false);
  expect(isSame(view({ sequence: "05" }), view({ sequence: "05" }))).toBe(false);
});

const lines = (changed: number) => [{ at: changed, target: VOLUME, points: 1 }];

test("the points of a line that were read are put into the view that is shown, unless the line has changed", () => {
  const shown = view({ project: project({ tracks: [{ ...track(), lines: lines(3) }] }) });
  const detail = { track: 10, line: { target: VOLUME, points: [{ beat: 0, value: 0, shape: "linear" as const }] } };
  const read = { ...shown, project: { ...shown.project, open_line: detail } };
  expect(completed(shown, read).project.open_line).toEqual(detail);
  const later = view({ project: project({ tracks: [{ ...track(), lines: lines(4) }] }) });
  expect(completed(later, read).project.open_line).toBeUndefined();
});
