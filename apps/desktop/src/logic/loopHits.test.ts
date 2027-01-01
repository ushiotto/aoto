import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { asked, CLIP_REGIONS, halved, pictured, played, unasked } from "../test/clipRegions";
import type { AssetSource } from "../types";
import { clipDrawing, clipRegions, clipTime } from "./clipWave";
import { loopToAsk } from "./loopHits";
import type { Hits } from "./warpJoin";

/** 絵に入りきらない打音のある音の、くり返すクリップ。 */
const LOOPING = CLIP_REGIONS.flatMap((row) => (row.loop === null ? [] : [{ row, loop: row.loop }]));
type Row = (typeof LOOPING)[number]["row"];
const sourceOf = ({ frames, rate }: Row): AssetSource => ({ ...BREAK.source, frames, sample_rate: rate });
const regions = (row: Row, hits: Hits) => clipRegions(row.audio, sourceOf(row), row.tempo, hits);
const wanted = (row: Row, hits: Hits) => loopToAsk(row.audio, sourceOf(row), row.tempo, hits);
/** 打音を 1 つも知らなくても、重ねるつもりのもの。 */
const crosses = ({ row }: (typeof LOOPING)[number]) => (regions(row, unasked(row))?.lap?.over ?? 0) > 0;

test("the engine's table has loops past the hits that fit into a picture", () => {
  expect(CLIP_REGIONS.filter(({ left_out: left }) => left > 0).length).toBeGreaterThan(5);
});

test("only the loop is asked for, and only when a hit that is not known could shorten its overlap", () => {
  for (const { row, loop } of LOOPING.filter((one) => crosses(one)))
    expect(wanted(row, unasked(row))).toEqual({ start: loop[0], end: loop[1], points: 1 });
  for (const { row } of LOOPING.filter((one) => !crosses(one))) expect(wanted(row, unasked(row))).toBeNull();
});

test("the two hits before the ends of a loop give the engine's overlap, however many hits there are", () => {
  for (const { row } of LOOPING) {
    const [hits, source] = [asked(row), sourceOf(row)];
    expect(wanted(row, hits)).toBeNull();
    const drawing = clipDrawing(row.audio, source, halved(row));
    expect(
      pictured(row, regions(row, hits), clipTime(row.audio, source, { length: 1, tempo: row.tempo }), drawing),
    ).toEqual(played(row));
  }
});
