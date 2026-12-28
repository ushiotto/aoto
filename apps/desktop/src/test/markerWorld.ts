// マーカーの取り違えの性質テスト (src/test/markerWalk.test.tsx) の、アプリ役と CLI 役。マーカーに、画面の知らない名札を付けておく。
import type { Action, Intent } from "../logic/action";
import { createEditor } from "../logic/editor";
import { sameMarker, sameMarkers } from "../logic/markerTrail";
import { createOutbox } from "../logic/outbox";
import { markerMap } from "../logic/warp";
import type { Outcome } from "../logic/refusal";
import type { Project, Request, View, WarpMarker } from "../types";
import { view } from "./fixtures";
import { MARKERS, warpSong } from "./warpFixtures";

interface Named extends WarpMarker {
  name: number;
}
type Line = readonly Named[];
/** 選んでいるもの: 名札か、いま足しているもの。 */
export type Aim = number | "added" | null;
type Dice = (bound: number) => number;
/** 送った依頼の答え方: 通る・断る・通ったが、行く末が分からない。 */
export type Way = "passes" | "refused" | "lost";

const bare = (line: Line): WarpMarker[] => line.map(({ frame, beat }) => ({ frame, beat }));
const sorted = (line: Line): Line => line.toSorted((a, b) => a.frame - b.frame);
/** アプリが受け取る並びか: 2 つから、フレームも拍も増える順。 */
const isLine = (line: Line): boolean =>
  line.length >= 2 &&
  line.every(({ frame, beat }, index) => {
    const before = line[index - 1];
    return before === undefined || (frame > before.frame && beat > before.beat);
  });
const failed = (kind: "rejected" | "stale" | "outcome_unknown"): Outcome => ({
  ok: false,
  refusal: { kind, message: "" },
});

const twinOf = ({ frame, beat }: WarpMarker, name: number): Named => ({ frame, beat, name });

/** 並びに Command を当てたあとと、指されたマーカーの名札。 */
function applied(line: Line, request: Request, name: number): { line: Line; hit: number | null } | null {
  if (request.op !== "dispatch") return null;
  const { command } = request;
  if (command.type === "warp_marker_add") {
    const { frame } = command;
    return { line: [...line, { frame, beat: markerMap(line)?.beatAt(frame) ?? 0, name }], hit: null };
  }
  if (command.type !== "warp_marker_move" && command.type !== "warp_marker_remove") return null;
  const own = line[command.marker - 1];
  if (own === undefined) return null;
  if (command.type === "warp_marker_remove") return { line: line.filter((one) => one !== own), hit: own.name };
  const { frame, beat } = command;
  return { line: line.with(command.marker - 1, { frame, beat, name: own.name }), hit: own.name };
}

export type MarkerWorld = ReturnType<typeof markerWorld>;

export function markerWorld() {
  let names = 10;
  let added = 0;
  let line: Line = MARKERS.map((marker, index) => twinOf(marker, index + 1));
  let shown = view({ project: warpSong(bare(line)) });
  let drawn = shown;
  const past: Line[] = [line];
  const lines = new Map<Project, Line>([[shown.project, line]]);
  const become = (to: Line) => {
    line = sorted(to);
    past.push(line);
    shown = { ...shown, project: warpSong(bare(line)), revision: shown.revision + 1 };
    lines.set(shown.project, line);
  };
  const named = () => (names += 1);

  /** 最後に送った操作が通ったときの並び。ただし、動いた (足した) ものは、だれかの置いた別のマーカー。 */
  let ghost: Line | null = null;
  /** だれかが最後に消したもの。 */
  let gone: WarpMarker | null = null;
  /** いま作っている依頼が、押したときに選んでいたもの。 */
  let meant: Aim = null;
  let answer: ((way: Way) => void) | null = null;
  let [asked, reached] = [0, 0];
  const astray: { hit: number; meant: Aim }[] = [];

  const perform = (request: Request, aim: Aim): Outcome => {
    const fresh = "expected_revision" in request && request.expected_revision === shown.revision;
    const name = named();
    const result = fresh ? applied(line, request, name) : null;
    if (result === null) return failed("stale");
    if (!isLine(sorted(result.line))) return failed("rejected");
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
    execute: (request) => {
      const aim = meant;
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
  /** 選んだもの `held` と同じ姿の、別のマーカーがあるか。中身では見分けられない。 */
  const isTwin = (next: Line, held: WarpMarker | null): boolean => {
    if (held === null) return false;
    const own = line.find((one) => sameMarker(one, held));
    return next.some((one) => sameMarker(one, held) && one.name !== own?.name);
  };
  const hear = () => {
    drawn = shown;
    editor.heard(drawn);
  };

  return {
    drawn: (): View => drawn,
    drawnMarkers: (): Line => lines.get(drawn.project) ?? [],
    nameAt: (index: number): number | null => lines.get(drawn.project)?.[index]?.name ?? null,
    lastAdded: () => added,
    asked: () => asked,
    reached: () => reached,
    /** 押したときに選んでいなかったマーカーに届いた Command。 */
    astray: () => astray,
    isBusy: () => outbox.pending().unanswered + outbox.pending().queued > 0,
    /** 画面の操作。`aim` は、押したときに選んでいたもの。 */
    run(action: Action, aim: Aim) {
      asked += 1;
      let told = action;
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
    change(roll: Dice, held: WarpMarker | null) {
      const before = past[roll(past.length)] ?? line;
      const used = before[roll(before.length)] ?? line[0] ?? { frame: 0, beat: 0 };
      const own = line.findIndex((one) => held !== null && sameMarker(one, held));
      const at = own >= 0 && roll(2) === 0 ? own : roll(line.length);
      const without = line.toSpliced(at, 1);
      const ways = [
        without,
        [...line, twinOf(used, named())],
        [...without, twinOf(used, named())],
        ghost ?? without,
        gone === null ? without : [...without, twinOf(gone, named())],
      ];
      const next = ways[roll(ways.length)] ?? without;
      const to = sorted(next);
      const same = past.some((one) => sameMarkers(bare(one), bare(to)));
      if (!isLine(to) || isTwin(to, held) || same) return;
      if (to.length < line.length) gone = line[at] ?? null;
      become(to);
      hear();
    },
    /** だれかが、前の姿に戻した。 */
    undo(roll: Dice, held: WarpMarker | null) {
      const back = past[roll(past.length)] ?? line;
      if (isTwin(back, held)) return;
      become(back);
      hear();
    },
  };
}
