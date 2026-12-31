// テイクの一覧: 読む、選んだ空のスロットに入れる、尋ねてから捨てる。
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Request } from "../types";
import { answering, endJob, external, NEXT_DOC, renderApp, requests, seen, serve, tellJob } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { listTakesSlowly, recordingBecomes, takesBecome } from "./recordingHarness";
import { kept, filled, lappedTake, openTakes, storedTake, studio, TAKE, takeList, takeResult } from "./recordingScene";
import { present } from "./present";

vi.mock(import("../api"));

const dialog = () => within(screen.getByRole("alertdialog"));
const rows = () => dialog().getAllByRole("listitem");
const press = async (name: string | RegExp) => {
  fireEvent.click(dialog().getByRole("button", { name }), { detail: 1 });
  await settled();
};
const reads = () => vi.mocked(api.execute).mock.calls.filter(([request]) => request.op === "take_list").length;
const RECOVER = { op: "take_recover", take: TAKE, slot: { track: { id: 12 }, scene: { id: 2 } } } as const;

beforeEach(() => {
  serve(view({ project: studio() }));
});

test("the list is read when it opens, and says where a take would go", async () => {
  await renderApp();
  await openTakes(takeList(storedTake(), storedTake({ take: "b.1", scene_name: "Chorus" })));
  expect(reads()).toBe(1);
  expect(rows().map((row) => row.querySelector("strong")?.textContent)).toEqual([
    "2026-12-24 21:30:00 (b.1) · Voice › Chorus",
    `2026-12-24 21:30:00 (${TAKE}) · Voice › Verse`,
  ]);
  expect(dialog().getByText("入れる先: Voice › シーン 2")).toBeDefined();
  await press("閉じる (Esc)");
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("a take goes into the slot that was chosen, and the list is read again", async () => {
  await renderApp();
  await openTakes();
  takesBecome(takeList(storedTake({ state: "published" })));
  await press(/をスロットに入れる$/u);
  expect(requests()).toEqual([{ ...RECOVER, ...seen(0) }]);
  expect(reads()).toBe(2);
  expect(rows()[0]?.textContent).toContain("クリップにした");
});

test("a recovery that takes time is waited for, and its refusal is said in the list", async () => {
  await renderApp();
  await openTakes();
  const job = { id: "00000000000000b1.3", kind: "take", state: "running", done_bytes: 0 } as const;
  answering({ started: job.id, job });
  await press(/をスロットに入れる$/u);
  tellJob(job);
  expect(dialog().getByText(/録音したテイクの取り込み/u)).toBeDefined();
  expect(reads()).toBe(1);
  const request: Request = { ...RECOVER, ...seen(0) };
  endJob(job.id, request, { kind: "rejected", message: "the take is damaged" });
  await settled();
  expect(dialog().getByRole("alert").textContent).toContain("the take is damaged");
  expect(reads()).toBe(2);
});

test("without an empty slot a take cannot go anywhere, and a slot filled in between is not used", async () => {
  await renderApp();
  await openTakes();
  external({ project: filled() }, { op: "show" }, false);
  await press(/をスロットに入れる$/u);
  expect(requests()).toEqual([]);
  expect(dialog().getByRole("alert").textContent).toContain("もう空ではない");
  act(() => {
    external({ project: filled() }, { op: "show" });
  });
  expect(dialog().getByRole("button", { name: /をスロットに入れる$/u })).toHaveProperty("disabled", true);
  expect(dialog().getByText(/空のスロットを選んでから/u)).toBeDefined();
});

test("discarding asks first, naming the take, its date and its length, and Escape loses nothing", async () => {
  await renderApp();
  await openTakes();
  await press(/を捨てる$/u);
  for (const word of ["Voice › Verse", "2026-12-24 21:30", "2.0 秒", "元には戻せません"])
    expect(screen.getByRole("alertdialog").textContent).toContain(word);
  expect(present(document.activeElement).textContent).toBe("戻る");
  fireEvent.keyDown(present(document.activeElement), { key: "Escape" });
  await settled();
  expect(rows()).toHaveLength(1);
  expect(requests()).toEqual([]);

  await press(/を捨てる$/u);
  takesBecome(takeList());
  await press("捨てる");
  expect(requests()).toEqual([{ op: "take_discard", take: TAKE, ...seen(0) }]);
  expect(dialog().getByText("テイクはありません")).toBeDefined();
});

test("two punches of the same place, minute and length have different buttons and different questions", async () => {
  await renderApp();
  const later = storedTake({ take: "b.1", started_ms: storedTake().started_ms + 10_000 });
  await openTakes(takeList(storedTake(), later));
  const names = dialog()
    .getAllByRole("button", { name: /(?:を捨てる|をスロットに入れる)$/u })
    .map((element) => element.getAttribute("aria-label"));
  expect(new Set(names).size).toBe(4);
  await press(/21:30:10.*を捨てる$/u);
  expect(screen.getByRole("alertdialog").textContent).toContain("21:30:10");
  await press("捨てる");
  expect(requests()).toEqual([{ op: "take_discard", take: "b.1", ...seen(0) }]);
});

test("a held Enter on the row does not agree to the question", async () => {
  await renderApp();
  await openTakes();
  const row = dialog().getByRole("button", { name: /を捨てる$/u });
  row.focus();
  fireEvent.keyDown(row, { key: "Enter" });
  await press(/を捨てる$/u);
  const focused = present(document.activeElement);
  expect(focused.textContent).toBe("戻る");
  expect(fireEvent.keyDown(focused, { key: "Enter", repeat: true })).toBe(false);
  expect(requests()).toEqual([]);
});

test("the second click of a double click on the row does not agree to the question", async () => {
  await renderApp();
  await openTakes();
  await press(/を捨てる$/u);
  fireEvent.click(dialog().getByRole("button", { name: "捨てる" }), { detail: 2 });
  await settled();
  expect(requests()).toEqual([]);
});

test("a discard that is refused says why and keeps the list", async () => {
  await renderApp();
  await openTakes();
  answering({ kind: "take_in_use", message: "it is being recorded" });
  await press(/を捨てる$/u);
  await press("捨てる");
  expect(dialog().getByRole("alert").textContent).toContain("録音しているか");
  expect(rows()).toHaveLength(1);
});

test("a take opens into its laps, any of which goes into the slot, and one that lost its laps closes", async () => {
  await renderApp();
  await openTakes(takeList(lappedTake(), storedTake({ take: "b.1", scene_name: "Chorus" })));
  expect(rows()).toHaveLength(2);
  const opener = () => dialog().getByRole("button", { name: /の周$/u });
  expect(opener().getAttribute("aria-expanded")).toBe("false");
  opener().focus();
  await press(/の周$/u);
  expect(opener().getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement).toBe(opener());
  expect(rows()).toHaveLength(5);
  await press(/の 1 周め をスロットに入れる$/u);
  expect(requests()).toEqual([{ ...RECOVER, lap: 1, ...seen(0) }]);
  // 読み直しても、開いたまま。
  expect(rows()).toHaveLength(5);
  await press(/の周$/u);
  expect(rows()).toHaveLength(2);
  await press(/の周$/u);
  takesBecome(takeList());
  await press(/の 3 周め をスロットに入れる$/u);
  expect(dialog().queryAllByRole("listitem")).toEqual([]);
});

test("a take that is being recorded can be neither used nor discarded", async () => {
  await renderApp();
  await openTakes(takeList(storedTake({ state: "recording" })));
  expect(dialog().getByRole("button", { name: /をスロットに入れる$/u })).toHaveProperty("disabled", true);
  expect(dialog().getByRole("button", { name: /を捨てる$/u })).toHaveProperty("disabled", true);
});

test("a recording that ends while the list is open brings the list up to date, once", async () => {
  await renderApp();
  await openTakes(takeList());
  takesBecome(takeList(storedTake()));
  recordingBecomes({ take: takeResult({ fate: kept() }) });
  await waitFor(() => {
    expect(rows()).toHaveLength(1);
  });
  act(() => {
    external({}, { op: "show" });
  });
  await settled();
  expect(reads()).toBe(2);
});

test("takes belong to no document: another one leaves the list open, but a press meant for the old one is not sent", async () => {
  await renderApp();
  await openTakes();
  external({ project: studio(), document: NEXT_DOC }, { op: "new" }, false);
  await press(/をスロットに入れる$/u);
  expect(requests()).toEqual([]);
  expect(dialog().getByRole("alert").textContent).toContain("別の文書");
  act(() => {
    external({}, { op: "show" });
  });
  expect(rows()).toHaveLength(1);
});

test("a list that cannot be read says why instead of saying there are no takes", async () => {
  takesBecome({ kind: "job_running", message: "an import is running" });
  serve(view({ project: studio(), take: takeResult() }));
  takesBecome({ kind: "job_running", message: "an import is running" });
  await renderApp();
  fireEvent.click(screen.getByRole("button", { name: "録ったテイクの一覧" }));
  await settled();
  expect(dialog().getByRole("alert").textContent).toContain("an import is running");
  expect(dialog().queryByText("テイクはありません")).toBeNull();
  expect(dialog().queryByText("読んでいます…")).toBeNull();
});

test("a list that takes time to read is a job: it is waited for, and does not look empty meanwhile", async () => {
  serve(view({ project: studio(), take: takeResult() }));
  await renderApp();
  const job = { id: "00000000000000b1.4", kind: "take", state: "running", done_bytes: 0 } as const;
  listTakesSlowly(job);
  fireEvent.click(screen.getByRole("button", { name: "録ったテイクの一覧" }));
  await settled();
  expect(dialog().getByText("読んでいます…")).toBeDefined();
  expect(dialog().queryByRole("alert")).toBeNull();
  endJob(job.id, { op: "take_list" }, { takes: takeList(storedTake()) });
  await settled();
  expect(rows()).toHaveLength(1);
  expect(reads()).toBe(1);
});

test("a take that cannot be read is listed with its problem and can be discarded", async () => {
  await renderApp();
  await openTakes({ takes: [], unreadable: [{ take: "x.0", problem: "bad header", bytes: 10 }], bytes: 10 });
  expect(rows()[0]?.textContent).toContain("bad header");
  await press("x.0 を捨てる");
  await press("捨てる");
  expect(requests()).toEqual([{ op: "take_discard", take: "x.0", ...seen(0) }]);
});
