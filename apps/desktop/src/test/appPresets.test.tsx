// プリセットの欄の一覧: 読む、探す、当てられない理由、画面の外の変更、長い一覧。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { endJob, external, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { present } from "./present";
import {
  chainPreset,
  click,
  ENTRIES,
  jobOf,
  libraryBecomes,
  listReads,
  listSlowly,
  names,
  ONLY_TRACK,
  openChainPresets,
  openFilterPresets,
  openLibrary,
  panel,
  preset,
  rowOf,
  search,
} from "./presetScene";

vi.mock(import("../api"));

const why = (name: string) => present(rowOf(name).querySelector(".preset-load")).getAttribute("aria-label");

test("the chain offers what fits first, says whose it is, and why the rest does not fit", async () => {
  await openLibrary();
  await openChainPresets();
  expect(listReads()).toBe(1);
  expect(document.activeElement).toBe(search());
  expect(names()).toEqual(["factory:Acid", "factory:Dark", "Bass", "Warm", "Broken", "Future"]);
  expect(rowOf("factory:Acid").textContent).toContain("aoto");
  expect(rowOf("Bass").textContent).toContain("自分");
  expect(rowOf("Broken").textContent).toContain("it is not a preset");
  expect(rowOf("Future").textContent).toContain("aoto を更新すると使えます");
  for (const broken of ["Broken", "Future"]) {
    expect(rowOf(broken).querySelector("button")).toHaveProperty("disabled", true);
    expect(rowOf(broken).querySelectorAll("button")).toHaveLength(1);
  }
  expect(rowOf("factory:Acid").querySelectorAll("button")).toHaveLength(1);
  expect(rowOf("Bass").querySelectorAll("button")).toHaveLength(3);
});

test("whether a preset fits is what the app said, for the role and for the device that is replaced", async () => {
  await openLibrary();
  await openChainPresets("Room");
  expect(why("Bass")).toBe("Bass はここでは使えません: 音源のあるプリセット");
  expect(panel().getByText("ここでは使えない: 音源のあるプリセット")).toBeDefined();
  // アプリの英語のわけは、CLI のもの。
  expect(panel().queryByText(new RegExp(ONLY_TRACK, "u"))).toBeNull();
  expect(why("Warm")).toBe("Warm を当てる");
  await click("プリセットの欄を閉じる");
  await openFilterPresets();
  expect(why("Bass")).toContain("チェーン全体のプリセット");
  expect(why("Warm")).toBe("Warm を当てる");
  await click("プリセットの欄を閉じる");
  await click("Bass 1 Source");
  await click("Bass 1 Source のプリセット");
  expect(why("Warm")).toContain("エフェクトのプリセット");
});

test("part of the name finds a preset, in any case", async () => {
  await openLibrary();
  await openChainPresets();
  fireEvent.change(search(), { target: { value: "wAR" } });
  expect(names()).toEqual(["Warm"]);
  fireEvent.change(search(), { target: { value: "factory" } });
  expect(names()).toEqual([]);
  expect(panel().getByText("その名前のプリセットはありません")).toBeDefined();
});

test("a library that cannot be read says why and what to do, and never looks empty; it can be read again", async () => {
  await openLibrary({ kind: "rejected", message: "the folder is not there" });
  await openChainPresets();
  expect(panel().getByRole("alert").textContent).toContain("the folder is not there");
  expect(panel().getByText(/つないでから読み直してください/u)).toBeDefined();
  expect(panel().queryByText(/プリセットはありません/u)).toBeNull();
  expect(panel().queryByText("読んでいます…")).toBeNull();
  expect(screen.getByRole("button", { name: "保存…" })).toHaveProperty("disabled", true);
  libraryBecomes(ENTRIES);
  await click("読み直す");
  expect(names()).toHaveLength(6);
});

test("a list that takes time is a job: it does not look empty meanwhile", async () => {
  await openLibrary();
  const job = jobOf("library");
  listSlowly(job);
  await openChainPresets();
  expect(panel().getByText("読んでいます…")).toBeDefined();
  endJob(job.id, { op: "preset_list" }, { presets: { folder: "/x", presets: [preset()] } });
  await settled();
  expect(names()).toEqual(["Warm"]);
});

test("a change of the library from outside is read while the panel is open, and only then", async () => {
  await openLibrary();
  await openChainPresets();
  libraryBecomes([chainPreset({ name: "New" })]);
  act(() => {
    external({}, { op: "preset_save", name: "New", track: 1 });
  });
  await settled();
  expect(names()).toEqual(["New"]);
  expect(listReads()).toBe(2);
  act(() => {
    external({}, { op: "show" });
  });
  await click("プリセットの欄を閉じる");
  act(() => {
    external({}, { op: "preset_delete", seen: "x", name: "New" });
  });
  await settled();
  expect(listReads()).toBe(2);
});

test("a change from outside that cannot be read is told in the panel, and the old list is gone", async () => {
  await openLibrary();
  await openChainPresets();
  expect(names()).toHaveLength(6);
  libraryBecomes({ kind: "rejected", message: "the library is away" });
  act(() => {
    external({}, { op: "preset_save", name: "New", track: 1 });
  });
  await settled();
  expect(panel().getByText(/the library is away/u)).toBeDefined();
  expect(names()).toEqual([]);
  expect(document.querySelector(".status .line")?.textContent).toContain("preset-save");
});

test("of 2,000 presets only those in sight are drawn, and what was left out is said", async () => {
  const many = Array.from({ length: 2000 }, (_, at) => chainPreset({ name: `P${at}` }));
  serve();
  await openLibrary();
  libraryBecomes(many, 30);
  await openChainPresets();
  expect(names().length).toBeLessThan(40);
  expect(panel().getByText(/ほかの 30 件は出ていません/u)).toBeDefined();
  const list = panel().getByRole("list", { name: "プリセット" });
  list.scrollTop = 38_000;
  fireEvent.scroll(list);
  expect(names()).toContain("P1000");
  expect(names()).not.toContain("P0");
  expect(names().length).toBeLessThan(40);
});
