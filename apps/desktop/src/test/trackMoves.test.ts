// トラックの並べ替えと複製の、答え合わせ。答え (src/test/rules/) は、本物の Command を実行したもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, test } from "vitest";
import { copyOf, dropTrack, grabTrack, nudgeTrack } from "../logic/trackDrag";
import type { Project } from "../types";
import { project, track } from "./fixtures";
import { commandOf } from "./onlyCommand";
import { TRACK_COPIES, TRACK_MOVES } from "./rules/trackMoves";

type Move = (typeof TRACK_MOVES)[number];

const songOf = (tracks: Move["tracks"]): Project => project({ tracks: tracks.map((own) => track({ ...own })) });
/** 画面が、残りの `position` 番めの前 (残りの数を超えたら、いちばん右) に離したときに描く並び。そこがなければ null。 */
function drawn({ tracks, track: id, position }: Move): readonly number[] | null {
  const drag = grabTrack(songOf(tracks).tracks, id, 0);
  const places = [...drag.order.filter((own) => !drag.moving.includes(own)), "end" as const];
  const before = places[position - 1];
  return before === undefined ? null : (dropTrack({ ...drag, from: null, before })?.to ?? drag.order);
}

test("a track that is let go is drawn where the app will put it", () => {
  expect(TRACK_MOVES.map((move) => drawn(move))).toEqual(TRACK_MOVES.map(({ to }) => to));
});

/** キーで隣へ動かしたときの、アプリの並び。端でも動くところがなければ undefined。 */
function nudged({ tracks, track: id }: Move, by: 1 | -1): readonly number[] | null | undefined {
  const command = commandOf(nudgeTrack(id, by), songOf(tracks));
  if (command?.type !== "track_move") return undefined;
  const same = TRACK_MOVES.filter((own) => own.track === id && JSON.stringify(own.tracks) === JSON.stringify(tracks));
  return same.find(({ position }) => position === command.position)?.to;
}

test("a key moves a track only to places the app takes, and never to where it stands", () => {
  const moves = TRACK_MOVES.flatMap((move) => [nudged(move, 1), nudged(move, -1)]).filter((to) => to !== undefined);
  expect(moves.length).toBeGreaterThan(0);
  expect(moves).not.toContain(null);
  const still = TRACK_MOVES.map((move) => [move.tracks.map(({ id }) => id).join(), nudged(move, 1)?.join()]);
  expect(still.filter(([was, now]) => was === now)).toEqual([]);
});

test("the copy of a track is found where the app puts it", () => {
  const found = TRACK_COPIES.map(({ tracks, track: id }) => copyOf(songOf(tracks).tracks, id));
  expect(found).toEqual(TRACK_COPIES.map(({ copy }) => copy));
});
