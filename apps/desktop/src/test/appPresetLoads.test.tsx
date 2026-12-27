// プリセットを当てる: 1 回が 1 つの依頼で、続けて試せる。遅れた答え・断り・替わった文書とチェーン。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, endJob, external, holdNextAnswer, NEXT_DOC, seen, tellJob } from "./appHarness";
import { settled } from "./chainHarness";
import { project, track } from "./fixtures";
import { present } from "./present";
import {
  click,
  jobOf,
  listReads,
  loads,
  openChainPresets,
  openFilterPresets,
  openLibrary,
  panel,
  search,
  slowly,
  SONG,
} from "./presetScene";

vi.mock(import("../api"));

const TRACK = { track: { id: 10 } };
const replaced = () => loads().map((request) => request.replaces);

test("one click loads, and the next one goes on from there without an undo in between", async () => {
  await openLibrary();
  await openChainPresets();
  await click("aoto の Acid を当てる");
  await click("Bass を当てる");
  expect(loads()).toEqual([
    { op: "preset_load", name: "factory:Acid", ...TRACK, ...seen(0) },
    { op: "preset_load", name: "Bass", ...TRACK, ...seen(1) },
  ]);
  expect(panel().getByRole("status").textContent).toContain("「Bass」を当てました");
  // 当てるたびには、読み直さない。
  expect(listReads()).toBe(1);
});

test("presets that are tried on a device follow the device that took its place, also after undo", async () => {
  await openLibrary();
  await openFilterPresets();
  await click("aoto の Dark を当てる");
  await click("Warm を当てる");
  const [first, second] = replaced();
  expect(first).toEqual({ id: 1004 });
  expect(second).not.toEqual(first);
  await click("Undo");
  await click("Undo");
  expect(panel().getByText("Bass 4 Filter")).toBeDefined();
  await click("aoto の Dark を当てる");
  expect(replaced().at(-1)).toEqual({ id: 1004 });
});

test("presets that are clicked while one is loading wait for it, in the order of the clicks", async () => {
  await openLibrary();
  await openFilterPresets();
  const deliver = holdNextAnswer();
  await click("aoto の Dark を当てる");
  await click("Warm を当てる");
  expect(loads()).toHaveLength(1);
  deliver();
  await settled();
  expect(loads().map((request) => request.name)).toEqual(["factory:Dark", "Warm"]);
  expect(replaced()[1]).not.toEqual(replaced()[0]);
  expect(panel().getByText("Bass 4 Filter")).toBeDefined();
});

test("a load that is a job is waited for, and one that stopped says why; the next one still goes", async () => {
  await openLibrary();
  await openChainPresets();
  const job = jobOf("preset");
  answering(slowly("Bass", job));
  await click("Bass を当てる");
  tellJob(job);
  await click("aoto の Acid を当てる");
  expect(loads()).toHaveLength(1);
  const [first] = loads();
  endJob(job.id, present(first), { kind: "cancelled", message: "the device chain was changed, so it was not loaded" });
  await settled();
  expect(loads()).toHaveLength(2);
  expect(panel().getByRole("status").textContent).toContain("「Acid」を当てました");
});

test("a load that is refused says why in the panel", async () => {
  await openLibrary();
  await openChainPresets();
  answering({ kind: "cancelled", message: "the device chain it was for was changed" });
  await click("Bass を当てる");
  expect(panel().getByRole("alert").textContent).toContain("the device chain it was for was changed");
  expect(panel().queryByRole("status")).toBeNull();
});

test("what a load left out and took away is said", async () => {
  await openLibrary();
  await openChainPresets();
  answering({
    presets: { folder: "/x", done: { did: "loaded", name: "Bass", key_left_out: true, envelopes_removed: 3 } },
  });
  await click("Bass を当てる");
  const said = panel().getByRole("status").textContent;
  expect(said).toContain("エンベロープが 3 本");
  expect(said).toContain("鍵は入っていません");
});

test("the second click of a double click and a held Enter do not load again", async () => {
  await openLibrary();
  await openChainPresets();
  const row = screen.getByRole("button", { name: "Bass を当てる" });
  fireEvent.click(row, { detail: 1 });
  fireEvent.click(row, { detail: 2 });
  await settled();
  expect(loads()).toHaveLength(1);
  act(() => {
    row.focus();
  });
  expect(fireEvent.keyDown(row, { key: "Enter" })).toBe(true);
  expect(fireEvent.keyDown(row, { key: "Enter", repeat: true })).toBe(false);
});

test("Escape closes the panel and the focus goes back to where it was opened, on the device that is there now", async () => {
  await openLibrary();
  await openFilterPresets();
  await click("aoto の Dark を当てる");
  fireEvent.keyDown(search(), { key: "Escape" });
  await settled();
  expect(screen.queryByRole("region", { name: "プリセット" })).toBeNull();
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Bass 4 Filter のプリセット");
});

test("another document closes the panel, and a press meant for the old one is not sent", async () => {
  await openLibrary();
  await openChainPresets();
  external({ project: SONG, document: NEXT_DOC }, { op: "new" }, false);
  await click("Bass を当てる");
  expect(loads()).toEqual([]);
  expect(document.querySelector("footer")?.textContent).toContain("別の文書");
  expect(screen.queryByRole("region", { name: "プリセット" })).toBeNull();
});

test("a device that was removed from outside ends the panel; and the press sends nothing and says why", async () => {
  await openLibrary();
  await openFilterPresets();
  const without = project({ tracks: [track({ devices: track().devices.slice(0, 2) })] });
  external({ project: without }, { op: "show" }, false);
  await click("Warm を当てる");
  expect(loads()).toEqual([]);
  expect(document.querySelector("footer")?.textContent).toContain("もうありません");
  expect(screen.queryByRole("region", { name: "プリセット" })).toBeNull();
});

test("the result of a load is not there any more when the panel is opened again", async () => {
  await openLibrary();
  await openChainPresets();
  await click("Bass を当てる");
  await click("プリセットの欄を閉じる");
  await click("Bass のチェーンのプリセット");
  expect(panel().queryByRole("status")).toBeNull();
});
