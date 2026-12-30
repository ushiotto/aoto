import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { PARAMETERS } from "../parameters";
import type { ParamId, ParamValue } from "../types";
import type { SentCommand } from "./action";
import { endGesture, GESTURE_WINDOW_MS, gestureTarget, nextGesture, STEPPED, gestureKey } from "./gesture";

const DOC = "00000000000000a1.0";
const tempo = (bpm: number): SentCommand => ({ type: "tempo_set", bpm });
/** 画面が送る形: トラックもデバイスも ID で指す。 */
const param = (track: number, device: number, name: ParamId, value: ParamValue): SentCommand => ({
  type: "device_set_param",
  track: { id: track },
  device: { id: device },
  param: name,
  value,
});
const gain = (track: number, db: number): SentCommand => param(track, track * 100 + 5, "gain_db", db);
const at = (revision: number, document = DOC) => ({ document, revision });

test("stepped values have a target, everything else has none", () => {
  expect(gestureTarget(tempo(120))).toBe("tempo");
  // 数のパラメータは、デバイス・パラメータごとに別の対象。デバイスの ID は文書の中で 1 つなので、トラックは書かない。
  expect(gestureTarget(gain(2, -3))).toBe("param:205:gain_db");
  expect(gestureTarget(param(2, 202, "drive_db", 6))).toBe("param:202:drive_db");
  expect(gestureTarget(param(1, 103, "crush_bits", 8))).toBe("param:103:crush_bits");
  expect(gestureTarget(param(1, 103, "crush_rate_hz", 8000))).toBe("param:103:crush_rate_hz");
  expect(gestureTarget(param(1, 104, "cutoff_hz", 800))).toBe("param:104:cutoff_hz");
  expect(gestureTarget(param(1, 104, "resonance", 0.5))).toBe("param:104:resonance");
  // 同じパラメータでも、別のデバイスなら別の対象 (アプリも、デバイスが違えばまとめない)。
  expect(gestureTarget(param(1, 106, "cutoff_hz", 800))).toBe("param:106:cutoff_hz");
  // ミキサーの値は、トラックと項目ごと。マスターは 1 つ。
  expect(gestureTarget({ type: "track_set_mix", track: { id: 2 }, param: "volume_db", value: -3 })).toBe(
    "mix:2:volume_db",
  );
  expect(gestureTarget({ type: "track_set_mix", track: { id: 2 }, param: "pan", value: 0.1 })).toBe("mix:2:pan");
  expect(gestureTarget({ type: "master_set_volume", volume_db: -3 })).toBe("master");
  // センドの量は、送り元と宛先の組ごと。
  expect(gestureTarget({ type: "send_set", track: { id: 2 }, to: { id: 9 }, level_db: -3 })).toBe("send:2:9");
  // LFO の始まりは LFO ごと、量は先ごと。形と速さは、1 回が 1 段。
  const lfo = { track: { id: 2 }, lfo: { id: 30 } };
  const depth = (to: number) =>
    gestureTarget({ type: "lfo_set_depth", ...lfo, target: { type: "send_level", to: { id: to } }, depth: 0.1 });
  expect(depth(9)).not.toBeNull();
  expect(new Set([depth(9), depth(8), gestureTarget({ type: "lfo_set_phase", ...lfo, phase: 0.1 })]).size).toBe(3);
  expect(gestureTarget({ type: "lfo_set_shape", ...lfo, shape: "saw_up" })).toBeNull();
  expect(gestureTarget({ type: "lfo_set_rate", ...lfo, rate: { hz: 1 } })).toBeNull();
  // メトロノームの音量は、文書に 1 つ。
  expect(gestureTarget({ type: "metronome_set_level", db: -6 })).toBe("click");
  // 切り替えと、カウントインの小節数は、1 回が 1 段。
  expect(gestureTarget({ type: "count_in_set", bars: 2 })).toBeNull();
  expect(gestureTarget({ type: "track_set_mute", track: { id: 2 }, muted: true })).toBeNull();
  expect(gestureTarget({ type: "track_set_solo", track: { id: 2 }, soloed: true })).toBeNull();
  expect(gestureTarget({ type: "track_set_arm", track: { id: 2 }, armed: true })).toBeNull();
  expect(gestureTarget({ type: "track_set_monitor", track: { id: 2 }, monitor: "in" })).toBeNull();
  expect(gestureTarget({ type: "track_add", name: "Bass" })).toBeNull();
  // 種類を選ぶパラメータは、1 回が 1 段。
  expect(gestureTarget(param(1, 4, "filter", "lowpass"))).toBeNull();
  expect(gestureTarget(param(1, 1, "instrument", "kick"))).toBeNull();
  expect(
    gestureTarget({ type: "device_set_bypass", track: { id: 1 }, device: { id: 104 }, bypassed: true }),
  ).toBeNull();
  expect(gestureTarget({ type: "undo" })).toBeNull();
  expect(gestureTarget({ type: "clip_launch", track: { id: 1 }, scene: { clip: 50 } })).toBeNull();
});

