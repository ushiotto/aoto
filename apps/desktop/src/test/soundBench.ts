// 見つけた音を 1 ページずつ読む手順 (src/logic/soundSearch.ts) を比べる相手: 索引が変わるアプリ役。
import { expect } from "vitest";
import type { Delivery } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { OutsideRequest } from "../logic/request";
import { listOf, SHELF, type SoundList } from "../logic/soundPages";
import { createSoundSearch } from "../logic/soundSearch";
import type { FailureKind, JobId, SoundEntry, SoundReport } from "../types";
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

/** アプリ役が受け取った依頼。`begin` を呼ぶと、仕事の名前が、頼んだ側に届く。 */
interface Asked {
  request: Search;
  job: JobId;
  quiet: boolean;
  early: Outcome;
  begin: () => void;
  resolve: (delivery: Delivery) => void;
}

/** 索引 1 つを持つアプリ役。仕事の名前は `begin` を、答えは `answer` を呼ぶまで届かない。 */
export function bench(start: readonly string[]) {
  let index = start;
  let version = 0;
  let list = listOf(SHELF);
  const state: { fails: FailureKind | null; folder: string } = {
    fails: null,
    folder: "/s",
  };
  const asked: Asked[] = [];
  const log: Search[] = [];
  /** やめるように言われた仕事。 */
  const cancelled: JobId[] = [];
  /** 頼んだ側が名前を知った仕事。 */
  const begun = new Set<JobId>();
  const search = createSoundSearch({
    send: (request, quiet, tell) =>
      new Promise((resolve) => {
        if (request.op !== "sound_search") throw new Error(request.op);
        log.push(request);
        const job = `job ${String(log.length)}`;
        const begin = () => {
          if (begun.has(job)) return;
          begun.add(job);
          tell(job);
        };
        asked.push({ request, job, quiet, early: outcomeOf(request), begin, resolve });
      }),
    cancel: (job) => {
      cancelled.push(job);
    },
    changed: (changed) => {
      list = changed;
    },
  });
  /** `channels` で絞ると、名前に「1」のあるものだけ。 */
  const foundBy = (words: string, channels?: number) =>
    index.filter((name) => name.includes(words) && (channels === undefined || name.includes("1")));
  const outcomeOf = ({ words = "", channels, after }: Search): Outcome => {
    if (state.fails !== null) return { ok: false, refusal: { kind: state.fails, message: "no" } };
    const [from = 0, of = version] = (after ?? "").split("-").filter(Boolean).map(Number);
    if (of !== version) return { ok: false, refusal: { kind: "stale", message: "changed" } };
    const found = foundBy(words, channels);
    const end = from + LIMIT;
    const more = end < found.length ? { next: `${String(end)}-${String(version)}` } : {};
    const page = { sounds: found.slice(from, end).map((name) => entry(name)), matched: found.length, ...more };
    return { ok: true, view: view({ sounds: reportOf(state.folder, page) }) };
  };
  const lateOf = ({ request, job }: Asked): Outcome =>
    cancelled.includes(job) ? { ok: false, refusal: { kind: "cancelled", message: "stopped" } } : outcomeOf(request);
  const begin = () => {
    asked[0]?.begin();
  };
  /** 待っている依頼 1 つに答える。`early` なら、頼まれたときに決めてあった答えを、いま届ける (やめるのが、間に合わなかった)。 */
  const answer = async (early = false) => {
    expect(asked.length, "1 度に頼むのは 1 つ").toBe(1);
    const one = asked.shift();
    one?.resolve({ sent: true, request: one.request, outcome: early ? one.early : lateOf(one), dropped: 0 });
    await settle();
  };
  const answerAll = async (): Promise<void> => {
    if (asked.length === 0) return;
    await answer();
    await answerAll();
  };
  return {
    search,
    state,
    asked,
    log,
    cancelled,
    begun,
    begin,
    answer,
    answerAll,
    found: foundBy,
    list: () => list,
    becomes(next: readonly string[]) {
      index = next;
      version += 1;
    },
  };
}
