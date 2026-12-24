import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import type { Command, Request } from "../types";
import { fileName, requestToCli, toCli } from "./cli";

/**
 * 画面の下に出る行の例。Command の variant と、enum の値を 1 つ残らず含める。
 * ここから作った行は crates/aoto-cli/fixtures/gui-cli-lines.json に書き出され、
 * crates/aoto-cli のテストが実際の CLI で読んで、同じ依頼に戻ることを確かめる。
 */
const COMMANDS: Command[] = [
  { type: "track_add", name: "Bass" },
  // 対象を ID で指す形 (id:17、clip:17)。
  { type: "track_remove", track: { id: 7 } },
  { type: "scene_launch", scene: { id: 3 } },
  { type: "note_move", track: { id: 7 }, scene: { clip: 8 }, note: { id: 9 }, pitch: 60, start: 1.5 },
  { type: "clip_launch", track: 2, scene: { id: 3 } },
  { type: "track_add", name: "Sub Bass" },
  { type: "track_add", name: "" },
  { type: "track_add", name: "--live" },
  { type: "track_add", name: "it's $HOME `x` \\ * ; #1" },
  { type: "track_remove", track: 2 },
  { type: "track_rename", track: 3, name: "-12 dB キック" },
  { type: "track_set_gain", track: 1, db: 3 },
  { type: "track_set_gain", track: 2, db: -6.5 },
  { type: "track_set_drive", track: 1, db: 24.25 },
  { type: "track_set_instrument", track: 1, instrument: "saw" },
  { type: "track_set_instrument", track: 2, instrument: "kick" },
  { type: "track_set_instrument", track: 3, instrument: "hat" },
  { type: "track_set_distortion", track: 1, distortion: "fold" },
  { type: "track_set_distortion", track: 2, distortion: "clip" },
  { type: "track_set_crush_bits", track: 4, bits: 6 },
  { type: "track_set_crush_rate", track: 4, hz: 8000 },
  { type: "track_set_filter", track: 1, filter: "off" },
  { type: "track_set_filter", track: 2, filter: "lowpass" },
  { type: "track_set_filter", track: 3, filter: "highpass" },
  { type: "track_set_filter", track: 4, filter: "bandpass" },
  { type: "track_set_cutoff", track: 5, hz: 440.5 },
  { type: "track_set_resonance", track: 5, amount: 0.75 },
  { type: "track_stop", track: 6 },
  { type: "scene_add", name: "Drop 2" },
  { type: "scene_launch", scene: 7 },
  { type: "clip_set", track: 1, scene: 2, name: "Clip 2" },
  { type: "clip_clear", track: 3, scene: 4 },
  { type: "clip_set_length", track: 5, scene: 6, beats: 7.5 },
  { type: "note_add", track: 1, scene: 2, pitch: 41, start: 0.25, length: 1.5, velocity: 96 },
  { type: "note_remove", track: 1, scene: 2, note: 3 },
  { type: "note_move", track: 1, scene: 2, note: 3, pitch: 60, start: 3.75 },
  { type: "note_set_length", track: 4, scene: 5, note: 6, length: 0.125 },
  { type: "note_set_velocity", track: 7, scene: 8, note: 9, velocity: 127 },
  { type: "notes_clear", track: 2, scene: 1 },
  { type: "clip_launch", track: 2, scene: 3 },
  { type: "tempo_set", bpm: 174.5 },
  { type: "undo" },
  { type: "redo" },
];

/** 画面が見ていた文書と revision。画面からの依頼には、必ず両方が付く (src/logic/request.ts)。 */
const SEEN = { expected_document: "9f3c2a1b00e4d571.2", expected_revision: 12 };

const EXAMPLES: Request[] = [
  { op: "show" },
  { op: "new" },
  { op: "open", path: "/Users/me/song.aoto" },
  { op: "open", path: '/Users/me/my song\'s "final" mix.aoto' },
  { op: "save", path: null },
  { op: "save", path: "/tmp/-draft/ベース.aoto" },
  // 画面からの新規・開く・保存: 確かめたときの文書と revision が付く。
  { op: "new", ...SEEN },
  { op: "open", path: "/Users/me/my song.aoto", ...SEEN },
  { op: "save", path: "/Users/me/song.aoto", ...SEEN },
  { op: "save", path: "/tmp/-draft/ベース.aoto", expected_document: "00000000000000a1.0", expected_revision: 0 },
  { op: "new", expected_document: "9f3c2a1b00e4d571.18446744073709551615" },
  ...COMMANDS.map((command): Request => ({ op: "dispatch", command })),
  // 画面からの操作: どれにも前提が付く。
  ...COMMANDS.map((command): Request => ({ op: "dispatch", command, ...SEEN })),
  { op: "dispatch", command: { type: "track_set_gain", track: { id: 7 }, db: -6.5 }, expected_revision: 12 },
  { op: "dispatch", command: { type: "undo" }, expected_document: "9f3c2a1b00e4d571.2" },
  // つまみを続けて動かしたときの合言葉 (src/logic/gesture.ts)。
  { op: "dispatch", command: { type: "tempo_set", bpm: 175 }, gesture: "tempo:12" },
  { op: "dispatch", command: { type: "track_set_gain", track: 2, db: -3 }, gesture: "track_set_gain:2:40" },
  { op: "dispatch", command: { type: "tempo_set", bpm: 90 }, expected_revision: 3, gesture: "my gesture's key" },
  { op: "dispatch", command: { type: "tempo_set", bpm: 175 }, ...SEEN, gesture: "tempo:12" },
  {
    op: "dispatch",
    command: { type: "track_set_gain", track: { id: 7 }, db: -3 },
    ...SEEN,
    gesture: "track_set_gain:id:7:12",
  },
  // まとめて実行する (CLI だけ。画面の外から来たものを、画面の下に出す)。
  { op: "batch", commands: [] },
  {
    op: "batch",
    commands: [
      { type: "track_add", name: "Sub Bass" },
      { type: "track_set_gain", track: 1, db: -6.5 },
      { type: "clip_set", track: { id: 7 }, scene: 2, name: "it's" },
      { type: "note_move", track: 1, scene: { clip: 8 }, note: { id: 9 }, pitch: 60, start: 1.5 },
    ],
  },
  { op: "batch", commands: [{ type: "tempo_set", bpm: 120 }], expected_revision: 12, gesture: "sweep" },
  { op: "batch", commands: [{ type: "tempo_set", bpm: 120 }], ...SEEN, gesture: "sweep" },
];

