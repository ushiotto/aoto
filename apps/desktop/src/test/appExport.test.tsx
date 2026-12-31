// 音の書き出し: ダイアログで選ぶ、保存先を尋ねる、始まったら閉じる、結果を片づけるまで出す。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { ExportReport, Job, Refusal } from "../types";
import { answering, endJob, external, NEXT_DOC, renderApp, serve, tellExport } from "./appHarness";
import { settled } from "./chainHarness";
import { choose, dialog, news, open, ORDER, OUT, press, REQUEST, sent, type } from "./exportHarness";
import { view } from "./fixtures";

vi.mock(import("../api"));

const JOB: Job = { id: "00000000000000a1.9", kind: "export", state: "running", done_bytes: 0 };
const REPORT: ExportReport = {
  frames: 96000,
  seconds: 2,
  peak_db: -6,
  rms_db: -20,
  samples_over_0db: 0,
  lufs: -18,
  loudness_range: null,
  true_peak_db: -5.8,
};
const FULL: Refusal = {
  kind: "rejected",
  message: "not enough space",
  app: { name: "no_room", of: { needed: 2048, free: 1024 } },
};
const FULL_TEXT = "ディスクの空きが足りません。2.0 KiB 要りますが、空きは 1.0 KiB です";

beforeEach(() => {
  serve(view({ path: "/music/night.aoto" }));
  vi.mocked(api.pickFileToExport).mockReset().mockResolvedValue(OUT);
});

test("the scene of the selected slot is written, the dialog closes when it starts, and the result stays", async () => {
  await open();
  answering({ started: JOB.id, export: JOB });
  await press("書き出す…");
  expect(api.pickFileToExport).toHaveBeenCalledWith("/music/night.wav");
  expect(sent()).toEqual([REQUEST]);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  tellExport({ ...JOB, done_bytes: 1048576, total_bytes: 4194304 });
  expect(screen.getByRole("group", { name: "音の書き出し" }).textContent).toContain("25%");
  expect(news()).toBeNull();
  tellExport(null);
  endJob(JOB.id, REQUEST, { exported: { ...REPORT, samples_over_0db: 3 } });
  await settled();
  expect(news()?.textContent).toContain("night.wav を書き出しました · 0:02.0 · ピーク -6.0 dB");
  expect(news()?.textContent).toContain("3 個");
  fireEvent.click(screen.getByRole("button", { name: "書き出しの結果を片づける" }));
  expect(news()).toBeNull();
});

test("a refusal stays in the dialog, and the second try does not ask for the file again", async () => {
  await open();
  answering(FULL);
  await press("書き出す…");
  expect(dialog().getByRole("alert").textContent).toContain(FULL_TEXT);
  answering({ exported: REPORT });
  choose("形式", "i16");
  expect(dialog().queryByRole("alert")).toBeNull();
  await press("書き出す");
  expect(api.pickFileToExport).toHaveBeenCalledTimes(1);
  expect(sent()).toEqual([REQUEST, { op: "export", order: { ...ORDER, format: "i16" } }]);
  expect(news()?.textContent).toContain("night.wav を書き出しました");
  // 置き換えてよいかは、書き出すたびに尋ねる。
  fireEvent.click(screen.getByRole("button", { name: "音を書き出す" }));
  await press("書き出す…");
  expect(api.pickFileToExport).toHaveBeenCalledTimes(2);
});

test("the file can be chosen again, and giving up the choice sends nothing", async () => {
  vi.mocked(api.pickFileToExport).mockResolvedValueOnce(null);
  await open();
  await press("書き出す…");
  expect(sent()).toEqual([]);
  answering(FULL);
  await press("書き出す…");
  vi.mocked(api.pickFileToExport).mockResolvedValueOnce("/other/b.wav");
  await press("保存先を選び直す…");
  expect(dialog().getByText("保存先: b.wav")).toBeDefined();
  expect(sent()).toHaveLength(1);
});

