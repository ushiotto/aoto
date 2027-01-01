// MIDI ファイルのテンポの変化を曲に置く前に言うことが、アプリのしたことと同じか (表は本物の取り込み)。
import { expect, test } from "vitest";
import { metTempos, pickedPlace, placedTempos, placeOptions, tempoNotes, whyNoTempos } from "./midiTempos";
import type { MidiTempos } from "../types";
import { project } from "../test/fixtures";
import { FILE_TEMPOS } from "../test/rules/fileTempos";

const song = (places: readonly number[], many = 0) => {
  const far = Array.from({ length: many }, (_, index) => 100 + index);
  return project({ tempos: [...places, ...far].map((at) => ({ at, bpm: 90 })) });
};

const rows = FILE_TEMPOS.map((row) => ({ row, met: metTempos(song(row.song, row.many), row.file, row.at) }));
const WHY = { near: "近すぎる", many: "上限の 1000 個" } as const;

test("the dialog says beforehand where the app refuses, for the same reason", () => {
  const reasons = (["near", "many"] as const).map((refused) => rows.filter(({ row }) => row.refused === refused));
  const words = reasons.map((own) => own.map(({ met }) => String(met.why)));
  expect(words[0]?.length).toBeGreaterThan(0);
  expect(words[1]?.length).toBeGreaterThan(0);
  expect(words[0]?.filter((why) => !why.includes(WHY.near))).toEqual([]);
  expect(words[1]?.filter((why) => !why.includes(WHY.many))).toEqual([]);
  const through = rows.filter(({ row }) => row.refused === null);
  expect(new Set(through.map(({ met }) => met.why))).toEqual(new Set([null]));
});

const placed = rows.flatMap(({ row, met }) => (row.placed === null ? [] : [{ row, met, placed: row.placed }]));

test("it counts what the app then replaces and places", () => {
  expect(placed.map(({ met }) => met.replaced)).toEqual(placed.map((own) => own.placed.replaced));
  // 数が減るのは、ファイルの終わりに残る変化があると言ったときだけ。
  const sure = placed.filter(({ met }) => !met.near);
  const wanted = sure.map(({ row }) => [row.file.changes + Number(row.at > 0), row.file.merged]);
  expect(sure.map((own) => [own.placed.placed, own.placed.merged])).toEqual(wanted);
  const fewer = placed.filter((own) => own.placed.merged > own.row.file.merged);
  expect(fewer.length).toBeGreaterThan(0);
});

const FILE: MidiTempos = { first: 120, written: false, changes: 3, merged: 2, beats: 8 };

test("a change exactly 1/16 beat after the end of the file is not in its way", () => {
  const near = [8, 8.03125, 8.0625].map((at) => metTempos(song([at]), FILE, 0).near);
  expect(near).toEqual([true, true, false]);
});

test("a place too near is named like every place of the window, also between the beats", () => {
  // 9.95 拍は、3 小節めの 2 拍めの、0.95 拍 (480 分の 456) うしろ。
  expect(metTempos(song([9.95]), FILE, 10).why).toBe(
    "曲の 3:2:456 にあるテンポの変化に近すぎるので、ここからは入れられません。入れなければ、ノートは置けます",
  );
  expect(metTempos(song([]), FILE, 0.05).why).toContain("曲の頭に近すぎる");
});

test("the tempo there, what goes in and what it replaces are told, with the bar as a number", () => {
  const own = song([4, 12]);
  const place = pickedPlace("bar", own, 6.5);
  expect(place).toEqual({ from: "bar", at: 4 });
  expect(placeOptions(own, place).options[2]?.label).toBe("2 小節めから");
  expect(tempoNotes(own, FILE, { from: "bar", at: 4 })).toEqual([
    "2 小節めで、いまの 90 BPM が 120 BPM になります (ファイルに書いていないので、MIDI ファイルの決まりの値)",
    "そのあとに、変化を 3 個置きます (近すぎる 2 個は、時間が変わらないようにまとめます)",
    "ファイルの長さのあいだにある、曲の変化 1 個は置き換わります",
    "ファイルの終わりにある曲の変化は残り、そのすぐ手前になるファイルの変化は入りません",
    "クリップは、曲には並びません。合わせて聞くには、曲の同じ位置に並べてください",
  ]);
  const plain = tempoNotes(song([]), { ...FILE, written: true, merged: 0 }, { from: "start", at: 0 });
  expect(plain).toHaveLength(3);
  expect(plain[1]).toBe("そのあとに、変化を 3 個置きます");
  expect([pickedPlace("out", own, 6.5), pickedPlace("start", own, 6.5)]).toEqual([null, { from: "start", at: 0 }]);
});

test("a file whose tempos cannot be placed says why, and what was placed is told without its own first one", () => {
  expect(whyNoTempos(FILE)).toBeNull();
  expect(whyNoTempos({ ...FILE, refused: { name: "long_midi_tempos" } })).toContain("長すぎて");
  const four = { at: 4, first: 100, placed: 3, merged: 1, replaced: 2 };
  expect(placedTempos(four)).toEqual([
    "テンポを 100 BPM にして、そのあとに変化を 2 個置いた",
    "近すぎる変化 1 個はまとめた",
    "曲にあった変化 2 個は置き換えた",
  ]);
  expect(placedTempos({ at: 0, first: 100, placed: 3, merged: 0, replaced: 0 })).toEqual([
    "テンポを 100 BPM にして、そのあとに変化を 3 個置いた",
  ]);
});
