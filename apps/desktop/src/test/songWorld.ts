// トラックの並びの持ち主 (src/logic/heldLists.ts) のテストの土台: アプリ役と、読みと、時計。表示は、遅れて届くことも、届かないこともある。
import { createHeldLists } from "../logic/heldLists";
import type { SentOutcome } from "../logic/refusal";
import { completed, isNewer } from "../logic/viewOrder";
import type { SentView, View } from "../types";
import { tick } from "./closeHarness";
import { clip, project, track, view } from "./fixtures";
import { padOn } from "./padFixture";
import { createSentLists } from "./sentLists";
import { summarize } from "./summary";

/** トラックごとの、配置の始まり。空なら、曲がない。 */
type Songs = Readonly<Record<number, readonly number[]>>;
/** トラックごとの、スロットのクリップの ID。書いていなければ、空のスロットが 1 つ。 */
type Slots = Readonly<Record<number, readonly number[]>>;

interface Role {
  document: number;
  sequence: number;
  songs: Songs;
  slots: Slots;
  /** トラックごとの、パッドの ID。書いていないか空なら、パッドがない。 */
  pads: Slots;
}

const placed = (start: number) => ({
  start,
  end: start + 1,
  offset: 0,
  fade_in: 0,
  fade_out: 0,
  clip: clip({ id: 1000 + start }),
});

/** アプリ役の状態の、並びのそろった表示。 */
function whole({ document, sequence, songs, slots, pads }: Role): View {
  const { song: _, ...bare } = track({ clips: [] });
  const tracks = Object.entries(songs).map(([id, starts]) =>
    Object.assign(
      { ...bare, id: Number(id), clips: slots[Number(id)]?.map((own) => clip({ id: own })) ?? [null] },
      starts.length > 0 && { song: starts.map((start) => placed(start)) },
      { pads: (pads[Number(id)] ?? []).map((own) => padOn(own, own, null)) },
    ),
  );
  return view({
    document: `a.${document}`,
    sequence: String(sequence),
    revision: sequence,
    project: summarize({ ...project({ tracks: [] }), tracks }, null),
  });
}

const startsIn = (shown: View): Record<string, readonly number[] | null> =>
  Object.fromEntries(
    shown.project.tracks.flatMap(({ id, song }) =>
      song === undefined ? [] : [[id, song.list?.map(({ start }) => start) ?? null]],
    ),
  );

const idsIn = (shown: View): Record<string, readonly (number | null)[] | null> =>
  Object.fromEntries(
    shown.project.tracks.map(({ id, clips }) => [id, clips.list?.map((own) => own?.id ?? null) ?? null]),
  );
const padsIn = (shown: View): Record<string, readonly number[] | null> =>
  Object.fromEntries(
    shown.project.tracks.flatMap(({ id, pads }) =>
      pads === undefined ? [] : [[id, pads.list?.map((own) => own.id) ?? null]],
    ),
  );
/** 並びのすべて: 曲と、スロットと、パッド。 */
const listsIn = (shown: View) => ({ songs: startsIn(shown), slots: idsIn(shown), pads: padsIn(shown) });

/** `sent` の番号のまま、並びは付けずに、`as` の文書の表示にしたもの。 */
export function withoutLists(sent: SentView, { document, sequence }: SentView): SentView {
  const tracks = sent.project.tracks.map(({ clips, song, pads, ...bare }) => ({
    ...bare,
    clips: { at: clips.at },
    ...(song && { song: { at: song.at } }),
    ...(pads && { pads: { at: pads.at } }),
  }));
  return { ...sent, document, sequence, project: { ...sent.project, tracks } };
}

