// 並びの中のもの (ワープのマーカー、エンベロープの点、ノート) のドラッグと選択: 自分の操作・断り・遅れた答え・行く末の分からない答え・ほかからの変更・
// Undo を、でたらめに混ぜても、
//
// - 選んだものを、別のものと取り違えない。アプリ役 (src/test/lineWorld.ts) は、画面の知らない名札をものに付けておき、届いた Command が、
//   押したときに選んでいたものを指すかを確かめる。
// - 離したとたんに、絵が変わらない (前の場所へ戻って見えない)。答えがすべて届いたら、アプリの並びのとおりに描く (送ったものが残らない)。
import { expect, test } from "vitest";
import { yOf } from "../logic/laneDrawing";
import { CUTOFF, laneFor } from "./laneFixtures";
import { walks } from "./lineWalk";
import { MarkerDesk } from "./MarkerDesk";
import { markerWorld } from "./markerWorld";
import { NoteDesk } from "./NoteDesk";
import { notePlace, noteWorld } from "./noteWorld";
import { PointDesk } from "./PointDesk";
import { pointWorld } from "./pointWorld";

test("a marker is never taken for another, and never goes back at the release", async () => {
  const reached = await walks(() => ({
    world: markerWorld(),
    desk: (view, run, seen) => <MarkerDesk view={view} run={run} seen={seen} />,
    at: ({ frame }) => ({ x: frame / 100, y: 8 }),
    width: 480,
  }));
  // 選ぶ・動かす・消すが、ほんとうに届いている。
  expect(reached).toBeGreaterThan(100);
}, 60_000);

test("a point is never taken for another, and never goes back at the release", async () => {
  const { scale } = laneFor(CUTOFF);
  const reached = await walks(() => ({
    world: pointWorld(),
    desk: (view, run, seen) => <PointDesk view={view} run={run} seen={seen} />,
    at: ({ beat, value }) => ({ x: beat * 100, y: yOf(scale.heightOf(value)) }),
    width: 400,
  }));
  expect(reached).toBeGreaterThan(100);
}, 60_000);

// ノートには、選択が無い: 動かす・長さと強さを変える・押して消す・足す。
test("a note is never taken for another, and never goes back at the release", async () => {
  const reached = await walks(() => ({
    world: noteWorld(),
    desk: (view, run, seen) => <NoteDesk view={view} run={run} seen={seen} />,
    at: ({ start }) => ({ x: start * 80, y: 100 }),
    place: notePlace,
    width: 320,
  }));
  expect(reached).toBeGreaterThan(100);
}, 60_000);
