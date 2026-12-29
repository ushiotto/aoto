// 演奏を曲に録る依頼と、進み・結果の言葉、文書を離れる前に並べること。
import { expect, test, vi } from "vitest";
import { transport, project, view } from "../test/fixtures";
import { recording } from "../test/recordingScene";
import type { SongRecorded, View } from "../types";
import type { Delivery } from "./outbox";
import {
  dropRequest,
  layRequest,
  isUndoable,
  layFirst,
  performedText,
  performRequest,
  resultName,
  whyNotPerforming,
} from "./performing";

const { document } = view();
const LIVE = { turn: 3, began: 0, clips: 0, knobs: 0 };
const recorded = (change: Partial<SongRecorded> = {}): SongRecorded => ({
  turn: 3,
  document,
  end: "asked",
  from: 0,
  to: 64,
  placed: 12,
  from_copies: 0,
  left_out: 0,
  knobs: 0,
  changed: true,
  revision: 5,
  ...change,
});
const told = (change: Partial<SongRecorded>, over: Partial<View> = {}) =>
  performedText(view({ song_recorded: recorded(change), ...over }), []);

test("a start names the document, an end also the performance that was seen", () => {
  expect(performRequest({ document })).toEqual({ op: "song_record_start", expected_document: document });
  expect(dropRequest({ document }, LIVE)).toEqual({
    op: "song_record_cancel",
    turn: 3,
    expected_document: document,
  });
});

test("the button says why it cannot start while the input is recorded", () => {
  expect(whyNotPerforming(view())).toBeNull();
  expect(whyNotPerforming(view({ recording: recording() }))).toContain("先に録音を終えて");
});

test("a result says what was laid, where it began and ended, and nothing more when all went well", () => {
  expect(told({})).toEqual({
    label: "演奏の結果",
    title: "演奏を曲に並べました (12 個)",
    detail: "小節 1 で録りはじめ、小節 17 で終わりました",
    look: "done",
  });
  const three = project({ transport: transport({ time_signature: { numerator: 3, denominator: 4 } }) });
  expect(told({ to: 6 }, { project: three })?.detail).toContain("小節 3 で終わりました");
});

test("knob movements are counted, and a value that could not be written draws attention with its name", () => {
  expect(told({ knobs: 3 })).toMatchObject({ title: "演奏を曲に並べました (12 個 · つまみ 3 つ)", look: "done" });
  expect(told({ placed: 0, knobs: 1 })?.title).toBe("つまみの動きを曲に書きました (1 つ)");
  const left = { track: "master", target: { type: "track_mix", param: "volume_db" }, message: "" } as const;
  const text = told({ knobs_left_out: [{ ...left, reason: "document_full" }] });
  expect(text?.look).toBe("troubled");
  expect(text?.detail).toMatch(/「Master · 音量」は、曲全体の/u);
});

test("an end that was not asked for, copies and what was left out are told", () => {
  const text = told({ end: "transport_stopped", from_copies: 2, left_out: 1 });
  expect(text?.look).toBe("troubled");
  for (const part of ["曲が止まった", "2 個は、録っているあいだに消えた", "1 個は、短すぎる"])
    expect(text?.detail).toContain(part);
});

test("stopping the song is an ordinary end; one that nobody asked for draws attention", () => {
  const looks = (["transport_stopped", "moved", "output_lost", "crowded"] as const).map((end) => told({ end })?.look);
  expect(looks).toEqual(["done", "troubled", "troubled", "troubled"]);
});

test("the end of the punch range is what was asked for, also when a knob goes back outside it", () => {
  const left = { track: "master", target: { type: "track_mix", param: "volume_db" }, message: "" } as const;
  const text = told({ end: "punched_out", knobs: 1, knobs_left_out: [{ ...left, reason: "outside_punch" }] });
  expect(text?.look).toBe("done");
  expect(text?.detail).toContain("パンチの範囲が終わったので、そこまでを録りました");
  expect(text?.detail).toMatch(/「Master · 音量」は、パンチの範囲の外では、触る前の値のまま/u);
  const empty = told({ end: "punched_out", placed: 0, changed: false });
  expect(empty).toMatchObject({ title: "曲は変わっていません", look: "troubled" });
  expect(empty?.detail).toContain("パンチの範囲の中では、何も演奏していません");
});

