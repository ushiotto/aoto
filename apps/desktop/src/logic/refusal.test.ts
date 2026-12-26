import { expect, test } from "vitest";
import type { FailureKind } from "../types";
import { asRefusal, refusalText, reloadsAfter } from "./refusal";

const refusal = (kind: FailureKind) => ({ kind, message: "why" });

test("a stale request reloads and tells the user that nothing was run", () => {
  expect(reloadsAfter(refusal("stale"))).toBe(true);
  expect(refusalText(refusal("stale"))).toBe("画面の外で変更されていたので、実行せずに読み直しました: why");
});

test("a request whose outcome is already settled or unknown is looked up, never run again", () => {
  expect(reloadsAfter(refusal("already_done"))).toBe(true);
  expect(reloadsAfter(refusal("outcome_unknown"))).toBe(true);
  expect(refusalText(refusal("already_done"))).toContain("もう 1 度は実行せず");
  expect(refusalText(refusal("outcome_unknown"))).toContain("もう 1 度は実行せず");
});

test("a protocol mismatch asks for an update and does not reload", () => {
  expect(reloadsAfter(refusal("protocol_mismatch"))).toBe(false);
  expect(refusalText(refusal("protocol_mismatch"))).toBe("アプリと版が合いません。aoto を更新してください: why");
});

test("every other refusal shows the app's own words and changes nothing", () => {
  for (const kind of ["rejected", "bad_request", "line_too_long", "timeout", "busy"] as const) {
    expect(reloadsAfter(refusal(kind))).toBe(false);
    expect(refusalText(refusal(kind))).toBe("why");
  }
});

test("what the app rejects with is read by its kind", () => {
  expect(asRefusal({ kind: "stale", message: "revision is 4" })).toEqual({ kind: "stale", message: "revision is 4" });
  expect(asRefusal({ kind: "rejected", message: "no such track", extra: 1 })).toEqual({
    kind: "rejected",
    message: "no such track",
  });
});

test("anything else is a request the app could not read", () => {
  const unreadable = "invalid args `request` for command `execute`";
  expect(asRefusal(unreadable)).toEqual({ kind: "bad_request", message: unreadable });
  expect(asRefusal(new Error("no window"))).toEqual({ kind: "bad_request", message: "no window" });
  expect(asRefusal({ kind: "made_up", message: "x" }).kind).toBe("bad_request");
  expect(asRefusal({ kind: "toString", message: "x" }).kind).toBe("bad_request");
  expect(asRefusal({ kind: "stale" }).kind).toBe("bad_request");
  expect(asRefusal(null).kind).toBe("bad_request");
});

test("a request that ran but could not be flushed reloads, and is told apart from a failure", () => {
  expect(reloadsAfter(refusal("not_durable"))).toBe(true);
  expect(refusalText(refusal("not_durable"))).toBe(
    "実行されましたが、ディスクへの書き出しか片づけが、最後まで済んだと確かめられませんでした。保存なら、もう 1 度保存してください: why",
  );
});

test("the version found on disk comes with a save conflict, and anything of another shape is dropped", () => {
  const found = { bytes: 12, sha256: "ab".repeat(32) };
  expect(asRefusal({ kind: "conflict", message: "changed", found })).toEqual({
    kind: "conflict",
    message: "changed",
    found,
  });
  for (const odd of [null, "sha256:ab:12", { bytes: "12", sha256: "ab" }, { bytes: 12 }]) {
    expect(asRefusal({ kind: "conflict", message: "changed", found: odd })).toEqual({
      kind: "conflict",
      message: "changed",
    });
  }
});
