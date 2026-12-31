// 下の帯に出るもの: 最後の操作の結果、送らなかった操作の数、答えを待っている依頼。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { Request, View } from "../types";
import { UNREAD, type Outcome } from "./refusal";
import { INITIAL_SESSION, sessionReducer, type SessionState } from "./session";
import { reportOf, statusLine, statusText, statusTitle } from "./report";

const DOC = "00000000000000a1.0";
const NEXT_DOC = "00000000000000a1.1";
const shown = view({ sequence: "5" });
const open: SessionState = {
  ...INITIAL_SESSION,
  view: shown,
  last: { line: "aoto --live show" },
  waiting: null,
  selected: { track: 10, scene: 1 },
};
/** `open` の表示より `steps` だけ新しい表示。 */
const later = (steps: number, overrides: Partial<View> = {}) => view({ sequence: String(5 + steps), ...overrides });
const status = (last: SessionState["last"]) => statusText({ last, waiting: null });
const FASTER: Request = { op: "dispatch", command: { type: "tempo_set", bpm: 121 } };

test("status shows the error, or ok with the origin", () => {
  expect(status({ line: "x" })).toBe("ok");
  expect(status({ line: "x", external: true })).toBe("ok · CLI から");
  expect(status({ line: "x", error: "boom" })).toBe("boom");
});

// レビュー (#86): 断られた依頼のうしろで待っていた操作は、黙って捨てられていた。何件送らなかったかを出す。
test("the actions that were not sent are counted in the status, with the error or with ok", () => {
  const stale = sessionReducer(open, { kind: "failed", line: "aoto --live undo", error: "読み直しました", dropped: 2 });
  expect(stale.last).toEqual({ line: "aoto --live undo", error: "読み直しました", dropped: 2 });
  expect(statusText(stale)).toBe("読み直しました · 待っていた操作 2 件は送っていません");
  // 自分の「新規」で文書が替わり、前の文書を見て押していた操作を送らなかったとき。
  const replaced = later(1, { document: NEXT_DOC });
  const opened = sessionReducer(open, { kind: "ran", line: "aoto --live new", view: replaced, dropped: 1 });
  expect(statusText(opened)).toBe("ok · 待っていた操作 1 件は送っていません");
  // もっと新しい表示が出ていて、その答えを描かないときも、送らなかったことは知らせる (表示は変えない)。
  const newer: SessionState = { ...open, view: later(5), last: { line: "aoto --live redo", external: true } };
  const late = sessionReducer(newer, { kind: "ran", line: "aoto --live new", view: replaced, dropped: 1 });
  expect(late.view).toBe(newer.view);
  expect(late.last).toEqual({ line: "aoto --live redo", external: true, dropped: 1 });
  // 送らなかったものが無ければ、何も添えない。
  expect(sessionReducer(open, { kind: "ran", line: "aoto --live undo", view: later(1), dropped: 0 }).last).toEqual({
    line: "aoto --live undo",
  });
});

// レビュー (#86): 答えが返らない依頼は、何も出さずに、あとの操作を止めていた。
test("a request that takes long shows as waiting until its answer, whatever the answer is", () => {
  const waiting = sessionReducer(open, { kind: "waiting", request: FASTER });
  expect(waiting.view).toBe(open.view);
  expect(statusLine(waiting)).toBe("aoto --live tempo-set 121");
  expect(statusText(waiting)).toBe("応答待ち…");
  // 待っているあいだに届いた CLI の変更は描くが、まだ待っている。
  const pushed = sessionReducer(waiting, { kind: "external", view: later(2), request: { op: "new" } });
  expect(pushed.view).toEqual(later(2));
  expect(statusText(pushed)).toBe("応答待ち…");
  // 答えが返れば (通っても、断られても、古くて描かれなくても)、待ちは終わる。
  const ran = { kind: "ran", line: "aoto --live tempo-set 121", view: later(1), dropped: 0 } as const;
  expect(statusText(sessionReducer(waiting, ran))).toBe("ok");
  expect(sessionReducer(pushed, ran).waiting).toBeNull();
  expect(statusText(sessionReducer(pushed, ran))).toBe("ok · CLI から");
  const failed = { kind: "failed", line: "aoto --live tempo-set 121", error: "no", dropped: 0 } as const;
  expect(statusText(sessionReducer(waiting, failed))).toBe("no");
  expect(statusLine(sessionReducer(waiting, failed))).toBe("aoto --live tempo-set 121");
});

