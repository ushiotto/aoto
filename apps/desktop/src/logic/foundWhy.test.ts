import { expect, test } from "vitest";
import type { DiskRefusal, FailureKind, Refusal } from "../types";
import { foundWhy } from "./foundWhy";
import { explained } from "./refusals/command";

const PATH = "/s/a.wav";
const told = (refusal: Refusal) =>
  foundWhy({ sent: true, request: { op: "show" }, outcome: { ok: false, refusal: explained(refusal) }, dropped: 0 });
const why = (kind: FailureKind, message: string) => told({ kind, message });
const disk = (reason: DiskRefusal, message: string) =>
  told({ kind: "rejected", message, app: { name: "disk", of: { path: PATH, why: reason } } });

test.each<[FailureKind, string]>([
  ["sound_gone", "音のファイルがありません。調べ直してください"],
  ["sound_changed", "音の中身が変わっています。調べ直してください"],
  ["sound_not_downloaded", "手元にない音です。Finder で取ってきてください"],
])("%s says what to do, keeps the app's words for the title, and the sound cannot be used", (kind, text) => {
  expect(why(kind, `${PATH}: in English`)).toEqual({ text, full: `${text}: ${PATH}: in English`, lost: true });
});

test.each<[FailureKind, RegExp]>([
  ["nothing_to_slice", /打音が 1 つだけか.*ドラムのパッド/u],
  ["too_many_slices", /64 枚.*新しいトラックに置き/u],
])("%s says where else to put the sound, which can still be used", (kind, words) => {
  const { text, full, lost } = why(kind, "in English");
  expect(text).toMatch(words);
  expect(full).toBe(`${text}: in English`);
  expect(lost).toBe(false);
});

test("a disk that does not answer can be tried again", () => {
  expect(why("not_answering", "no")).toMatchObject({ text: "ディスクが答えないので、音を読めません", lost: false });
});

test("what the disk refused is said without the name, which stands above it, and can be tried again", () => {
  const { text, full, lost } = disk("forbidden", `${PATH}: denied`);
  expect(text).toBe("許可がありません。アクセス権を確かめてください");
  expect(full).toBe(`「a.wav」: ${text}\n${PATH}: denied`);
  expect(lost).toBe(false);
  expect(disk("other", `${PATH}: Input/output error`).text).toBe("ディスクの読み書きに失敗しました");
});

test("the sentence of the app is never read, whatever it says", () => {
  expect(why("sound_changed", "/s/(os error 13)/a.wav: another file (os error 13)").text).toContain("変わって");
  expect(why("rejected", "/s/a.wav: denied (os error 13)")).toEqual({
    text: "実行できませんでした",
    full: "/s/a.wav: denied (os error 13)",
    lost: false,
  });
  expect(foundWhy({ sent: false }).text).toContain("送っていません");
});
