// 押して回るテスト (src/test/operationScreens.ts) の画面のうち、ショートカットの一覧でキーを替えるもの。
import { act, fireEvent, screen } from "@testing-library/react";
import type { KeyReport } from "../types";
import { answering, external } from "./appHarness";
import { app } from "./appRole";
import { keyReport } from "./keyModel";
import { keysAnswer } from "./keyRole";
import { press, shown } from "./screenSteps";

/** 替えられるキーが 2 つの一覧: 残りの行も同じ部品なので、ボタンは 2 つで足りる。 */
const KEYS = keyReport({ save: ["f5"] });
KEYS.operations = KEYS.operations.filter(({ operation }) => operation === "save" || operation === "undo");

/** キーを替えられる、ショートカットの一覧を出す。 */
async function pressKeys(keys: KeyReport) {
  app.keys = keys;
  act(() => {
    external({}, { op: "keys_reset", operation: null });
  });
  await press("ショートカットの一覧");
  await shown("button", "F5", (own) => own.textContent === "F5");
}

export const KEY_SCREENS: Record<string, () => Promise<unknown>> = {
  "the shortcut list with keys to change": async () => {
    await pressKeys(KEYS);
  },
  "a key that another operation has": async () => {
    await pressKeys(KEYS);
    answering(keysAnswer);
    await press("「保存」のキーを替える (いま F5)");
    fireEvent.keyDown(await shown("section", "新しいキーを押してください", (own) => own.className === "key-press"), {
      key: "z",
      metaKey: true,
    });
    await screen.findByRole("alert");
  },
  "the question before all keys go back": async () => {
    await pressKeys(KEYS);
    await press("すべてのキーを既定に戻す…");
  },
};
