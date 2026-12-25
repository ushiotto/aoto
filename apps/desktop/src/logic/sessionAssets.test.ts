// 音声ファイルの状態と一覧についての、画面の状態の移り変わり (src/logic/session.ts)。
import { expect, test } from "vitest";
import { project, view } from "../test/fixtures";
import type { AssetReport, Request, View } from "../types";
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

const OTHER = "00000000000000a1.1";
const VERIFY = { op: "asset_verify" } as const;
const REPORT = {
  unused: [],
  restored: [],
  removed: [],
  left: [],
  quarantine: [],
  verified: [{ asset: 40, file: "a.wav", state: "changed", checked: "content" }],
} satisfies AssetReport;
const ran = (state: SessionState, request: Request, answer: View) =>
  sessionReducer(state, { kind: "ran", line: "x", request, view: answer, dropped: 0 });

test("a result asked for after its end was missed is not shown for the document that is open by then", () => {
  const of = { document: shown.document, path: shown.path, revision: shown.revision };
  const other = view({ sequence: "6", document: OTHER });
  const opened = sessionReducer(open, { kind: "loaded", view: other });
  expect(ran(opened, VERIFY, { ...other, asset_report: REPORT, result_of: of }).checked).toBeNull();
  expect(ran(open, VERIFY, { ...shown, asset_report: REPORT }).checked?.states.get(40)).toBe("changed");
});

test("a result is forgotten when somebody else mends the file, saves elsewhere or edits", () => {
  const checked = ran(open, VERIFY, { ...shown, asset_report: REPORT });
  const next = view({ sequence: "6" });
  const after = (request: Request, now: View) =>
    sessionReducer(checked, { kind: "external", request, view: now }).checked;
  expect(after({ op: "asset_locate", asset: 1, path: "/tmp/a.wav" }, next)).toBeNull();
  expect(after({ op: "save", path: "/tmp/b.aoto" }, { ...next, path: "/tmp/b.aoto" })).toBeNull();
  expect(after({ op: "dispatch", command: { type: "undo" } }, { ...next, revision: 1 })).toBeNull();
  expect(after({ op: "dispatch", command: { type: "transport_stop" } }, next)?.states.size).toBe(1);
  // 送った依頼の答えがもう古くて描かれなくても、直したことは採る。
  const located = { op: "asset_locate", asset: { id: 40 }, path: "/tmp/a.wav" } as const;
  expect(ran(checked, located, view({ sequence: "4" })).checked?.states.size).toBe(0);
});
