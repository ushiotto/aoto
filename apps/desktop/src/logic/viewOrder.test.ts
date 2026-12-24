import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { isNewer } from "./viewOrder";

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
  const played = at("4", { runtime: { revision: 9, playing: [] } });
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
