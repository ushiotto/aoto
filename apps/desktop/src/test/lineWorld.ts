// 並びの中のもの (ワープのマーカー、エンベロープの点) の取り違えの性質テストの、アプリ役と CLI 役。ものに、画面の知らない名札を付けておく。
import type { Action, Intent } from "../logic/action";
import { createEditor } from "../logic/editor";
import { createOutbox } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { Project, Request, View } from "../types";
import { view } from "./fixtures";

export type Named<Item> = Item & { name: number };
export type Line<Item> = readonly Named<Item>[];
/** 選んでいるもの: 名札か、いま足しているもの。 */
export type Aim = number | "added" | null;
type Dice = (bound: number) => number;
/** 送った依頼の答え方: 通る・断る・通ったが、行く末が分からない。 */
export type Way = "passes" | "refused" | "lost";

const failed = (kind: "rejected" | "stale" | "outcome_unknown"): Outcome => ({
  ok: false,
  refusal: { kind, message: "" },
});

/** 並びの種類ごとに違うところ。 */
export interface LineKind<Item extends object> {
  /** はじめの並び。 */
  start: readonly Item[];
  song: (line: Item[]) => Project;
  bare: (item: Item) => Item;
  same: (a: Item, b: Item) => boolean;
  place: (item: Item) => number;
  /** 名札が、ものの中にもあるなら (ノートの ID)、その読み方と、付け方。 */
  mark?: { of: (item: Item) => number; put: (item: Item, name: number) => Item };
  /** ほかの誰かが、同じもののまま変えた姿。番号で指すものには無い: 変えたものは、別のもの。 */
  altered?: (item: Item, roll: Dice) => Item;
  /** アプリが受け取る並びか (並べ直したあと)。 */
  isWhole: (line: readonly Item[]) => boolean;
  /** 並びに Command を当てたあとと、指されたものの名札。足したものの名札は `name`。 */
  applied: (line: Line<Item>, request: Request, name: number) => { line: Line<Item>; hit: number | null } | null;
}

export type LineWorld<Item extends object> = ReturnType<typeof lineWorld<Item>>;