const lines = EXAMPLES.map((request) => ({ request, line: requestToCli(request) }));

test("every Command has an example line", () => {
  const shown = new Set<string>(COMMANDS.map((command) => command.type));
  const missing = commandVariants().filter((variant) => !shown.has(variant));
  expect(
    missing,
    `例の無い Command があります: ${missing.join(", ")}。この上の EXAMPLES に 1 つ足してください。`,
  ).toEqual([]);
});

test("the lines the GUI shows are the ones the real CLI is tested against", async () => {
  await expect(
    `${JSON.stringify(lines, null, 2)}\n`,
    [
      "画面に出る CLI の行が、crates/aoto-cli/fixtures/gui-cli-lines.json (実際の CLI で読めることを確かめた行) と違います。",
      "意図した変更なら `npx vitest run -u src/logic/cli.test.ts` で書き直し、`cargo test -p aoto-cli` が通ることを確かめてコミットしてください。",
    ].join("\n"),
  ).toMatchFileSnapshot("../../../../crates/aoto-cli/fixtures/gui-cli-lines.json");
});

test("every line runs against the running app", () => {
  for (const { line } of lines) expect(line).toMatch(/^aoto --live (--[a-z-]+ \S+ )*[a-z-]+( |$)/u);
});

test("expectations come before the subcommand, in the order the CLI lists them", () => {
  expect(requestToCli({ op: "dispatch", command: { type: "undo" }, ...SEEN })).toBe(
    "aoto --live --expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 undo",
  );
  expect(requestToCli({ op: "new", ...SEEN })).toBe(
    "aoto --live --expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 new",
  );
  expect(requestToCli({ op: "open", path: "/a b.aoto", ...SEEN })).toBe(
    "aoto --live --expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 open '/a b.aoto'",
  );
  expect(requestToCli({ op: "save", path: "/a.aoto", ...SEEN })).toBe(
    "aoto --live --expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 save /a.aoto",
  );
  expect(requestToCli({ op: "dispatch", command: { type: "tempo_set", bpm: 121 }, ...SEEN, gesture: "tempo:12" })).toBe(
    "aoto --live --expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 --gesture tempo:12 tempo-set 121",
  );
  // 読むだけの依頼には、前提を付けられない (CLI が断る)。
  expect(requestToCli({ op: "show" })).toBe("aoto --live show");
});

test("arguments follow the order of the CLI, not of the object", () => {
  expect(toCli({ scene: 3, type: "clip_launch", track: 2 })).toBe("aoto --live clip-launch 2 3");
  expect(toCli({ type: "undo" })).toBe("aoto --live undo");
});

test("words the shell would split or expand are quoted", () => {
  expect(toCli({ type: "track_add", name: "Sub Bass" })).toBe("aoto --live track-add 'Sub Bass'");
  expect(toCli({ type: "track_add", name: "it's" })).toBe("aoto --live track-add 'it'\\''s'");
  expect(toCli({ type: "track_add", name: "" })).toBe("aoto --live track-add ''");
});

test("arguments starting with - are kept from being read as options", () => {
  expect(toCli({ type: "track_set_gain", track: 1, db: -6.5 })).toBe("aoto --live track-set-gain -- 1 -6.5");
  expect(toCli({ type: "track_add", name: "--live" })).toBe("aoto --live track-add -- --live");
});

test("file actions become live CLI lines", () => {
  expect(requestToCli({ op: "show" })).toBe("aoto --live show");
  expect(requestToCli({ op: "new" })).toBe("aoto --live new");
  expect(requestToCli({ op: "save", path: null })).toBe("aoto --live save");
  expect(requestToCli({ op: "open", path: "/Users/me/song.aoto" })).toBe("aoto --live open /Users/me/song.aoto");
  expect(requestToCli({ op: "save", path: "/Users/me/my song.aoto" })).toBe(
    "aoto --live save '/Users/me/my song.aoto'",
  );
  expect(requestToCli({ op: "dispatch", command: { type: "undo" } })).toBe("aoto --live undo");
});

test("a gesture and a batch become live CLI lines", () => {
  expect(toCli({ type: "tempo_set", bpm: 175 }, {}, "tempo:12")).toBe("aoto --live --gesture tempo:12 tempo-set 175");
  expect(toCli({ type: "track_set_gain", track: 1, db: -3 }, { expected_revision: 7 }, "track_set_gain:1:7")).toBe(
    "aoto --live --expected-revision 7 --gesture track_set_gain:1:7 track-set-gain -- 1 -3",
  );
  expect(requestToCli({ op: "batch", commands: [{ type: "tempo_set", bpm: 120 }, { type: "undo" }] })).toBe(
    `aoto --live batch '[{"type":"tempo_set","bpm":120},{"type":"undo"}]'`,
  );
});

test("file name is the last part of the path", () => {
  expect(fileName("/Users/me/my song.aoto")).toBe("my song.aoto");
  expect(fileName("song.aoto")).toBe("song.aoto");
});