test("only edits of a value are gestures: the app refuses a key on anything else", () => {
  // アプリは、編集でないコマンド (Undo / Redo、再生) に合言葉が付いていると断る。値の書き換えの名前は `_set_` を含む。
  const stepped = Object.entries(STEPPED)
    .filter(([, kind]) => kind === "steps")
    .map(([variant]) => variant);
  expect(stepped.length).toBeGreaterThan(0);
  // エンベロープの点とワープのマーカーとノートを動かすのも、選んだノートの強さを同じだけ変えるのも、曲の配置を動かす・端を引くのも、値の書き換え。
  for (const variant of stepped)
    expect(variant).toMatch(
      /_set(_|$)|^envelope_move_point$|^warp_marker_move$|^notes?_move$|^notes_velocity$|^arrange_(move|trim)$|^placements_move$/u,
    );
  expect(new Set(Object.keys(STEPPED))).toEqual(new Set(commandVariants()));
});

test("steps on the same control in quick succession share one key", () => {
  const first = nextGesture(null, tempo(121), at(12), 1000);
  const started = { key: "tempo:12", target: "tempo", document: DOC, open: true, revision: 12, round: 0, grip: null };
  expect(first).toEqual({ ...started, at: 1000 });
  const second = nextGesture(first, tempo(122), at(13), 1000 + GESTURE_WINDOW_MS);
  expect(second).toEqual({ ...started, at: 1000 + GESTURE_WINDOW_MS });
  // 間が空いたら、新しいジェスチャー。revision が進んでいるので、合言葉も変わる。
  const later = nextGesture(second, tempo(123), at(14), 1000 + 2 * GESTURE_WINDOW_MS + 1);
  expect(later?.key).toBe("tempo:14");
});

test("another control, or any other command, ends the gesture", () => {
  const first = nextGesture(null, gain(1, 3), at(5), 0);
  expect(nextGesture(first, gain(2, 3), at(6), 10)?.key).toBe("param:205:gain_db:6");
  expect(nextGesture(first, param(1, 102, "drive_db", 3), at(6), 10)?.key).toBe("param:102:drive_db:6");
  expect(nextGesture(first, tempo(100), at(6), 10)?.key).toBe("tempo:6");
  const undone = nextGesture(first, { type: "undo" }, at(6), 10);
  expect(undone?.open).toBe(false);
  expect(gestureKey(undone, { type: "undo" })).toBeUndefined();
  expect(gestureKey(first, gain(1, 3))).toBe(first?.key);
  expect(nextGesture(undone, gain(1, 3), at(6), 20)?.key).toBe("param:105:gain_db:6");
  // Undo のあとは、同じつまみでも新しいジェスチャー。
  expect(nextGesture(null, gain(1, 6), at(7), 20)?.key).toBe("param:105:gain_db:7");
});

test("a key fits what the app accepts", () => {
  // いちばん長い名前のパラメータ、いちばん大きい ID と revision でも、アプリが受け取る長さ (64 文字) に収まる。
  const widest = param(1, Number.MAX_SAFE_INTEGER, "crush_rate_hz", 1);
  const key = nextGesture(null, widest, at(Number.MAX_SAFE_INTEGER), 0)?.key;
  expect(key).toBe("param:9007199254740991:crush_rate_hz:9007199254740991");
  expect(key?.length).toBeLessThanOrEqual(64);
});

