import { expect, test } from "vitest";
import { FILE_EXAMPLES, SEEN, TRANSPORT_EXAMPLES } from "../test/cliExamples";
import { commandVariants } from "../test/sources";
import type { AssetSource, Command, Request } from "../types";
import { fileName, requestToCli, toCli } from "./cli";

const KICK: AssetSource = {
  name: "my kick.wav",
  content: { bytes: 144, sha256: "0123456789abcdef".repeat(4) },
  channels: 1,
  sample_rate: 48000,
  frames: 50,
};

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
  // デバイスのパラメータ。数と、選択肢のすべて。デバイスは、チェーンの中の番号か ID で指す。
  { type: "device_set_param", track: 1, device: 5, param: "gain_db", value: 3 },
  { type: "device_set_param", track: 2, device: 5, param: "gain_db", value: -6.5 },
  { type: "device_set_param", track: 1, device: 2, param: "drive_db", value: 24.25 },
  { type: "device_set_param", track: 1, device: 1, param: "instrument", value: "saw" },
  { type: "device_set_param", track: 2, device: 1, param: "instrument", value: "kick" },
  { type: "device_set_param", track: 3, device: { id: 21 }, param: "instrument", value: "hat" },
  { type: "device_set_param", track: 1, device: 2, param: "distortion", value: "fold" },
  { type: "device_set_param", track: 2, device: 2, param: "distortion", value: "clip" },
  { type: "device_set_param", track: 4, device: 3, param: "crush_bits", value: 6 },
  { type: "device_set_param", track: 4, device: 3, param: "crush_rate_hz", value: 8000 },
  { type: "device_set_param", track: 1, device: 4, param: "filter", value: "off" },
  { type: "device_set_param", track: 2, device: 4, param: "filter", value: "lowpass" },
  { type: "device_set_param", track: 3, device: 4, param: "filter", value: "highpass" },
  { type: "device_set_param", track: 4, device: 4, param: "filter", value: "bandpass" },
  { type: "device_set_param", track: 5, device: 4, param: "cutoff_hz", value: 440.5 },
  { type: "device_set_param", track: 5, device: 4, param: "resonance", value: 0.75 },
  // デバイスの並び (CLI だけ。画面の外から来たものを、画面の下に出す)。種類のすべて。
  { type: "device_insert", track: 1, position: 2, kind: "drive" },
  { type: "device_insert", track: 1, position: 3, kind: "crush" },
  { type: "device_insert", track: { id: 7 }, position: 6, kind: "filter" },
  { type: "device_insert", track: 2, position: 2, kind: "gain" },
  { type: "device_insert", track: 2, position: 1, kind: "instrument" },
  { type: "device_remove", track: 1, device: 3 },
  { type: "device_remove", track: 1, device: { id: 21 } },
  { type: "device_move", track: 1, device: 5, position: 2 },
  { type: "device_move", track: 1, device: { id: 21 }, position: 6 },
  { type: "device_set_bypass", track: 1, device: 4, bypassed: true },
  { type: "device_set_bypass", track: 1, device: { id: 21 }, bypassed: false },
  // ミキサー。
  { type: "track_set_mix", track: 3, param: "volume_db", value: -6.5 },
  { type: "track_set_mix", track: { id: 7 }, param: "pan", value: -0.3 },
  { type: "track_set_mute", track: 2, muted: true },
  { type: "track_set_mute", track: { id: 7 }, muted: false },
  { type: "track_set_solo", track: 2, soloed: false },
  { type: "track_set_solo", track: { id: 7 }, soloed: true },
  { type: "track_set_arm", track: 2, armed: true },
  { type: "track_set_arm", track: { id: 7 }, armed: false },
  { type: "master_set_volume", volume_db: -2 },
  // 音声ファイル (CLI だけ)。
  { type: "asset_add", source: KICK },
  { type: "asset_replace", asset: { id: 40 }, source: { ...KICK, name: "-my kick.wav" } },
  { type: "asset_remove", asset: 1 },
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
  ...TRANSPORT_EXAMPLES,
];

