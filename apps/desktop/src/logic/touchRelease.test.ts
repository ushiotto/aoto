// 放したという知らせ: アプリが確かに答えるまで、忘れない。
import { expect, test } from "vitest";
import { at as shownAt, drive, DRIVE } from "../test/handStage";
import { armed, ARMED, desk, touches } from "../test/touchDesk";
import { armWriting } from "./writing";

const STALE = { ok: false, refusal: { kind: "stale", message: "no" } } as const;
const UNKNOWN = { ok: false, refusal: { kind: "outcome_unknown", message: "?" } } as const;

/** 放したことを伝える依頼が、もう列を出ているところ。 */
async function leaving() {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  await at.answer(armed(2, ARMED, drive(4.8)));
  at.end("g");
  const releases = () => touches(at.sent).filter((request) => request.grip.type === "released");
  return { at, releases };
}

test.each([
  ["lost", UNKNOWN],
  ["stale", STALE],
  ["too slow", { ok: false, refusal: { kind: "timeout", message: "slow" } }],
] as const)("a release whose answer was %s is told again until there is an answer", async (_, answer) => {
  const { at, releases } = await leaving();
  expect(releases()).toHaveLength(1);
  // 答えの無いあいだは、重ねて伝えない。
  at.editor.heard(armed(3));
  expect(releases()).toHaveLength(1);
  await at.answer(answer);
  at.editor.heard(armed(4));
  expect(releases()).toHaveLength(2);
  await at.answer(answer);
  at.editor.heard(armed(5));
  expect(releases()).toHaveLength(3);
  expect(new Set(releases().map((request) => JSON.stringify(request))).size).toBe(1);
  await at.answer(armed(6));
  at.editor.heard(armed(7));
  expect(releases()).toHaveLength(3);
});

test("a release that is swept again and again out of the queue still goes out", async () => {
  const { at, releases } = await leaving();
  await at.answer(UNKNOWN);
  await ["1", "2", "3"].reduce(async (before) => {
    await before;
    at.run(armWriting(true));
    at.editor.heard(armed(3));
    // 前の依頼の答えが、待っている「放した」を、作られないまま除く。
    await at.answer(UNKNOWN);
    await at.answer(UNKNOWN);
  }, Promise.resolve());
  expect(releases().length).toBeGreaterThanOrEqual(4);
});

test.each([
  ["another document", { ...armed(4), document: "another" }],
  ["a disarmed one", shownAt(4, drive(0))],
])("a release that lost its answer is forgotten in %s", async (_, view) => {
  const { at, releases } = await leaving();
  await at.answer(UNKNOWN);
  at.editor.heard(view);
  at.editor.heard({ ...armed(5), document: view.document });
  expect(releases()).toHaveLength(1);
});

test("a release that was refused for good is not told again", async () => {
  const { at, releases } = await leaving();
  await at.answer({ ok: false, refusal: { kind: "rejected", message: "no" } });
  at.editor.heard(armed(4));
  expect(releases()).toHaveLength(1);
});
