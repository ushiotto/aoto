// パッドの出口の、答え合わせ。答え (src/test/rules/) は、本物の Command と、エンジンの出した音
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it, test } from "vitest";
import { chainHears, exitOf, exitPick } from "../logic/padExits";
import { knownPads } from "../logic/pads";
import { racksOf } from "../logic/racks";
import type { Pad, PadId, RackChainId, Track, TrackId } from "../types";
import { PAD_NAMES, PAD_SOUNDS, PROJECT } from "./rules/padChains";

const trackOf = (id: TrackId): Track => {
  const found = PROJECT.tracks.find((own) => own.id === id);
  if (found === undefined) throw new Error(`no track ${id}`);
  return found;
};

/** 画面がチェーンについて言う言葉。 */
function wordsOf(track: Track, chain: RackChainId): string | null {
  const rack = racksOf(track).find(({ chains }) => chains.some(({ id }) => id === chain));
  return rack === undefined ? "ラックがない" : chainHears(track, rack, chain);
}
/** その言葉が、`pad` も入ると言っているか。何も言わないのは、どのパッドも入るとき。 */
function claims(words: string | null, pad: Pad, track: Track, chain: RackChainId): boolean {
  if (words === null || /すべてのパッドが入る|どのパッドも素通し/u.test(words)) return true;
  const exit = exitOf(track, pad);
  if (exit === null || exit.resting) return words.includes("名指しのないパッド");
  return exit.chain === chain && words.includes("名指しした");
}
/** 画面の言葉で、`pad` が入るチェーンか。 */
function isSaid(track: Track, chain: RackChainId, id: PadId): boolean {
  const pads = knownPads(track).filter((pad) => pad.id === id);
  return pads.some((pad) => claims(wordsOf(track, chain), pad, track, chain));
}

it.each(PAD_SOUNDS)("pad $pad of $track sounds in chain $chain as told: $heard", ({ track, pad, chain, heard }) => {
  expect(isSaid(trackOf(track), chain, pad)).toBe(heard);
});

/** 名指しして、音もそのチェーンに入るパッドの数。 */
const heardByName = (track: Track, chain: RackChainId): number => {
  const named = knownPads(track).filter((pad) => pad.chain === chain);
  return named.filter(({ id }) => PAD_SOUNDS.some((own) => own.pad === id && own.chain === chain && own.heard)).length;
};
/** チェーンの言葉が言う、名指ししたパッドの数。言わなければ空。 */
const countSaid = (words: string | null): string[] =>
  [...String(words).matchAll(/名指しした (\d+) 枚/gu)].map((found) => found[1] ?? "");
const counts = PROJECT.tracks.flatMap((track) =>
  racksOf(track).flatMap(({ chains }) =>
    chains.flatMap(({ id }) =>
      countSaid(wordsOf(track, id)).map((said) => ({ said, heard: String(heardByName(track, id)) })),
    ),
  ),
);

test("a chain that counts the pads naming it counts those it hears", () => {
  expect(new Set(counts.map(({ said }) => said))).toEqual(new Set(["1", "2"]));
  expect(counts.filter(({ said, heard }) => said !== heard)).toEqual([]);
});

/** `pad` の出口の欄で、選ぶと効くチェーン。 */
const offered = (track: Track, id: PadId): readonly RackChainId[] => {
  const picks = knownPads(track).flatMap((pad) => (pad.id === id ? (exitPick(track, pad)?.choices ?? []) : []));
  return picks.filter(({ resting }) => !resting).map(({ chain }) => chain);
};

it.each(PAD_NAMES)("naming chain $chain of $track is offered as the app takes it: $refused", (row) => {
  expect(offered(trackOf(row.track), row.pad).includes(row.chain)).toBe(row.refused === null);
});
