// 見つけた音を 1 ページずつ読む手順 (src/logic/soundSearch.ts) を比べる相手: 索引が変わるアプリ役。
import { expect } from "vitest";
import type { Delivery } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { OutsideRequest } from "../logic/request";
import { listOf, SHELF, type SoundList } from "../logic/soundPages";
import { createSoundSearch } from "../logic/soundSearch";
import type { FailureKind, SoundEntry, SoundReport } from "../types";
import { view } from "./fixtures";

const LIMIT = 500;
type Search = Extract<OutsideRequest, { op: "sound_search" }>;

const entry = (name: string): SoundEntry => ({ path: `/s/${name}`, folder: "/s", seen: name, bytes: 1 });
export const names = (list: SoundList) => list.sounds.map(({ seen }) => seen);
export const many = (count: number, of: string) => Array.from({ length: count }, (_, at) => `${of} ${String(at)}`);
export const reportOf = (folder: string, page?: SoundReport["page"]): SoundReport => ({
  folders: [{ path: folder, state: "scanned" }],
  index: { state: "ready", sounds: 1 },
  ...(page && { page }),
});

/** 届いた答えの続き (約束の連なり) を、終わりまで進める。 */
export const settle = async (left = 10): Promise<void> => {
  await Promise.resolve();
  if (left > 0) await settle(left - 1);
};

/** 索引 1 つを持つアプリ役。答えは、`answer` を呼ぶまで届かない。 */
export function bench(start: readonly string[]) {
  let index = start;
  let version = 0;
  let list = listOf(SHELF);
  const state: { blocked: boolean; fails: FailureKind | null; folder: string } = {
    blocked: false,
    fails: null,
    folder: "/s",
  };
  const asked: { request: Search; quiet: boolean; early: Outcome; resolve: (delivery: Delivery) => void }[] = [];
  const log: Search[] = [];
  const timers = new Set<() => void>();
  const search = createSoundSearch({
    send: (request, quiet) =>
      new Promise((resolve) => {
        if (request.op !== "sound_search") throw new Error(request.op);
        log.push(request);
        asked.push({ request, quiet, early: outcomeOf(request), resolve });
      }),
    after: (_, run) => {
      timers.add(run);
      return () => {
        timers.delete(run);
      };
    },
    blocked: () => state.blocked,
    changed: (changed) => {
      list = changed;
    },
  });
  const foundBy = (words: string) => index.filter((name) => name.includes(words));
  const outcomeOf = ({ words = "", after }: Search): Outcome => {
    if (state.fails !== null) return { ok: false, refusal: { kind: state.fails, message: "no" } };
    const [from = 0, of = version] = (after ?? "").split("-").filter(Boolean).map(Number);
    if (of !== version) return { ok: false, refusal: { kind: "stale", message: "changed" } };
    const found = foundBy(words);
    const end = from + LIMIT;
    const more = end < found.length ? { next: `${String(end)}-${String(version)}` } : {};
    const page = { sounds: found.slice(from, end).map((name) => entry(name)), matched: found.length, ...more };
    return { ok: true, view: view({ sounds: reportOf(state.folder, page) }) };
  };
  /** 待っている依頼 1 つに答える。`early` なら、頼まれたときに決めてあった答えを、いま届ける。 */
  const answer = async (early = false) => {
    expect(asked.length, "1 度に頼むのは 1 つ").toBe(1);
    const one = asked.shift();
    one?.resolve({ sent: true, request: one.request, outcome: early ? one.early : outcomeOf(one.request), dropped: 0 });
    await settle();
  };
  const answerAll = async (): Promise<void> => {
    if (asked.length === 0) return;
    await answer();
    await answerAll();
  };
  const tick = async () => {
    const due = [...timers];
    timers.clear();
    for (const run of due) run();
    await settle();
  };
  return {
    search,
    state,
    asked,
    log,
    timers,
    answer,
    answerAll,
    tick,
    found: foundBy,
    list: () => list,
    becomes(next: readonly string[]) {
      index = next;
      version += 1;
    },
  };
}