export function lineWorld<Item extends object>({
  start,
  song,
  bare: bareOf,
  same,
  place,
  mark,
  altered,
  isWhole,
  applied,
}: LineKind<Item>) {
  type Row = Line<Item>;
  const bare = (row: Row): Item[] => row.map((item) => bareOf(item));
  const sorted = (row: Row): Row => row.toSorted((a, b) => place(a) - place(b));
  const twinOf = (item: Item, name: number): Named<Item> => ({ ...(mark?.put(item, name) ?? bareOf(item)), name });
  const sameLine = (a: readonly Item[], b: readonly Item[]) =>
    a.length === b.length &&
    a.every((item, index) => {
      const other = b[index];
      return other !== undefined && same(item, other);
    });
  let names = 10;
  let added = 0;
  let line: Row = start.map((item, index) => twinOf(item, index + 1));
  let shown = view({ project: song(bare(line)) });
  let drawn = shown;
  const past: Row[] = [line];
  const lines = new Map<Project, Row>([[shown.project, line]]);
  const become = (to: Row) => {
    line = sorted(to);
    past.push(line);
    shown = { ...shown, project: song(bare(line)), revision: shown.revision + 1 };
    lines.set(shown.project, line);
  };
  const named = () => (names += 1);

  /** 最後に送った操作が通ったときの並び。ただし、動いた (足した) ものは、だれかの置いた別のもの。 */
  let ghost: Row | null = null;
  /** だれかが最後に消したもの。 */
  let gone: Item | null = null;
  /** いま作っている依頼が、押したときに選んでいたもの。 */
  let meant: Aim = null;
  /** そのまま送る Command (ノートを消す) の、押したときに選んでいたもの。 */
  const plain = new Map<unknown, Aim>();
  let answer: ((way: Way) => void) | null = null;
  let [asked, reached] = [0, 0];
  const astray: { hit: number; meant: Aim }[] = [];

  const perform = (request: Request, aim: Aim): Outcome => {
    const fresh = "expected_revision" in request && request.expected_revision === shown.revision;
    const name = named();
    const result = fresh ? applied(line, request, name) : null;
    if (result === null) return failed("stale");
    if (!isWhole(sorted(result.line))) return failed("rejected");
    if (result.hit === null) added = name;
    else {
      reached += 1;
      if (result.hit !== (aim === "added" ? added : aim)) astray.push({ hit: result.hit, meant: aim });
    }
    become(result.line);
    return { ok: true, view: shown };
  };
  const outbox = createOutbox({
    withClip: (base) => Promise.resolve(base),
    withLine: (base) => Promise.resolve(base),
    withLists: (base) => Promise.resolve(base),
    execute: (request) => {
      const own = request.op === "dispatch" ? plain.get(request.command) : undefined;
      const aim = own ?? meant;
      const next = applied(line, request, 0);
      const other = named();
      if (next !== null && next.line.length >= line.length)
        ghost = next.line.map((one) => (one.name === (next.hit ?? 0) ? twinOf(one, other) : one));
      return new Promise((resolve) => {
        answer = (way) => {
          answer = null;
          const outcome = way === "refused" ? failed("rejected") : perform(request, aim);
          resolve(way === "lost" && outcome.ok ? failed("outcome_unknown") : outcome);
        };
      });
    },
    after: () => () => {},
    waiting: () => {},
  });
  const editor = createEditor({ outbox, after: () => () => {}, now: () => 0, changed: () => {} });
  const aimed =
    (intent: Intent, aim: Aim): Intent =>
    (project) => {
      meant = aim;
      return intent(project);
    };
  /** 選んだもの `held` と同じ姿の、別のものがあるか。中身では見分けられない。 */
  const isTwin = (next: Row, held: Item | null): boolean => {
    if (held === null) return false;
    const own = line.find((one) => same(one, held));
    return next.some((one) => same(one, held) && one.name !== own?.name);
  };
  const hear = () => {
    drawn = shown;
    editor.heard(drawn);
  };

  return {
    drawn: (): View => drawn,
    same,
    /** 描いている並びの中の、同じ姿のものの名札。 */
    nameOf: (item: Item): number | null =>
      mark?.of(item) ?? lines.get(drawn.project)?.find((one) => same(one, item))?.name ?? null,
    /** `now` が、アプリの並びのとおりか。 */
    isDrawn: (now: readonly Item[]): boolean => sameLine(lines.get(drawn.project) ?? [], now),
    lastAdded: () => added,
    asked: () => asked,
    reached: () => reached,
    /** 押したときに選んでいなかったものに届いた Command。 */
    astray: () => astray,
    isBusy: () => outbox.pending().unanswered + outbox.pending().queued > 0,
    /** 画面の操作。`aim` は、押したときに選んでいたもの。 */
    run(action: Action, aim: Aim) {
      asked += 1;
      let told = action;
      if ("type" in action) plain.set(action, aim);
      if ("alone" in action && typeof action.alone === "function")
        told = { ...action, alone: aimed(action.alone, aim) };
      if ("steps" in action) told = { ...action, steps: aimed(action.steps, aim) };
      editor.run(drawn, told, (delivery) => {
        if (!delivery.sent) return;
        const { outcome } = delivery;
        // 断られ方によっては、読み直す。
        if (outcome.ok) drawn = outcome.view;
        else if (outcome.refusal.kind !== "rejected") drawn = shown;
      });
    },
    answer(way: Way) {
      answer?.(way);
    },
    /**
     * だれかが変えた: 1 つ消す・足す・入れ替える・画面が送った移動のとおりの姿にする・消したものと同じ姿で置き直す。中身では見分けの
     * つかない置き換え (前の姿とまるごと同じ並び、選んでいるもの `held` と同じ姿) は、しない。
     */
    change(roll: Dice, held: Item | null) {
      const before = past[roll(past.length)] ?? line;
      const used = before[roll(before.length)] ?? line[0];
      if (used === undefined) return;
      const chosen = line.findIndex((one) => held !== null && same(one, held));
      const at = chosen >= 0 && roll(2) === 0 ? chosen : roll(line.length);
      const own = line[at];
      const without = line.toSpliced(at, 1);
      const ways = [
        without,
        [...line, twinOf(used, named())],
        [...without, twinOf(used, named())],
        ghost ?? without,
        gone === null ? without : [...without, twinOf(gone, named())],
        ...(altered === undefined
          ? []
          : [0, 1].map(() => line.with(at, { ...altered(own ?? used, roll), name: own?.name ?? 0 }))),
      ];
      const next = ways[roll(ways.length)] ?? without;
      const to = sorted(next);
      const isBefore = past.some((one) => sameLine(one, to));
      if (!isWhole(to) || isTwin(to, held) || isBefore) return;
      if (to.length < line.length) gone = line[at] ?? null;
      become(to);
      hear();
    },
    /** だれかが、前の姿に戻した。 */
    undo(roll: Dice, held: Item | null) {
      const back = past[roll(past.length)] ?? line;
      if (isTwin(back, held)) return;
      become(back);
      hear();
    },
  };
}
