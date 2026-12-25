import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { Protection } from "../types";
import { protectionNotice, protectionOf } from "./protection";

const FULL: Protection = { state: "degraded", reason: "no space" };
const shown = view({ sequence: "7" });
const told = (sequence: string, document = shown.document) => ({ document, sequence, protection: FULL });

test("the status bar names the reason, only while unsaved edits are not journalled", () => {
  expect(protectionNotice({ state: "protected" })).toBeNull();
  expect(protectionNotice(FULL)).toBe("未保存の編集を記録できていません: no space");
  expect(protectionNotice({ state: "off", reason: "another aoto app" })).toBe(
    "未保存の編集は記録されません: another aoto app",
  );
});

test("a change told without a request counts until a newer view arrives", () => {
  expect(protectionOf(shown, null)).toEqual({ state: "protected" });
  // 同じ状態の、あとで起きた変化。まだ描かれていない、あとの状態での変化。
  expect(protectionOf(shown, told("7"))).toEqual(FULL);
  expect(protectionOf(shown, told("8"))).toEqual(FULL);
  // 古い知らせは、あとの表示を上書きしない。ほかの起動のものは、比べられない。
  expect(protectionOf(shown, told("6"))).toEqual({ state: "protected" });
  expect(protectionOf(shown, told("9", "00000000000000ff.0"))).toEqual({ state: "protected" });
});
