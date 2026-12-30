import { expect, test } from "vitest";
import type { FailureKind } from "../types";
import { foundWhy } from "./foundWhy";

const PATH = "/s/a.wav";
const why = (kind: FailureKind, message: string) =>
  foundWhy(
    { sent: true, request: { op: "show" }, outcome: { ok: false, refusal: { kind, message } }, dropped: 0 },
    PATH,
  );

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

test("a disk that does not answer, and a missing permission, can be tried again", () => {
  expect(why("not_answering", "no")).toMatchObject({ text: "ディスクが答えないので、音を読めません", lost: false });
  for (const code of [1, 13]) {
    const { text, full, lost } = why("rejected", `${PATH}: denied (os error ${String(code)})`);
    expect(text).toContain("許可がありません");
    expect(full).toContain("denied");
    expect(lost).toBe(false);
  }
});

test("a known reason is not taken for another by what the path says", () => {
  const odd = "/s/(os error 13)/a.wav";
  const told = (kind: FailureKind, message: string) =>
    foundWhy(
      { sent: true, request: { op: "show" }, outcome: { ok: false, refusal: { kind, message } }, dropped: 0 },
      odd,
    );
  const changed = told("sound_changed", `${odd}: another file`);
  expect(changed.text).toContain("変わって");
  expect(changed.lost).toBe(true);
  expect(told("sound_changed", `${odd}: another file (os error 13)`).text).toContain("変わって");
  expect(told("rejected", `${odd}: Input/output error (os error 5)`).text).toBe("Input/output error (os error 5)");
});

test("an unknown reason is shown as it is, without the place, which stands above it by name", () => {
  const full = `${PATH}: Input/output error (os error 5)`;
  expect(why("rejected", full)).toEqual({ text: "Input/output error (os error 5)", full, lost: false });
  expect(foundWhy({ sent: false }, PATH).text).toContain("送っていません");
});