const line = (change: Partial<Extract<SentCommand, { type: "envelope_move_point" }>> = {}): SentCommand => ({
  type: "envelope_move_point",
  track: { id: 1 },
  scene: { clip: 50 },
  target: { type: "track_mix", param: "pan" },
  point: 1,
  beat: 0,
  value: 0,
  ...change,
});

test("steps on the same point of an envelope are one gesture, another point or another line is not", () => {
  const send = { type: "send_level", to: { id: 20 } } as const;
  const cutoff = { type: "device_param", device: { id: 104 }, param: "cutoff_hz" } as const;
  const names = [
    line(),
    line({ point: 2 }),
    line({ scene: { clip: 51 } }),
    line({ target: send }),
    line({ target: cutoff }),
  ];
  expect(new Set(names.map((command) => gestureTarget(command))).size).toBe(names.length);
  expect(gestureTarget(line({ beat: 3, value: 1 }))).toBe(gestureTarget(line()));
});

test("steps of a placement are one gesture; its edges, another placement and several are others", () => {
  const own = { track: { id: 10 }, placement: { clip: 30 } };
  const step = (start: number): SentCommand => ({ type: "arrange_move", ...own, start, to_track: null });
  const others: SentCommand[] = [
    step(4),
    { ...own, type: "arrange_trim", start: 4, end: 8 },
    { type: "arrange_move", track: own.track, placement: { clip: 31 }, start: 4, to_track: null },
    { type: "placements_move", placements: [own.placement, { clip: 31 }], beats: 4, tracks: 0 },
  ];
  expect(new Set(others.map((command) => gestureTarget(command))).size).toBe(others.length);
  expect(gestureTarget(step(8))).toBe(gestureTarget(step(4)));
  // 写しと、消すのは、1 回が 1 段。
  expect(gestureTarget({ type: "arrange_duplicate", ...own, at: null })).toBeNull();
  expect(gestureTarget({ type: "arrange_remove", ...own })).toBeNull();
});

test("the same line moved for another selection is another gesture, there and back", () => {
  const [one, two] = [{}, {}];
  const first = nextGesture(null, line(), at(12), 1000, one);
  const same = nextGesture(first, line(), at(13), 1100, one);
  expect(same?.key).toBe(first?.key);
  const other = nextGesture(same, line(), at(13), 1200, two);
  const back = nextGesture(other, line(), at(13), 1300, one);
  expect(new Set([first, other, back].map((gesture) => gesture?.key)).size).toBe(3);
  expect(nextGesture(back, line(), at(13), 1400)?.key).not.toBe(back?.key);
});

test("the key of a point fits what the app accepts, for every parameter and the largest numbers", () => {
  const id = Number.MAX_SAFE_INTEGER;
  const targets = [
    ...PARAMETERS.map(({ id: name }) => ({ type: "device_param", device: { id }, param: name }) as const),
    { type: "send_level", to: { id } } as const,
    { type: "track_mix", param: "volume_db" } as const,
  ];
  for (const target of targets) {
    const key = nextGesture(null, line({ scene: { clip: id }, target, point: 4096 }), at(id), 0)?.key;
    expect(key?.length, key).toBeLessThanOrEqual(64);
  }
});

test("a gesture that starts over after a save gets another key, although saving does not advance the revision", () => {
  // テンポ ＋ (revision 12 → 13)、保存 (13 のまま)、すぐにテンポ ＋。
  const before = nextGesture(null, tempo(121), at(12), 1000);
  const continued = nextGesture(before, tempo(122), at(13), 1100);
  expect(continued?.key).toBe(before?.key);
  // 保存を頼んだら、呼ぶ側はジェスチャーを終える。合言葉は、保存の前のものと別になる。
  const afterSave = nextGesture(endGesture(continued), tempo(122), at(13), 1100);
  expect(afterSave?.key).toBe("tempo:13");
  expect(afterSave?.key).not.toBe(before?.key);
});

