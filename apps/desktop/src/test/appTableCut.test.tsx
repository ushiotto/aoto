// 音から表を切る欄: 値が決まるたびに切るところを尋ね、同じ選び方のまま、1 回の依頼で切る。
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Job, Request } from "../types";
import { endJob, external, requests, seen, serve, tellJob } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import {
  asked,
  button,
  cuts,
  cutting,
  face,
  figure,
  GROWL,
  openCutter,
  openGrowl,
  ORDER,
  PREFIX,
  ready,
  REPORT,
  said,
  SONG,
} from "./tableCutScene";

vi.mock(import("../api"));
beforeEach(() => {
  serve(view({ project: SONG }));
});

test("choosing a sound asks where it is cut, and the button cuts just that with one request", async () => {
  const user = await openGrowl();
  expect(cuts()).toEqual([
    { op: "table_cut", order: { ...ORDER, dry_run: true, outline: true }, expected_document: seen().expected_document },
  ]);
  expect(figure().querySelector(".cut-pitched")?.getAttribute("d")).toBe("M0 0V24");
  expect(figure().querySelector(".cut-unpitched")?.getAttribute("d")).toBe("M500 0V12");
  expect(face().getByText(/^波形 2 個 · 1 個は、高さが/u)).toBeDefined();
  await user.click(button());
  await waitFor(() => {
    expect(cuts().at(-1)).toEqual({ op: "table_cut", order: ORDER, ...seen(0) });
  });
  expect(await screen.findByText(/aoto --live table-cut/u)).toBeDefined();
  // 続けて切り直せるように、開いたまま。
  expect(button()).toBeDefined();
});

test("a value is asked about when it is settled, and only then", async () => {
  const user = await openGrowl();
  const waves = face().getByRole("textbox", { name: `${PREFIX} の波形の数` });
  await user.clear(waves);
  await user.type(waves, "8");
  expect(asked()).toHaveLength(1);
  await user.keyboard("{Enter}");
  await waitFor(() => {
    expect(asked().at(-1)?.waves).toBe(8);
  });
  await user.selectOptions(face().getByRole("combobox", { name: `${PREFIX} の 1 周期の決め方` }), "note");
  await user.selectOptions(face().getByRole("combobox", { name: `${PREFIX} のつなぎ目を混ぜる長さ` }), "0");
  await waitFor(() => {
    expect(asked().at(-1)).toMatchObject({ waves: 8, fade: 0, cycle: { type: "note", note: 45 } });
  });
  // 選べない値は、尋ねずに、わけを言う。
  const before = asked().length;
  await user.clear(waves);
  await user.type(waves, "999{Enter}");
  await waitFor(() => {
    expect(said()).toContain("1〜256");
  });
  expect(asked()).toHaveLength(before);
});

test("the ends of the range move by keyboard and by dragging, asked about when let go", async () => {
  const user = await openGrowl();
  const start = face().getByRole("slider", { name: `${PREFIX} の切り始め` });
  start.focus();
  await user.keyboard("{ArrowRight}");
  await waitFor(() => {
    expect(asked().at(-1)?.start).toBe(10);
  });
  await user.keyboard("{Shift>}{ArrowRight}{/Shift}");
  await waitFor(() => {
    expect(asked().at(-1)?.start).toBe(11);
  });
  expect(start.getAttribute("aria-valuenow")).toBe("11");

  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 528, 96));
  const before = asked().length;
  const end = face().getByRole("slider", { name: `${PREFIX} の切り終わり` });
  fireEvent.pointerDown(end, { button: 0, pointerId: 3, clientX: 514 });
  fireEvent.pointerMove(end, { buttons: 1, pointerId: 3, clientX: 264 });
  expect(end.getAttribute("aria-valuenow")).toBe("500");
  await settled();
  expect(asked()).toHaveLength(before);
  fireEvent.pointerUp(end, { pointerId: 3, clientX: 264 });
  await waitFor(() => {
    expect(asked().at(-1)).toMatchObject({ start: 11, end: 500 });
  });
});