test("what cannot start says why, and asks for no file", async () => {
  await open();
  choose("書き出すもの", "playing");
  expect(dialog().getByText(/何も鳴っていません/u)).toBeDefined();
  expect(dialog().getByRole("button", { name: "書き出す…" }).getAttribute("aria-disabled")).toBe("true");
  await press("書き出す…");
  choose("書き出すもの", "scene");
  tellExport(JOB);
  expect(dialog().getByText(/ほかの書き出しが進んでいます/u)).toBeDefined();
  await press("書き出す…");
  expect(api.pickFileToExport).not.toHaveBeenCalled();
  expect(sent()).toEqual([]);
});

test("a failure on the way is told after the dialog has closed, but one that was asked for is not", async () => {
  await open();
  answering({ started: JOB.id, export: JOB });
  await press("書き出す…");
  endJob(JOB.id, REQUEST, FULL);
  await settled();
  expect(news()?.textContent).toContain("night.wav を書き出せませんでした");
  expect(news()?.textContent).toContain(FULL_TEXT);
  fireEvent.click(screen.getByRole("button", { name: "音を書き出す" }));
  await press("書き出す…");
  expect(news()).toBeNull();
  endJob(JOB.id, REQUEST, { kind: "cancelled", message: "cancelled" });
  await settled();
  expect(news()).toBeNull();
});

test("a document that is replaced while the file is chosen is not written", async () => {
  const picked = vi.fn<() => void>();
  vi.mocked(api.pickFileToExport).mockReturnValueOnce(
    new Promise((resolve) => {
      picked.mockImplementation(() => {
        resolve(OUT);
      });
    }),
  );
  await open();
  await press("書き出す…");
  act(() => {
    external({ document: NEXT_DOC }, { op: "new" });
  });
  picked();
  await settled();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(sent()).toEqual([]);
});

test("while the file is being chosen, a second press asks for nothing", async () => {
  const picked = vi.fn<() => void>();
  vi.mocked(api.pickFileToExport).mockReturnValueOnce(
    new Promise((resolve) => {
      picked.mockImplementation(() => {
        resolve(OUT);
      });
    }),
  );
  await open();
  answering({ exported: REPORT });
  await press("書き出す…");
  await press("書き出す…");
  expect(api.pickFileToExport).toHaveBeenCalledTimes(1);
  picked();
  await settled();
  expect(sent()).toEqual([REQUEST]);
});

test("a refusal that comes after Escape is told in the bottom bar", async () => {
  await open();
  const refused = vi.fn<() => void>();
  vi.mocked(api.execute).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        refused.mockImplementation(() => {
          resolve({ ok: false, refusal: FULL });
        });
      }),
  );
  await press("書き出す…");
  expect(sent()).toEqual([REQUEST]);
  fireEvent.keyDown(dialog().getByRole("button", { name: "書き出す" }), { key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  refused();
  await settled();
  expect(screen.getByRole("contentinfo").textContent).toContain(FULL_TEXT);
});

test("a range of the song is not carried over to another document", async () => {
  await open();
  choose("書き出すもの", "song");
  type("書き出す範囲の終わり", "16");
  act(() => {
    external({ document: NEXT_DOC }, { op: "new" });
  });
  await settled();
  fireEvent.click(screen.getByRole("button", { name: "音を書き出す" }));
  choose("書き出すもの", "song");
  expect(dialog().getByRole("textbox", { name: "書き出す範囲の終わり" })).toHaveProperty("value", "");
});

test("Shift+Command+E opens it, Tab goes through the fields, and Escape gives the focus back", async () => {
  await renderApp();
  const origin = screen.getByRole("button", { name: "Save" });
  origin.focus();
  fireEvent.keyDown(origin, { key: "E", metaKey: true, shiftKey: true });
  const start = dialog().getByRole("button", { name: "書き出す…" });
  expect(document.activeElement).toBe(start);
  fireEvent.keyDown(start, { key: "Tab" });
  const what = dialog().getByRole("combobox", { name: "書き出すもの" });
  expect(document.activeElement).toBe(what);
  fireEvent.keyDown(what, { key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(document.activeElement).toBe(origin);
});
