// 自分のプリセット: 保存 (置き換える前に尋ねる)、名前を変える、消す (尋ねてから)。ライブラリのフォルダ。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, external, seen } from "./appHarness";
import { settled } from "./chainHarness";
import { present } from "./present";
import {
  click,
  enterName,
  libraryBecomes,
  listReads,
  names,
  openChainPresets,
  openFilterPresets,
  openLibrary,
  panel,
  preset,
  search,
  shelfRequests,
} from "./presetScene";

vi.mock(import("../api"));

const NEW = "保存するプリセットの名前";
const TRACK = { track: { id: 10 } };
const question = () => screen.queryByRole("alertdialog");
const focused = () => present(document.activeElement).textContent;

test("the chain is saved under a new name, and the list shows it", async () => {
  await openLibrary();
  await openChainPresets();
  await click("保存…");
  await enterName(NEW, "  Mine ");
  expect(shelfRequests()).toEqual([{ op: "preset_save", name: "Mine", ...TRACK, ...seen(0) }]);
  expect(names()).toContain("Mine");
  expect(listReads()).toBe(2);
  expect(panel().getByRole("status").textContent).toContain("「Mine」を保存しました");
  // 下の帯の行は、あとから読み直した一覧ではなく、保存のまま。
  expect(document.querySelector("footer")?.textContent).toContain("preset-save");
  expect(focused()).toBe("保存…");
});

test("one device is saved as it is", async () => {
  await openLibrary();
  await openFilterPresets();
  await click("保存…");
  await enterName(NEW, "Mine");
  expect(shelfRequests()).toEqual([{ op: "preset_save", name: "Mine", ...TRACK, device: { id: 1004 }, ...seen(0) }]);
});

test("a name that exists asks before it replaces, naming what is replaced; back keeps it", async () => {
  await openLibrary();
  await openChainPresets();
  await click("保存…");
  await enterName(NEW, "Bass");
  expect(shelfRequests()).toEqual([]);
  expect(question()?.textContent).toContain("Bass");
  expect(question()?.textContent).toContain("チェーン · Source, Drive");
  expect(focused()).toBe("戻る");
  expect(panel().getByRole("list", { name: "プリセット" }).hasAttribute("inert")).toBe(true);
  await click("戻る");
  expect(shelfRequests()).toEqual([]);
  await click("保存…");
  await enterName(NEW, "Bass");
  await click("置き換える");
  expect(shelfRequests()).toEqual([{ op: "preset_save", name: "Bass", ...TRACK, overwrite: true, ...seen(0) }]);
});

test.each([
  ["Broken", "読めないもの"],
  ["Future", "新しい aoto のもの"],
  ["factory:Acid", "aoto に入っているもの"],
])("the name %s cannot be replaced, and it says so without asking or sending", async (taken, why) => {
  await openLibrary();
  await openChainPresets();
  await click("保存…");
  await enterName(NEW, taken);
  expect(question()).toBeNull();
  expect(shelfRequests()).toEqual([]);
  expect(panel().getByRole("alert").textContent).toContain(why);
  // 打ち直せる。
  expect(panel().getByRole("textbox", { name: NEW })).toBeDefined();
});

test("a refusal by the app (another spelling of a name) is said, and the list is read again", async () => {
  await openLibrary();
  await openChainPresets();
  answering({ kind: "rejected", message: 'there is already a preset named "Bass"' });
  await click("保存…");
  await enterName(NEW, "bass");
  expect(panel().getByRole("alert").textContent).toContain('there is already a preset named "Bass"');
  expect(listReads()).toBe(2);
});

test("an empty name and Escape save nothing", async () => {
  await openLibrary();
  await openChainPresets();
  await click("保存…");
  await enterName(NEW, "  ");
  expect(focused()).toBe("保存…");
  await click("保存…");
  fireEvent.keyDown(panel().getByRole("textbox", { name: NEW }), { key: "Escape" });
  await settled();
  expect(focused()).toBe("保存…");
  expect(panel().queryByRole("textbox", { name: NEW })).toBeNull();
  expect(shelfRequests()).toEqual([]);
});

test("a preset is renamed in its row", async () => {
  await openLibrary();
  await openChainPresets();
  await click("Warm の名前を変える");
  await enterName("Warm の新しい名前", "Cold");
  expect(shelfRequests()).toEqual([{ op: "preset_rename", from: "Warm", to: "Cold", ...seen(0) }]);
  expect(names()).toContain("Cold");
  expect(document.activeElement).toBe(search());
  await click("Cold の名前を変える");
  await enterName("Cold の新しい名前", "Cold");
  expect(shelfRequests()).toHaveLength(1);
});

test("deleting asks first with the full name, the focus is on back, and Escape loses nothing", async () => {
  await openLibrary();
  await openChainPresets();
  await click("Warm を消す");
  expect(question()?.textContent).toContain("Warm");
  expect(question()?.textContent).toContain("元には戻せません");
  expect(focused()).toBe("戻る");
  fireEvent.keyDown(present(document.activeElement), { key: "Escape" });
  await settled();
  expect(question()).toBeNull();
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Warm を消す");
  await click("Warm を消す");
  await click("消す");
  expect(shelfRequests()).toEqual([{ op: "preset_delete", name: "Warm", ...seen(0) }]);
  expect(names()).not.toContain("Warm");
  expect(document.activeElement).toBe(search());
});

test("a held Enter and the second click of a double click do not agree to the question", async () => {
  await openLibrary();
  await openChainPresets();
  const row = screen.getByRole("button", { name: "Warm を消す" });
  act(() => {
    row.focus();
  });
  fireEvent.keyDown(row, { key: "Enter" });
  await click("Warm を消す");
  expect(fireEvent.keyDown(present(document.activeElement), { key: "Enter", repeat: true })).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "消す" }), { detail: 2 });
  await settled();
  expect(shelfRequests()).toEqual([]);
  expect(question()).not.toBeNull();
});

test.each([
  ["unused", "ほかに使うプリセットはありません"],
  ["unknown", "分かりません"],
] as const)("a sound that a deletion left in the library is said (%s)", async (state, words) => {
  await openLibrary();
  await openChainPresets();
  const left_sound = { file: "ab.wav", bytes: 2048, state };
  answering({ presets: { folder: "/x", done: { did: "deleted", name: "Warm", left_sound } } });
  await click("Warm を消す");
  await click("消す");
  const said = panel().getByRole("status").textContent;
  expect(said).toContain("ab.wav");
  expect(said).toContain(words);
});

test("a question about a preset that was replaced from outside is not answered for the new one", async () => {
  await openLibrary();
  await openChainPresets();
  await click("Warm を消す");
  libraryBecomes([preset({ devices: ["delay"] })]);
  act(() => {
    external({}, { op: "preset_save", name: "Warm", track: 1 });
  });
  await settled();
  expect(question()).toBeNull();
});
