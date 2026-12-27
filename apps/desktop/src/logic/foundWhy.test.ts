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

test("a disk that does not answer, and a missing permission, can be tried again", () => {
  expect(why("not_answering", "no")).toMatchObject({ text: "ディスクが答えないので、音を読めません", lost: false });
  for (const code of [1, 13]) {
    const { text, full, lost } = why("rejected", `${PATH}: denied (os error ${String(code)})`);
    expect(text).toContain("許可がありません");
    expect(full).toContain("denied");
    expect(lost).toBe(false);
  }
});

test("an unknown reason is shown as it is, without the place, which stands above it by name", () => {
  const full = `${PATH}: Input/output error (os error 5)`;
  expect(why("rejected", full)).toEqual({ text: "Input/output error (os error 5)", full, lost: false });
  expect(foundWhy({ sent: false }, PATH).text).toContain("送っていません");
});
