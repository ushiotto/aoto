// アプリと CLI が読む、キーのある操作の一覧 (crates/aoto-file/src/keys/register.json) は、キーの登録簿から作る。手で書き換えない。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { ARROWS, type Context, type Operation } from "./keyPress";
import { OPERATIONS } from "./keymap";
import { fixedBy, keyRegister } from "./keyRegister";
import { LOCAL_OPS, type Area } from "./localOp";

const withKeys = OPERATIONS.filter(({ chords }) => chords.length > 0);
const counted = (why: ReturnType<typeof fixedBy>) => withKeys.filter((row) => fixedBy(row) === why).length;

/** 場所 `area` で押すと、`operation` が、押したキーを読んで、することを決めるか。 */
function readsKey({ produces }: Operation, area: Area): boolean {
  let isRead = false;
  const context: Context = {
    state: { view: view(), selected: { track: 10, scene: 1 }, lifted: null },
    focus: { area, field: null, note: 100, local: LOCAL_OPS },
    get key() {
      isRead = true;
      return ARROWS[0]?.key ?? "";
    },
  };
  if (produces.kind !== "file") produces.build?.(context);
  return isRead;
}

test("the list that the app and the CLI read is the one made from the registry", async () => {
  await expect(
    `${JSON.stringify(keyRegister(OPERATIONS), null, 2)}\n`,
    "crates/aoto-file/src/keys/register.json が、キーの登録簿と違います。apps/desktop で `npx vitest run src/logic/keyRegister.test.ts -u` を実行して作り直してください。",
  ).toMatchFileSnapshot("../../../../crates/aoto-file/src/keys/register.json");
});

test("an operation whose keys can be changed never asks which key was pressed", () => {
  const asking = withKeys.filter((operation) => operation.areas.some((area) => readsKey(operation, area)));
  const changeable = asking.filter((operation) => fixedBy(operation) === null).map(({ id }) => id);
  expect(changeable, "押した矢印で、することが変わる操作は、キーを替えられません。").toEqual([]);
  expect(asking.length).toBeGreaterThan(10);
});

test("84 operations can have other keys, and the others say why not", () => {
  expect([counted(null), counted("direction"), counted("menu"), counted("dialog")]).toEqual([84, 31, 1, 5]);
});
