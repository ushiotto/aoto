import { expect, test } from "vitest";
import { SONG_CUTS } from "../test/songCuts";
import { painted } from "../test/songBrush";
import { placement } from "../test/songRoll";
import { cutBy, cutsBy, cutText, lostIn } from "./songCut";

type Row = (typeof SONG_CUTS)[number];
const songOf = ({ song }: Row) => song.map(([from, until], at) => placement(at, from, until));
const cutsOf = ({ held, to: [start, end], ...row }: Row) =>
  cutBy(songOf({ held, to: [start, end], ...row }), held, { start, end });

/** 表の 1 行で、画面の式が言う、残るもの。 */
function leftBy(row: Row) {
  const cuts = new Map(cutsOf(row).map(({ own, left }) => [own.clip.id, left]));
  return songOf(row)
    .filter(({ clip }) => clip.id !== row.held)
    .flatMap((own) => (cuts.get(own.clip.id) ?? [own]).map((rest) => [own.clip.id, rest.start, rest.end]));
}

/** 表の 1 行で、もとのまま残らないもの。動かすもの自身は、入らない。 */
const touchedIn = ({ song, held, left }: Row) =>
  song.flatMap(([from, until], at) => {
    const isWhole = left.some(([own, start, end]) => own === at && start === from && end === until);
    return at === held || isWhole ? [] : [at];
  });

test("what is shown as cut is what the app cuts, in every case of its table", () => {
  expect(SONG_CUTS.length).toBeGreaterThan(100);
  for (const row of SONG_CUTS) {
    expect(leftBy(row), JSON.stringify(row)).toEqual(row.left);
    // 動かすもの自身を「切る」と数えない: いたところへ少しだけ動かしても、何も失われない。
    expect(cutsOf(row).map(({ own }) => own.clip.id)).toEqual(touchedIn(row));
  }
});

test("what is lost is the rest of it, with a remainder too short to stay", () => {
  const song = [placement(1, 0, 4), placement(2, 4, 8), placement(3, 8, 12)];
  const lost = (start: number, end: number) =>
    cutBy(song, null, { start, end }).map((cut) => [cut.own.clip.id, cut.lost]);
  expect(lost(1, 2)).toEqual([[1, [{ start: 1, end: 2 }]]]);
  // 1 の頭に残る 1/32 拍は、短すぎて一緒に消える。
  expect(lost(1 / 32, 9)).toEqual([
    [1, [{ start: 0, end: 4 }]],
    [2, [{ start: 4, end: 8 }]],
    [3, [{ start: 8, end: 9 }]],
  ]);
  // 終わりに残る 1/32 拍も。
  expect(lost(1, 4 - 1 / 32)).toEqual([[1, [{ start: 1, end: 4 }]]]);
  expect(lost(12, 20)).toEqual([]);
});

test("the words count what is cut and what is gone, and say nothing when nothing is lost", () => {
  const song = [placement(1, 0, 4), placement(2, 4, 8), placement(3, 8, 12)];
  const words = (start: number, end: number) => cutText(cutBy(song, null, { start, end }));
  expect([words(12, 16), words(1, 2), words(4, 8), words(2, 10)]).toEqual([
    null,
    "1 つを切る",
    "1 つを消す",
    "2 つを切る・1 つを消す",
  ]);
});

test("what is lost is drawn in one piece where no gap would be seen, and only where it is in sight", () => {
  const song = [placement(1, 0, 4), placement(2, 4, 8), placement(3, 8.5, 12), placement(4, 14, 40)];
  const cuts = cutBy(song, null, { start: 2, end: 20 });
  // 1 拍 = 4 px: 8 と 8.5 のあいだは 2 px、12 と 14 のあいだは 8 px。
  expect(lostIn(cuts, { start: 0, end: 16 }, 64)).toEqual([
    { left: 8, width: 40 },
    { left: 56, width: 8 },
  ]);
  expect(lostIn(cuts, { start: 100, end: 116 }, 64)).toEqual([]);
});

const hole = (start: number, end: number) => ({ start, end });
const HOLES = [
  [hole(1, 2), hole(3, 3.5)],
  [hole(0, 1), hole(1, 2), hole(2, 4.5)],
  [hole(1 / 32, 1), hole(1 + 1 / 32, 7), hole(8, 9), hole(10, 11 + 31 / 32)],
  [hole(3, 13), hole(19, 20), hole(24, 30)],
  [hole(5, 6), hole(13, 20)],
];

test.each(HOLES.flatMap((holes) => [[], [3], [1, 4]].map((held) => ({ holes, held }))))(
  "several holes at once cut what a brush would, and leave what is held: $holes, $held",
  ({ holes, held }) => {
    const song = [
      placement(1, 0, 4),
      placement(2, 4, 5),
      placement(3, 6, 12),
      placement(4, 12, 13),
      placement(5, 20, 24),
    ];
    const cuts = cutsBy(song, new Set(held), holes);
    const touched = song
      .filter(({ clip }) => !held.includes(clip.id))
      .filter(({ start, end }) => holes.some((one) => one.start < end && one.end > start));
    expect(cuts.map(({ own }) => own.clip.id)).toEqual(touched.map(({ clip }) => clip.id));
    expect(cuts.map(({ left }) => left)).toEqual(touched.map((own) => painted(own, holes)));
  },
);
