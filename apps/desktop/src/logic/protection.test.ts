import { expect, test } from "vitest";
import { protectionNotice } from "./protection";

test("the status bar says so only while unsaved edits are not journalled", () => {
  expect(protectionNotice({ state: "protected" })).toBeNull();
  expect(protectionNotice({ state: "degraded", reason: "no space" })).toEqual({
    text: "未保存の編集を記録できていません",
    reason: "no space",
  });
  expect(protectionNotice({ state: "off", reason: "another aoto app" })).toEqual({
    text: "未保存の編集は記録されません",
    reason: "another aoto app",
  });
});
