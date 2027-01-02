// アプリと CLI が読む、キーのある操作の一覧 (crates/aoto-file/src/keys/register.json) は、キーの登録簿から作る。手で書き換えない。
import { expect, test } from "vitest";
import type { Operation } from "./keyPress";
import { OPERATIONS } from "./keymap";
import { keyRegister } from "./keyRegister";

const withKeys = OPERATIONS.filter(({ chords }) => chords.length > 0);
const counted = (why: NonNullable<Operation["fixed"]> | "free") =>
  withKeys.filter(({ fixed = "free" }) => fixed === why).length;

test("the list that the app and the CLI read is the one made from the registry", async () => {
  await expect(
    `${JSON.stringify(keyRegister(OPERATIONS), null, 2)}\n`,
    "crates/aoto-file/src/keys/register.json が、キーの登録簿と違います。apps/desktop で `npx vitest run src/logic/keyRegister.test.ts -u` を実行して作り直してください。",
  ).toMatchFileSnapshot("../../../../crates/aoto-file/src/keys/register.json");
});

test("162 operations can have other keys, and the others say why not", () => {
  expect([counted("free"), counted("menu"), counted("dialog")]).toEqual([162, 1, 5]);
});
