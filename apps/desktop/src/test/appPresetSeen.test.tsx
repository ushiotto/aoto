// 消す・名前を変える・置き換えるのは、見たものにだけ届く: 替わったライブラリ、空白だけが違う名前。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, seen } from "./appHarness";
import { settled } from "./chainHarness";
import {
  click,
  enterName,
  libraryBecomes,
  names,
  openChainPresets,
  openLibrary,
  panel,
  preset,
  shelfRequests,
  WARM,
} from "./presetScene";

vi.mock(import("../api"));

const NEW = "保存するプリセットの名前";
const question = () => screen.queryByRole("alertdialog");

const QUESTIONS: [string, () => Promise<void>][] = [
  [
    "delete",
    async () => {
      await click("Warm を消す");
    },
  ],
  [
    "replace",
    async () => {
      await click("保存…");
      await enterName(NEW, "Warm");
    },
  ],
];

test.each(QUESTIONS)(
  "the question before a %s ends when the library is another folder with the same name and contents in it",
  async (_, ask) => {
    await openLibrary();
    await openChainPresets();
    await ask();
    libraryBecomes([preset({ seen: "of-another-folder" })]);
    act(() => {
      external({}, { op: "library_set", folder: "/Volumes/Sound" });
    });
    await settled();
    expect(question()).toBeNull();
    expect(names()).toEqual(["Warm"]);
  },
);

test("an answer to a question that the screen did not know was old carries what was seen, and the app refuses it", async () => {
  await openLibrary();
  await openChainPresets();
  await click("Warm を消す");
  // 画面には、まだ届いていない。
  libraryBecomes([preset({ seen: "of-another-folder" })]);
  await click("消す");
  expect(shelfRequests()).toEqual([{ op: "preset_delete", name: "Warm", seen: WARM, ...seen(0) }]);
  expect(panel().getByRole("alert").textContent).toContain("not the one that was listed");
  expect(names()).toEqual(["Warm"]);
});

test("a name is not changed to blanks, and blanks around it are not a part of it", async () => {
  await openLibrary();
  await openChainPresets();
  await click("Warm の名前を変える");
  await enterName("Warm の新しい名前", "   ");
  expect(shelfRequests()).toEqual([]);
  await click("Warm の名前を変える");
  await enterName("Warm の新しい名前", " Warm ");
  expect(shelfRequests()).toEqual([]);
  await click("Warm の名前を変える");
  await enterName("Warm の新しい名前", "  Cold ");
  expect(shelfRequests()).toMatchObject([{ from: "Warm", to: "Cold" }]);
});

test("names that differ only in their blanks look and sound different, in the rows and in the question", async () => {
  await openLibrary([
    preset({ name: "A B" }),
    preset({ name: "A  B", seen: "two" }),
    preset({ name: "A\u00A0B", seen: "hard" }),
  ]);
  await openChainPresets();
  const labels = panel()
    .getAllByRole("button", { name: /を消す$/u })
    .map((own) => own.getAttribute("aria-label"));
  expect(labels).toEqual(["A B を消す", "A:空白×2:B を消す", "A:U+00A0:B を消す"]);
  const rows = panel().getAllByRole("button", { name: /を当てる$/u });
  expect(rows.map((row) => row.querySelector("strong")?.textContent)).toEqual(["A B", "A:空白×2:B", "A:U+00A0:B"]);
  await click("A:空白×2:B を消す");
  expect(question()?.textContent).toContain("A:空白×2:B");
  await click("消す");
  expect(shelfRequests()).toMatchObject([{ op: "preset_delete", name: "A  B", seen: "two" }]);
  expect(panel().getByRole("status").textContent).toContain("「A:空白×2:B」を消しました");
});