test("a performance that is not in the song says so, with the reason", () => {
  expect(told({ changed: false, placed: 0, problem: "too many" })).toMatchObject({
    title: "演奏を曲に並べられませんでした",
    look: "troubled",
  });
  expect(told({ changed: false, placed: 0, problem: "too many" })?.detail).toContain("理由: too many");
  expect(told({ changed: false, placed: 0 })?.title).toBe("曲は変わっていません");
  expect(told({ placed: 0 })?.title).toBe("曲の、止めていたところを空けました");
  expect(told({ from: null, to: null, changed: false, end: "output_lost" })?.title).toBe("演奏を録りませんでした");
});

test("nothing is told while one is recorded, after it was put away, or when a wait was ended by hand", () => {
  expect(told({}, { song_recording: LIVE })).toBeNull();
  expect(performedText(view({ song_recorded: recorded() }), [resultName(recorded())])).toBeNull();
  expect(told({ from: null, to: null, changed: false })).toBeNull();
  expect(performedText(view(), [])).toBeNull();
});

test("another document hears only of a performance that was dropped for it", () => {
  const other = "00000000000000a1.9";
  expect(told({ document: other })).toBeNull();
  expect(told({ document: other, end: "document_replaced", changed: false })?.title).toContain("捨てました");
});

const undoableAt = (revision: number, change: Partial<SongRecorded> = {}) =>
  isUndoable(view({ revision, song_recorded: recorded(change) }));

test("undo is offered only while it would undo this performance", () => {
  expect([
    undoableAt(5),
    undoableAt(6),
    undoableAt(5, { changed: false }),
    undoableAt(5, { document: "00000000000000a1.9" }),
  ]).toEqual([true, false, false, false]);
  expect(isUndoable(view())).toBe(false);
});

const answered = (change: Partial<View>): Delivery => ({
  sent: true,
  request: performRequest({ document }),
  outcome: { ok: true, view: view(change) },
  dropped: 0,
});
const refused: Delivery = {
  sent: true,
  request: performRequest({ document }),
  outcome: { ok: false, refusal: { kind: "not_recording", message: "nothing is being recorded" } },
  dropped: 0,
};
const leaving = (current: Partial<View>, delivery: Delivery, later: View | null = null) => {
  const send = vi.fn<Parameters<typeof layFirst>[1]>().mockResolvedValue(delivery);
  return { send, laid: layFirst(view(current), send, () => Promise.resolve(later)) };
};

test("leaving a document lays a performance that began, and sends nothing otherwise", async () => {
  const none = leaving({ song_recording: { turn: 3, clips: 0, knobs: 0 } }, refused);
  await expect(none.laid).resolves.toMatchObject({ problem: null });
  expect(none.send).not.toHaveBeenCalled();
  const one = leaving({ song_recording: LIVE }, answered({ revision: 5, dirty: true, song_recorded: recorded() }));
  await expect(one.laid).resolves.toMatchObject({ view: { revision: 5, dirty: true }, problem: null });
  expect(one.send).toHaveBeenCalledExactlyOnceWith(layRequest({ document }, LIVE));
});

test("a performance that could not be laid or ended is a problem; one that ended by itself just before is not", async () => {
  const failed = recorded({ changed: false, problem: "too many" });
  const { laid } = leaving({ song_recording: LIVE }, answered({ song_recorded: failed }));
  await expect(laid).resolves.toMatchObject({ problem: "演奏を曲に並べられませんでした: too many" });
  const ended = leaving({ song_recording: LIVE }, refused, view({ song_recorded: recorded() }));
  await expect(ended.laid).resolves.toMatchObject({ problem: null });
  const stuck = leaving({ song_recording: LIVE }, refused, view({ song_recording: LIVE }));
  const { problem } = await stuck.laid;
  expect(problem).toContain("終えられませんでした");
});
