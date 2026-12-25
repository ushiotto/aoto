// 音声ファイルの状態と一覧についての、画面の状態の移り変わり (src/logic/session.ts)。
import { expect, test } from "vitest";
import { project, view } from "../test/fixtures";
import { INITIAL_SESSION, sessionReducer, type SessionState } from "./session";

const shown = view({ sequence: "5" });
const open: SessionState = { ...INITIAL_SESSION, view: shown };

test("an answer with the same number brings its line and what the disk looks like now, but no project", () => {
  const file = { asset: 40, file: "a.wav", checked: "length" } as const;
  const missing: SessionState = {
    ...open,
    view: view({ ...shown, asset_files: [{ ...file, state: "missing" }], asset_help: "gone" }),
  };
  const line = "aoto --live asset-verify";
  const checked = view({ sequence: "5", asset_files: [{ ...file, state: "ok" }], project: project({ tempo: 99 }) });
  const after = sessionReducer(missing, { kind: "ran", line, view: checked, dropped: 0 });
  expect(after.last).toEqual({ line });
  expect(after.view).toEqual({ ...shown, asset_files: [{ ...file, state: "ok" }] });
  // もっと古い答えは、行も出さない。
  const late = sessionReducer(missing, { kind: "ran", line, view: { ...checked, sequence: "4" }, dropped: 0 });
  expect(late).toEqual(missing);
});

test("the list of audio files closes with the document it is about", () => {
  const listed = sessionReducer(open, { kind: "assets", open: true });
  expect(listed.assetList).toBe(true);
  expect(sessionReducer(listed, { kind: "loaded", view: view({ sequence: "6" }) }).assetList).toBe(true);
  expect(
    sessionReducer(listed, { kind: "loaded", view: view({ sequence: "6", document: "00000000000000a1.1" }) }).assetList,
  ).toBe(false);
});