// レビュー (#86): 保存の答えを待つあいだ、画面の revision は進まない。終えたジェスチャーと同じ「対象:revision」を、
// もう 1 度作っていた (保存の前の段にまとまり、保存した状態が Undo で通れなくなる)。
test("a gesture ended while the screen still shows the same revision is not given the same key again", () => {
  // テンポ ＋ (画面は revision 12 のまま、答えを待っている)、保存を頼む、すぐにテンポ ＋。
  const before = nextGesture(null, tempo(121), at(12), 1000);
  const second = nextGesture(endGesture(before), tempo(122), at(12), 1100);
  expect(second?.key).toBe("tempo:12.1");
  // もう 1 度終えて始めても、どれとも重ならない。終えていなければ、続き。
  expect(nextGesture(endGesture(second), tempo(123), at(12), 1200)?.key).toBe("tempo:12.2");
  expect(nextGesture(second, tempo(123), at(12), 1200)?.key).toBe("tempo:12.1");
  // 間が空いて終わったジェスチャーのあとも、同じ revision を見たままなら、別の合言葉。
  expect(nextGesture(before, tempo(122), at(12), 1000 + GESTURE_WINDOW_MS + 1)?.key).toBe("tempo:12.1");
  // 画面の revision が進んでいれば、数えなおす。同じ revision なら、別の対象も一緒に数える。
  expect(nextGesture(endGesture(second), tempo(123), at(13), 1200)?.key).toBe("tempo:13");
  expect(nextGesture(endGesture(before), gain(1, 3), at(12), 1100)?.key).toBe("param:105:gain_db:12.1");
  expect(endGesture(null)).toBeNull();
});

// 性質テスト (editor.test.ts) が見つけた: あいだに別の操作をはさむと数え直して、前のジェスチャーと同じ合言葉になっていた。
test("a key is not used twice even when another operation came in between at the same revision", () => {
  const first = nextGesture(null, tempo(121), at(12), 0);
  const between = [
    nextGesture(first, gain(1, 3), at(12), 10),
    nextGesture(first, { type: "track_stop", track: { id: 1 } }, at(12), 10),
  ];
  for (const other of between) expect(nextGesture(other, tempo(122), at(12), 20)?.key).not.toBe(first?.key);
});

// レビュー (#82): 画面のジェスチャーは、画面自身のファイル操作でしか切れなかった。CLI が別の文書に替えると、
// 替わった先の revision がたまたま同じとき、前の文書で始めた合言葉のまま続いていた。
test("a gesture does not go on into another document, even at the same revision and within the window", () => {
  const before = nextGesture(null, tempo(121), at(12), 1000);
  const elsewhere = nextGesture(before, tempo(122), at(12, "00000000000000a1.1"), 1100);
  expect(elsewhere).toMatchObject({ key: "tempo:12", target: "tempo", document: "00000000000000a1.1", at: 1100 });
  // 合言葉の文字は同じでも、続きではない: 替わった先で始まった、別のジェスチャー。
  expect(elsewhere?.document).not.toBe(before?.document);
  // 続きにならないので、始めたときの revision が違えば、合言葉も違う。
  expect(nextGesture(before, tempo(122), at(40, "00000000000000a1.1"), 1100)?.key).toBe("tempo:40");
  // 同じ文書なら、revision が進んでいても続き (合言葉は、始めたときのまま)。
  expect(nextGesture(before, tempo(122), at(40), 1100)?.key).toBe("tempo:12");
});

test("presses that change how strong the same notes are go on as one step", () => {
  const clip = { track: { id: 1 }, scene: { clip: 5 } };
  const one = (id: number) => gestureTarget({ type: "note_set_velocity", ...clip, note: { id }, velocity: 90 });
  expect(one(7)).toBe("loud:5:7");
  expect(one(8)).not.toBe(one(7));
  expect(gestureTarget({ type: "notes_velocity", ...clip, notes: [{ id: 7 }], by: 1 })).toBe("louds:5");
});
