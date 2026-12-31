import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { filled, lappedTake, SLOT, storedTake, studio, takeList, TAKE } from "../test/recordingScene";
import { present } from "../test/present";
import type { StoredTake, StoredTakeState } from "../types";
import { requestToCli } from "./cli";
import { discardDialog, discarding, landing, lapsOf, recordRequest, stillAsked, takeRequest, takeRows } from "./takes";

const seen = view({ project: studio(), revision: 3 });
const SEEN = { expected_document: "00000000000000a1.0", expected_revision: 3 };
const slot = { track: { id: 12 }, scene: { id: 2 } };

test("each request names the slot by its IDs and carries what was seen", () => {
  expect(recordRequest(seen, SLOT)).toEqual({ op: "record_start", slot, ...SEEN });
  expect(takeRequest({ op: "take_recover", take: TAKE, at: SLOT }, seen)).toEqual({
    op: "take_recover",
    take: TAKE,
    slot,
    ...SEEN,
  });
  expect(takeRequest({ op: "take_discard", take: TAKE }, seen)).toEqual({ op: "take_discard", take: TAKE, ...SEEN });
  expect(requestToCli(recordRequest(seen, SLOT))).toContain("aoto --live record-start id:12 id:2");
});

test("the newest take comes first, with its name, date, length and state", () => {
  const older = storedTake({ take: "a.0", scene_name: "Intro" });
  const { takes, total } = takeRows(takeList(older, storedTake({ channels: 2 })));
  expect(takes.map(({ name }) => name)).toEqual([
    `2026-12-24 21:30:00 (${TAKE}) · Voice › Verse`,
    "2026-12-24 21:30:00 (a.0) · Voice › Intro",
  ]);
  expect(takes[0]?.detail).toBe("2.0 秒 · ステレオ · クリップにしていない");
  expect(total).toBe("2 件、合計 750.0 KiB。捨てるまで、消えません。");
});

test("two takes of the same place and length are told apart by the second, and by their own names within one", () => {
  const began = storedTake().started_ms;
  const later = storedTake({ take: "b.1", started_ms: began + 10_000 });
  const list = takeList(storedTake(), later);
  expect(discarding(list, TAKE)?.what).not.toBe(discarding(list, "b.1")?.what);
  expect(takeRows(list).takes[0]?.name).toBe("2026-12-24 21:30:10 · Voice › Verse");
  // 同じ秒に始まったもの (時計が戻った・別の起動)。
  const twins = takeRows(takeList(storedTake(), storedTake({ take: "b.1" }))).takes;
  expect(twins.map(({ name }) => name)).toEqual([
    "2026-12-24 21:30:00 (b.1) · Voice › Verse",
    `2026-12-24 21:30:00 (${TAKE}) · Voice › Verse`,
  ]);
});

const rowIn = (state: StoredTakeState) => takeRows(takeList(storedTake({ state }))).takes[0];
test("a take says what to know before it is used, and one that is being written cannot be touched", () => {
  expect(rowIn("recording")?.free).toBe(false);
  for (const state of ["interrupted", "finished", "published", "abandoned"] as const)
    expect(rowIn(state)?.free).toBe(true);
  const broken = storedTake({ summary: null, unexplained: true, gaps: [{ at: 0, frames: 480, why: "device" }] });
  expect(takeRows(takeList(broken)).takes[0]?.notes).toEqual([
    "欠け 1 か所 (計 10 ms。無音で埋めました)",
    expect.stringContaining("記録が欠けている"),
  ]);
});

test("a take lands only in an empty slot of an audio track", () => {
  expect(landing(seen, SLOT)).toEqual({ at: SLOT, name: "Voice › シーン 2" });
  expect(landing(seen, null)).toBeNull();
  expect(landing(seen, { track: 10, scene: 2 })).toBeNull();
  const taken = view({ project: filled() });
  expect(landing(taken, SLOT)).toBeNull();
});

test("the question names the take, its date and its length, and ends when that take changes", () => {
  const list = takeList(storedTake());
  const asked = present(discarding(list, TAKE));
  const dialog = discardDialog(asked);
  expect(dialog.lines[0]).toBe("2026-12-24 21:30:00 · Voice › Verse (2.0 秒 · モノラル · クリップにしていない)");
  // Enter も Escape も、何も失わない。
  expect(dialog.escape).toBe("back");
  expect(dialog.buttons.find(({ primary }) => primary)?.choice).toBe("back");

  expect(stillAsked(asked, takeList(storedTake(), storedTake({ take: "b.1", started_ms: 0 })))).toBe(asked);
  expect(stillAsked(asked, takeList())).toBeNull();
  expect(stillAsked(asked, null)).toBeNull();
  expect(stillAsked(asked, takeList(storedTake({ state: "published" })))).toBeNull();
});

test("a take that cannot be read can be discarded, one that is being written or is gone cannot", () => {
  const list = {
    ...takeList(storedTake({ state: "recording" })),
    unreadable: [{ take: "x.0", problem: "bad", bytes: 2 }],
  };
  expect(discarding(list, "x.0")?.what).toBe("x.0 — 読めません (2 B): bad");
  expect(discarding(list, TAKE)).toBeNull();
  expect(discarding(list, "nobody.0")).toBeNull();
});

const laps = (stored: StoredTake) => takeRows(takeList(stored)).takes[0]?.laps;

test("the laps of a take are rows of their own, telling the one that is used unless another is chosen", () => {
  expect(laps(lappedTake())).toEqual([
    { number: 1, detail: "1 周め · 1.0 秒" },
    { number: 2, detail: "2 周め · 1.0 秒 · 選ばなければ、これが入ります" },
    { number: 3, detail: "3 周め · 0.5 秒 · 途中まで" },
  ]);
  // 1 周だけなら、選ぶものがない。途中で落ちた録音の周は、分からない。
  expect(laps(lappedTake({ laps: lappedTake().laps.slice(0, 1) }))).toEqual([]);
  expect(laps(storedTake({ summary: null, state: "interrupted" }))).toEqual([]);
  const { takes } = takeRows(takeList(lappedTake()));
  expect(lapsOf(takes, TAKE)).toHaveLength(3);
  expect([lapsOf(takes, null), lapsOf(takes, "b.1")]).toEqual([[], []]);
});

test("a chosen lap goes into the request and the CLI line, and none does not", () => {
  const aim = { op: "take_recover", take: TAKE, at: SLOT } as const;
  const chosen = takeRequest({ ...aim, lap: 1 }, seen);
  expect(chosen).toMatchObject({ lap: 1 });
  expect(requestToCli(chosen)).toContain("--lap 1");
  expect(takeRequest({ ...aim, lap: undefined }, seen)).not.toHaveProperty("lap");
});

test("of very many laps the newest are listed, and the others are counted, with the way to them", () => {
  const [first] = lappedTake().laps;
  const many = (count: number) =>
    storedTake({ laps: Array.from({ length: count }, (_, at) => ({ ...present(first), number: at + 1 })) });
  const [row] = takeRows(takeList(many(1500))).takes;
  expect(row).toMatchObject({ lapCount: 1500 });
  expect([row?.laps.length, row?.laps[0]?.number, row?.laps.at(-1)?.number]).toEqual([1000, 501, 1500]);
  expect(row?.unlisted).toContain("1〜500 周め");
  expect(row?.unlisted).toContain(`take-recover ${TAKE} <TRACK> <SCENE> --lap`);
  expect(takeRows(takeList(many(1000))).takes[0]).toMatchObject({ unlisted: null });
});