const EXAMPLES: Request[] = [
  ...FILE_EXAMPLES,
  ...COMMANDS.map((command): Request => ({ op: "dispatch", command })),
  // 画面からの操作: どれにも前提が付く。
  ...COMMANDS.map((command): Request => ({ op: "dispatch", command, ...SEEN })),
  {
    op: "dispatch",
    command: { type: "device_set_param", track: { id: 7 }, device: { id: 12 }, param: "gain_db", value: -6.5 },
    expected_revision: 12,
  },
  { op: "dispatch", command: { type: "undo" }, expected_document: "9f3c2a1b00e4d571.2" },
  // つまみを続けて動かしたときの合言葉 (src/logic/gesture.ts)。
  { op: "dispatch", command: { type: "tempo_set", bpm: 175 }, gesture: "tempo:12" },
  {
    op: "dispatch",
    command: { type: "device_set_param", track: 2, device: 5, param: "gain_db", value: -3 },
    gesture: "param:2:5:gain_db:40",
  },
  { op: "dispatch", command: { type: "tempo_set", bpm: 90 }, expected_revision: 3, gesture: "my gesture's key" },
  { op: "dispatch", command: { type: "tempo_set", bpm: 175 }, ...SEEN, gesture: "tempo:12" },
  {
    op: "dispatch",
    command: { type: "device_set_param", track: { id: 7 }, device: { id: 12 }, param: "gain_db", value: -3 },
    ...SEEN,
    gesture: "param:id:12:gain_db:12",
  },
  // 音声の設定 (プロジェクトの外。前提は付かない)。
  { op: "audio_status" },
  { op: "audio_devices" },
  { op: "audio_restart" },
  { op: "meters" },
  { op: "audio_set", device: "default" },
  { op: "audio_set", device: { id: "coreaudio:Speakers (2nd), 4ch" } },
  { op: "audio_set", sample_rate: { hz: 96000 } },
  { op: "audio_set", sample_rate: "default", buffer: { frames: 256 } },
  { op: "audio_set", device: { id: "coreaudio:42" }, sample_rate: { hz: 44100 }, buffer: "default" },
  // まとめて実行する (CLI だけ。画面の外から来たものを、画面の下に出す)。
  { op: "batch", commands: [] },
  {
    op: "batch",
    commands: [
      { type: "track_add", name: "Sub Bass" },
      { type: "device_set_param", track: 1, device: 5, param: "gain_db", value: -6.5 },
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

test("every line runs against the running app, and names what it does before anything else", () => {
  for (const { line } of lines) expect(line).toMatch(/^aoto --live [a-z-]+( |$)/u);
});

// レビュー (#86): 前提を先に書いていたので、狭い画面では行が前提だけで埋まり、何をしたかが見えなかった。
test("the subcommand and its arguments come first, the expectations after them in the order the CLI lists them", () => {
  const after = "--expected-document 9f3c2a1b00e4d571.2 --expected-revision 12";
  expect(requestToCli({ op: "dispatch", command: { type: "undo" }, ...SEEN })).toBe(`aoto --live undo ${after}`);
  expect(requestToCli({ op: "new", ...SEEN })).toBe(`aoto --live new ${after}`);
  expect(requestToCli({ op: "open", path: "/a b.aoto", ...SEEN })).toBe(`aoto --live open '/a b.aoto' ${after}`);
  expect(requestToCli({ op: "save", path: "/a.aoto", ...SEEN })).toBe(`aoto --live save /a.aoto ${after}`);
  expect(requestToCli({ op: "dispatch", command: { type: "tempo_set", bpm: 121 }, ...SEEN, gesture: "tempo:12" })).toBe(
    `aoto --live tempo-set 121 ${after} --gesture tempo:12`,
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
  // `--` のうしろにはオプションを書けない。`-` で始まらない引数、(オプション、) `--`、残りの引数の順。
  expect(toCli({ type: "device_set_param", track: 1, device: 5, param: "gain_db", value: -6.5 })).toBe(
    "aoto --live device-set-param 1 5 gain_db -- -6.5",
  );
  expect(toCli({ type: "track_add", name: "--live" })).toBe("aoto --live track-add -- --live");
  // `-` で始まる引数のうしろは、どれも `--` のうしろ (引数の順は変えない)。
  expect(toCli({ type: "track_rename", track: 2, name: "-x y" })).toBe("aoto --live track-rename 2 -- '-x y'");
  expect(
    toCli({ type: "note_add", track: 1, scene: 1, pitch: -1, start: 0, length: 0.25, velocity: 100 }, SEEN, "g"),
  ).toBe(
    "aoto --live note-add 1 1 --expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 --gesture g -- -1 0 0.25 100",
  );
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
  expect(toCli({ type: "tempo_set", bpm: 175 }, {}, "tempo:12")).toBe("aoto --live tempo-set 175 --gesture tempo:12");
  expect(
    toCli(
      { type: "device_set_param", track: 1, device: 5, param: "gain_db", value: -3 },
      { expected_revision: 7 },
      "param:1:5:gain_db:7",
    ),
  ).toBe("aoto --live device-set-param 1 5 gain_db --expected-revision 7 --gesture param:1:5:gain_db:7 -- -3");
  expect(requestToCli({ op: "batch", commands: [{ type: "tempo_set", bpm: 120 }, { type: "undo" }] })).toBe(
    `aoto --live batch '[{"type":"tempo_set","bpm":120},{"type":"undo"}]'`,
  );
});

test("file name is the last part of the path", () => {
  expect(fileName("/Users/me/my song.aoto")).toBe("my song.aoto");
  expect(fileName("song.aoto")).toBe("song.aoto");
});
