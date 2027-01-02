import { expect, test } from "vitest";
import { diskText, fileText } from "./appFile";

test("a file is called by its last name, without letters that turn the line around", () => {
  expect(fileText({ name: "not_a_file", of: { path: "/a/b\u202Ec/" } })).toBe(
    "「b⟨U+202E⟩c」は、ファイルではありません",
  );
  expect(fileText({ name: "disk", of: { path: "/a/b.wav", why: "full" } })).toBe(`「b.wav」: ${diskText("full")}`);
});

test("several files at once say how many, and why the first one", () => {
  const several = { of: 3, refused: 2 };
  const count = "3 個のうち 2 個を取り込めないので、どれも取り込んでいません";
  expect(fileText({ name: "several_refused", of: { ...several, first: null } })).toBe(count);
  const first = { name: "broken_sound", of: { path: "/a.wav" } } as const;
  expect(fileText({ name: "several_refused", of: { ...several, first } })).toBe(
    `${count}。「a.wav」は、壊れているか、途中で切れています`,
  );
});

test("sizes and lengths are written for people", () => {
  expect(fileText({ name: "no_room", of: { needed: 3 * 1024 ** 3, free: 1024 ** 2 } })).toContain(
    "3.0 GiB 要りますが、空きは 1.0 MiB です",
  );
  expect(fileText({ name: "long_export", of: { seconds: 30_000.2, most: 22_369.6 } })).toMatch(
    /^30001 秒になり、1 つの WAV に入る 22369 秒を超えます/u,
  );
});

const busy = (...places: string[]) => fileText({ name: "job_running", of: { kind: "import", places } });

test("a job that is in the way is named with the drives it may wait for, and what goes on", () => {
  const goesOn = "編集と演奏、同じ場所への保存は続けられます。待つか、下の帯でやめてください";
  expect(busy()).toBe(`音声ファイルの取り込みが進んでいるので、始めていません。${goesOn}`);
  expect(busy("/Volumes/a/kick.wav", "/songs/one.aoto")).toBe(
    `音声ファイルの取り込みが進んでいるので、始めていません。終わらなければ、「kick.wav」か「one.aoto」のディスクが答えないのかもしれません。${goesOn}`,
  );
});