// レビュー (#86) の変異「別の文書で通し番号 0 なら、同じ出どころでも無条件に採る」が、どのテストにも落とされなかった。
test("the first read arriving late, after New, does not put the previous document back", () => {
  const first = view({ document: DOC, sequence: "0" });
  const fresh = view({ document: NEXT_DOC, sequence: "1", project: { ...first.project, tracks: [] } });
  // 「新規」の答え (通し番号 1) が先に届き、起動時の読み込み (通し番号 0、前の文書) が、あとから届く。
  const afterNew = sessionReducer(INITIAL_SESSION, { kind: "ran", line: "aoto --live new", view: fresh, dropped: 0 });
  expect(afterNew.view).toBe(fresh);
  expect(sessionReducer(afterNew, { kind: "loaded", view: first })).toBe(afterNew);
  expect(sessionReducer(afterNew, { kind: "external", view: first, request: { op: "show" } })).toBe(afterNew);
});

const unread = (dropped: number) => ({ kind: "failed", line: null, error: "no", dropped }) as const;

test("what the screen read by itself leaves the line below, but says which operations were not sent", () => {
  const request: Request = { op: "sound_search" };
  const refused = (kind: "stale" | "outcome_unknown", dropped: number) =>
    reportOf({ sent: true, request, outcome: { ok: false, refusal: { kind, message: "no" } }, dropped }, true);
  expect(refused("stale", 0), "文書のことではないので、読み直さない").toMatchObject({
    event: { line: null },
    reload: false,
  });
  expect(refused("outcome_unknown", 2)).toMatchObject({ event: { line: null, dropped: 2 }, reload: true });
  expect(sessionReducer(open, unread(0)).last).toEqual(open.last);
  expect(sessionReducer(open, unread(2)).last).toEqual({ ...open.last, dropped: 2 });
});

test("an operation that was not sent because its clip could not be read says so", () => {
  const last = { line: "aoto --live", error: UNREAD, dropped: 0 };
  expect(reportOf({ sent: false, why: "unread" })).toEqual({ event: { kind: "failed", ...last }, reload: true });
  expect(statusText({ last: { line: last.line, error: UNREAD }, waiting: null })).toBe(UNREAD);
  expect(reportOf({ sent: false })).toBeNull();
});

test("a search that was cancelled leaves the line below, and another cancelled job tells it", () => {
  const outcome: Outcome = { ok: false, refusal: { kind: "cancelled", message: "stopped" } };
  const lineOf = (request: Request) => reportOf({ sent: true, request, outcome, dropped: 0 })?.event;
  expect(lineOf({ op: "sound_search", words: "k" })).toMatchObject({ kind: "failed", line: null });
  expect(lineOf({ op: "sound_scan" })).toMatchObject({ kind: "failed", line: "aoto --live sound-scan" });
});

test("the strip says what the kind says, and leaves the app's own words to the title", () => {
  const refusal = { kind: "not_recording", message: "nothing is being recorded" } as const;
  const told = reportOf({ sent: true, request: FASTER, outcome: { ok: false, refusal }, dropped: 0 });
  expect(told?.event).toMatchObject({ error: "録音していません", full: "録音していません: nothing is being recorded" });
  const plain = { kind: "rejected", message: "no" } as const;
  const own = reportOf({ sent: true, request: FASTER, outcome: { ok: false, refusal: plain }, dropped: 0 });
  expect(own?.event).toMatchObject({ error: "no" });
  expect(own?.event).not.toHaveProperty("full");
});

test("a refusal with a text of its own keeps the English for the title, and the count of what was not sent is in both", () => {
  const refusal = { kind: "rejected", message: "nothing to undo", said: "取り消すものがありません" } as const;
  const told = reportOf({ sent: true, request: FASTER, outcome: { ok: false, refusal }, dropped: 2 });
  const error = "取り消すものがありません";
  const event = {
    kind: "failed",
    line: "aoto --live tempo-set 121",
    error,
    full: `${error}\nnothing to undo`,
    dropped: 2,
  } as const;
  expect(told).toEqual({ event, reload: false });
  const { last } = sessionReducer(open, event);
  const tail = " · 待っていた操作 2 件は送っていません";
  expect(statusText({ last, waiting: null })).toBe(`取り消すものがありません${tail}`);
  expect(statusTitle({ last, waiting: null })).toBe(`取り消すものがありません\nnothing to undo${tail}`);
  expect(statusTitle({ last, waiting: "x" })).toBe("応答待ち…");
});