test("while another job runs the button says why it waits, and it is asked once the job has ended", async () => {
  ready();
  const user = await openCutter();
  expect(said()).toContain("先に、切る音を選ぶ");
  const bounce: Job = { id: "9.1", kind: "bounce", state: "running", done_bytes: 0 };
  tellJob(bounce);
  await user.click(face().getByRole("button", { name: /growl\.wav/u }));
  expect(said()).toBe("「トラックのバウンス」が終わるのを待っています");
  expect(asked()).toEqual([]);
  tellJob(null);
  await waitFor(() => {
    expect(asked()).toHaveLength(1);
  });
  await waitFor(() => {
    expect(button()).toHaveProperty("disabled", false);
  });
});

test("a newer choice stops the older question, whose marks stay pale until the new answer", async () => {
  const user = await openGrowl();
  let turn = 0;
  const running = (): Job => ({ id: `5.${turn}`, kind: "table_ask", state: "running", done_bytes: 0 });
  cutting(() => {
    turn += 1;
    return { started: running().id, job: running() };
  });
  const way = face().getByRole("combobox", { name: `${PREFIX} の 1 周期の決め方` });
  await user.selectOptions(way, "frames");
  await waitFor(() => {
    expect(asked()).toHaveLength(2);
  });
  tellJob(running());
  expect(figure().querySelector(".cut-marks")?.classList.contains("stale")).toBe(true);
  expect(button()).toHaveProperty("disabled", true);
  // 自分の問いを、ほかの仕事とは言わない。
  expect(said()).toBe("切るところを調べています");
  await user.selectOptions(way, "note");
  await waitFor(() => {
    expect(requests().filter((request) => request.op === "job_cancel")).toEqual([{ op: "job_cancel", job: "5.1" }]);
  });
  expect(asked()).toHaveLength(2);
  const older: Request = { op: "table_cut", order: ORDER };
  endJob("5.1", older, { kind: "cancelled", message: "cancelled" });
  tellJob(null);
  await waitFor(() => {
    expect(asked().at(-1)?.cycle).toEqual({ type: "note", note: 45 });
  });
  endJob("5.2", older, { table_cut: REPORT });
  await waitFor(() => {
    expect(button()).toHaveProperty("disabled", false);
  });
});

test("a sound that cannot be cut says why, and closing the panel gives the focus back", async () => {
  cutting(() => ({ kind: "rejected", message: "the sound is silent" }));
  const user = await openCutter();
  await user.click(face().getByRole("button", { name: /hiss\.wav/u }));
  await waitFor(() => {
    expect(said()).toContain("the sound is silent");
  });
  expect(asked()).toHaveLength(1);
  await user.keyboard("{Escape}");
  expect(face().queryByRole("button", { name: "切って鳴らす" })).toBeNull();
  expect(document.activeElement).toBe(face().getByRole("button", { name: "音から切る…" }));
});

test("a file that is not in the project is cut by its path, and a new content of a sound is asked about again", async () => {
  vi.mocked(api.pickAudioFile).mockResolvedValueOnce("/sounds/saw.wav");
  ready();
  const user = await openCutter();
  await user.click(face().getByRole("button", { name: "ファイルから…" }));
  await waitFor(() => {
    expect(asked().at(-1)?.source).toEqual({ type: "file", path: "/sounds/saw.wav" });
  });
  await user.click(face().getByRole("button", { name: /growl\.wav/u }));
  await waitFor(() => {
    expect(asked()).toHaveLength(2);
  });
  const assets = [{ ...GROWL, source: { ...GROWL.source, content: { bytes: 5, sha256: "cc" } } }];
  external({ revision: 1, project: { ...SONG, assets } }, { op: "show" });
  await waitFor(() => {
    expect(asked()).toHaveLength(3);
  });
});

test("while it is being cut the button says so, and the same cut cannot be sent twice", async () => {
  const user = await openGrowl();
  cutting(() => ({ started: "7.1" }));
  await user.click(button());
  await waitFor(() => {
    expect(said()).toBe("切っています");
  });
  await user.click(button());
  expect(cuts()).toHaveLength(2);
  endJob("7.1", { op: "table_cut", order: ORDER }, { table_cut: REPORT });
  await waitFor(() => {
    expect(button()).toHaveProperty("disabled", false);
  });
  expect(asked()).toHaveLength(1);
});
