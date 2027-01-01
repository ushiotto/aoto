// 打音が、音の絵に入りきらないほど多い音 (`pad`) の、終わりのほうのループ: 端のすぐ手前の打音だけを尋ねて、重なりを決める。
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { settled } from "./chainHarness";
import { BREAK } from "./clipFixtures";
import { changed, face, openClip, PAD, song } from "./clipHarness";
import { present } from "./present";

vi.mock(import("../api"));

/** 音を半分の速さで鳴らして、`start` から終わりまでをくり返すクリップ。 */
const looping = (start: number, asset: number) =>
  song({
    asset,
    warp: {
      enabled: true,
      mode: "beats",
      markers: [
        { frame: 0, beat: 0 },
        { frame: 48_000, beat: 4 },
      ],
    },
    looping: true,
    loop_span: { start, end: 48_000 },
    loop_fade_ms: 10,
  });
/** 45,000 と 46,000 フレームの打音は、全体の絵には入っていない。 */
const crowded = (start: number) => looping(start, PAD.id);
const parts = () => vi.mocked(api.read).mock.calls.flatMap(([request]) => ("part" in request ? [request.part] : []));
const loopAt = (start: number) => ({ start, end: 48_000, points: 1 });
const dipped = () => face().queryByText(/クロスフェードをせず/u) !== null;
const doubted = () => face().queryByText(/全部は見ていない/u) !== null;

/** 次に読む絵の答えを止める (テンポは、止めない)。戻り値を呼ぶと届く。 */
function holdNextRead(): () => void {
  const waiting: (() => void)[] = [];
  const held = new Promise<void>((resolve) => {
    waiting.push(resolve);
  });
  const answered = present(vi.mocked(api.read).getMockImplementation());
  let holding = true;
  vi.mocked(api.read).mockImplementation(async (request) => {
    const own = holding && request.op !== "clip_tempo";
    if (own) holding = false;
    if (own) await held;
    return answered(request);
  });
  return present(waiting[0]);
}

test("a hit past those that fit into the picture shortens the overlap, and is asked for once for each loop", async () => {
  await openClip({ project: crowded(44_500) });
  expect([dipped(), doubted()]).toEqual([false, false]);
  changed(1, { project: crowded(45_100) });
  expect(doubted()).toBe(false);
  await settled();
  expect(parts()).toEqual([loopAt(45_100)]);
  expect([dipped(), doubted()]).toEqual([true, false]);
  // もとのループは、もう確かめてある。
  changed(2, { project: crowded(44_500) });
  await settled();
  expect(parts()).toEqual([loopAt(45_100)]);
  expect([dipped(), doubted()]).toEqual([false, false]);
});

test("a late answer about the loop before is not taken for the one that is there now", async () => {
  await openClip({ project: crowded(44_510) });
  const answer = holdNextRead();
  changed(1, { project: crowded(44_600) });
  await settled();
  // 答えを待つあいだに、ループが動いた。
  changed(2, { project: crowded(44_700) });
  await settled();
  expect(parts()).toEqual([loopAt(44_600)]);
  answer();
  await settled();
  expect(parts()).toEqual([loopAt(44_600), loopAt(44_700)]);
});

test("a sound whose hits all fit is not asked about its loop", async () => {
  await openClip({ project: looping(44_520, BREAK.id) });
  changed(1, { project: looping(45_120, BREAK.id) });
  await settled();
  expect(parts()).toEqual([]);
});
