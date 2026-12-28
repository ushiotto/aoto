// 放したという知らせ: アプリが確かに答えるまで、間をあけて、決まった回数だけ伝える。
import { expect, test } from "vitest";
import { at as shownAt, drive, DRIVE, OUTPUT } from "../test/handStage";
import { armed, ARMED, desk, touches } from "../test/touchDesk";
import type { FailureKind, Request } from "../types";
import { TELL_AGAIN_MS } from "./letGo";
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
  await at.pass(100_000);
  expect(releases()).toHaveLength(1);
  await at.answer(answer);
  await at.pass(1000);
  expect(releases()).toHaveLength(2);
  await at.answer(answer);
  await at.pass(2000);
  expect(releases()).toHaveLength(3);
  expect(new Set(releases().map((request) => JSON.stringify(request))).size).toBe(1);
  await at.answer(armed(6));
  await at.pass(100_000);
  expect(releases()).toHaveLength(3);
});

test("a release that is swept again and again out of the queue still goes out", async () => {
  const { at, releases } = await leaving();
  await at.answer(UNKNOWN);
  const again = async (ms: number) => {
    at.run(armWriting(true));
    await at.pass(ms);
    const before = releases().length;
    // 前の依頼の答えが、待っている「放した」を、作られないまま除く。すぐに並べ直す。
    await at.answer(UNKNOWN);
    expect(releases()).toHaveLength(before + 1);
    await at.answer(UNKNOWN);
  };
  await again(1000);
  await again(2000);
  await again(4000);
  expect(releases()).toHaveLength(4);
});

test.each([
  ["another document", { ...armed(4), document: "another" }],
  ["a disarmed one", shownAt(4, drive(0))],
])("a release that lost its answer is forgotten in %s", async (_, view) => {
  const { at, releases } = await leaving();
  await at.answer(UNKNOWN);
  at.editor.heard(view);
  expect(at.waits()).toBe(0);
  at.editor.heard({ ...armed(5), document: view.document });
  await at.pass(100_000);
  expect(releases()).toHaveLength(1);
});

test("a release that was refused for good is not told again", async () => {
  const { at, releases } = await leaving();
  await at.answer({ ok: false, refusal: { kind: "rejected", message: "no" } });
  await at.pass(100_000);
  expect(releases()).toHaveLength(1);
});

const TOLD_AGAIN = TELL_AGAIN_MS.length + 1;
const released = (sent: readonly Request[]) => touches(sent).filter(({ grip }) => grip.type === "released");

/** つまみを動かして放し、放したことが 1 度、`kind` で断られたところ。 */
async function refusedRelease(kind: FailureKind) {
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  await at.answer(armed(2, ARMED, drive(4.8)));
  at.end("g");
  const refuse = () => at.answer({ ok: false, refusal: { kind, message: "?" } });
  await refuse();
  return { ...at, refuse, told: () => released(at.sent).length };
}

// #237: 表示が届くたびに送り直していたので、断りが読み直しになる種類なら、間をあけずにくり返した。
test.each(["outcome_unknown", "stale", "busy", "quitting", "timeout"] as const)(
  "a release that is always refused as %s is told a few times over a minute, whatever arrives in between",
  async (kind) => {
    const at = await refusedRelease(kind);
    const hear = () => {
      at.editor.heard(armed(2, ARMED, drive(4.8)));
      at.editor.opened(armed(2, ARMED, drive(4.8)));
    };
    for (let round = 0; round < 50; round += 1) hear();
    expect(at.told()).toBe(1);
    const counts: number[] = [];
    for (let second = 1; second <= 100; second += 1) {
      // oxlint-disable-next-line no-await-in-loop -- 1 秒ずつ進める
      await at.pass(1000);
      counts.push(at.told());
      // 待っている依頼があれば、断る。
      // oxlint-disable-next-line no-await-in-loop -- 同じ
      await at.refuse();
      hear();
    }
    const times = [2, 3, 4, 5, 6, 7].map((count) => counts.indexOf(count) + 1);
    expect(times).toEqual([1, 3, 7, 15, 31, 63]);
    expect([at.told(), at.waits()]).toEqual([TOLD_AGAIN, 0]);
  },
);

test("a release that was refused arrives as soon as it is told to an app that takes it, and is not told again", async () => {
  const at = await refusedRelease("outcome_unknown");
  await at.pass(1000);
  await at.answer(armed(3, ARMED, drive(4.8)));
  await at.pass(100_000);
  expect(released(at.sent).map(({ grip }) => grip)).toEqual([
    { type: "released", at: 1020 },
    { type: "released", at: 1020 },
  ]);
  expect(at.waits()).toBe(0);
});

test.each<[string, (at: ReturnType<typeof desk>) => void]>([
  [
    "a new press on the same knob",
    (at) => {
      at.press("h", DRIVE);
    },
  ],
  [
    "a view of an app that was started again",
    (at) => {
      at.editor.heard({ ...armed(0), document: "00000000000000b2.0", sequence: "0" });
    },
  ],
])("%s ends the telling at once", async (_, happens) => {
  const at = await refusedRelease("busy");
  expect(at.waits()).toBe(1);
  happens(at);
  expect(at.waits()).toBe(0);
  await at.pass(100_000);
  expect(at.told()).toBe(1);
});

test("a press on another knob does not end it, and a press before the first telling leaves that one alone", async () => {
  const other = await refusedRelease("busy");
  other.press("h", OUTPUT);
  expect(other.waits()).toBe(1);
  const at = desk(armed(1));
  at.press("g", DRIVE);
  at.move("g", 0.1);
  await at.answer(armed(2, ARMED, drive(4.8)));
  at.run(armWriting(true));
  at.end("g");
  // 放したことは、まだ列で待っている。
  at.press("h", DRIVE);
  await at.answer(armed(3, ARMED, drive(4.8)));
  expect(released(at.sent)).toHaveLength(1);
  await at.answer({ ok: false, refusal: { kind: "busy", message: "?" } });
  expect(at.waits()).toBe(0);
});