export function songWorld() {
  const problems: string[] = [];
  /** アプリが出して、まだ届いていない表示。 */
  const wire: SentView[] = [];
  /** 通し番号ごとの、アプリの並び。 */
  const truth = new Map<string, ReturnType<typeof listsIn>>();
  let role: Role = { document: 1, sequence: 0, songs: { 1: [0, 4], 2: [8] }, slots: {}, pads: {} };
  const songs = createSentLists();
  const reads: ((outcome: SentOutcome) => void)[] = [];
  const timers = new Set<{ ms: number; run: () => void }>();
  const counts = { read: 0, filled: 0 };
  const seen = { missing: 0, lost: 0, late: 0, refused: 0, replaced: 0 };
  let shown: View | null = null;
  const draw = (own: View) => {
    if (isNewer(own, shown)) shown = own;
    else if (shown !== null) shown = completed(shown, own);
  };
  const owner = createHeldLists({
    read: () => {
      counts.read += 1;
      return new Promise((resolve) => {
        reads.push(resolve);
      });
    },
    after: (ms, run) => {
      const timer = { ms, run };
      timers.add(timer);
      return () => {
        timers.delete(timer);
      };
    },
    filled: (full) => {
      counts.filled += 1;
      draw(full);
    },
  });
  const world = {
    counts,
    timers,
    reads,
    role: () => role,
    /** 出ている曲。無い並びは null。 */
    songs: () => shown && startsIn(shown),
    /** 出ているスロットのクリップ。無い並びは null。 */
    slots: () => shown && idsIn(shown),
    /** 出ているパッド。無い並びは null。 */
    pads: () => shown && padsIn(shown),
    /** 無い並びがある。 */
    lacks: () => shown !== null && Object.values(listsIn(shown)).some((lists) => Object.values(lists).includes(null)),
    sequence: () => shown?.sequence,
    /** アプリが変わって、答えを出す (まだ届かない)。 */
    change(change: Partial<Role>): SentView {
      role = { ...role, ...change, sequence: role.sequence + 1 };
      const full = whole(role);
      truth.set(full.sequence, listsIn(full));
      return songs.send(full);
    },
    hear(sent: SentView) {
      draw(owner.seen(sent));
    },
    /** 待っている読みに、いまの状態を答えるか、断る。 */
    async answer(refused = false) {
      const next = reads.shift();
      next?.(
        refused
          ? { ok: false, refusal: { kind: "rejected", message: "no" } }
          : { ok: true, view: songs.send(whole(role), true) },
      );
      await tick();
    },
    /** 待っている時計を、1 つ進める。 */
    wait() {
      const [timer] = timers;
      if (timer === undefined) return null;
      timers.delete(timer);
      timer.run();
      return timer.ms;
    },
  };
  const check = () => {
    if (shown === null) return;
    const now = listsIn(shown);
    const wanted = truth.get(shown.sequence);
    for (const name of ["songs", "slots", "pads"] as const) {
      const all = wanted?.[name] ?? {};
      if (Object.keys(now[name]).join() !== Object.keys(all).join()) problems.push(`other tracks have ${name}`);
      for (const [id, list] of Object.entries(now[name]))
        if (list !== null && JSON.stringify(list) !== JSON.stringify(all[id]))
          problems.push(`the ${name} of track ${id} are wrong`);
    }
    const isMissing = world.lacks();
    if (isMissing) seen.missing += 1;
    if (isMissing && reads.length + timers.size === 0) problems.push("a list is missing and nobody reads it");
    if (timers.size > 1) problems.push("more than one read at a time");
  };
  /** アプリの曲を、でたらめに変える。 */
  const alter = (pick: (sides: number) => number) => {
    const id = pick(3) + 1;
    const { [id]: _, ...rest } = role.songs;
    const start = pick(6);
    const which = pick(20);
    if (which === 0) {
      seen.replaced += 1;
      return { document: role.document + 1, songs: { 1: [start] }, slots: {}, pads: {} };
    }
    if (which > 15) return { pads: { ...role.pads, [id]: which === 16 ? [] : [40 + start, 40 + which] } };
    if (which > 11) return { slots: { ...role.slots, [id]: which === 12 ? [] : [100 + start, 100 + which] } };
    if (which < 4) return {};
    if (which === 4) return { songs: rest };
    return { songs: { ...role.songs, [id]: which === 5 ? [] : [start, start + 9] } };
  };
  /** でたらめに 1 つ起こす。`pick(n)` は、0 以上 n 未満の整数。 */
  const happen = async (pick: (sides: number) => number) => {
    const which = pick(20);
    if (which < 8) wire.push(world.change(alter(pick)));
    else if (which < 15) {
      const at = pick(Math.max(1, wire.length));
      const [sent] = wire.splice(at, 1);
      if (at > 0) seen.late += 1;
      if (sent !== undefined) world.hear(sent);
    } else if (which === 15) seen.lost += wire.splice(0, 1).length;
    else if (which < 19) {
      const refused = pick(3) === 0;
      if (refused && reads.length > 0) seen.refused += 1;
      await world.answer(refused);
    } else world.wait();
    check();
  };
  /** 読みがどれも通るようになれば、そろう。 */
  const settle = async () => {
    for (let turn = 0; turn < 20 && world.lacks(); turn += 1) {
      if (reads.length === 0) world.wait();
      // oxlint-disable-next-line no-await-in-loop -- 答えは 1 つずつ届く
      await world.answer();
    }
    if (world.lacks()) problems.push("a list never came");
  };
  return { ...world, problems, seen, happen, settle };
}
