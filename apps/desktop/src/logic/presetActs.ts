// プリセットの操作を、押した順に 1 つずつ進める。React にも Tauri にも依存しない。
//
// アプリの仕事は 1 度に 1 つなので、前のものが終わるのを待ってから送る: 続けて押したプリセットは、断られずに、押した順に当たる
// (Undo も 1 つずつ)。待っているあいだに自分が当てて変わった分は、続けて押した人が当てにしているとおりなので、覚えておく。
import type { View } from "../types";
import type { Line } from "./line";
import { attempt, type Attempt, type Attempting } from "./presetAttempt";
import type { NewsPlace, PresetResult } from "./presetNews";
import { doneTexts } from "./presetSteps";
import {
  chainChanged,
  followed,
  heirsIn,
  NO_TRAIL,
  passageOf,
  type Heirs,
  type Passage,
  type PresetAim,
  type Trail,
} from "./presetTrail";
import type { DocumentRequest } from "./request";

/** 操作 1 つ。 */
export interface PresetAct {
  /** 押したときに見ていた表示。 */
  seen: View;
  /** 結果を出す欄。 */
  at: NewsPlace;
  /** 当てる先・保存するもの。押したときに見ていたまま (か、そのあと自分が当てたとおり) のときだけ、送る。 */
  aim?: PresetAim;
  /** プリセットを当てるか (チェーンが替わる)。 */
  loads?: boolean;
  /** 送る直前の状態 `now` から依頼を作るか、送らない理由を言う。 */
  build: (now: View, heirs: Heirs) => DocumentRequest | string;
}

interface Deps extends Attempting {
  line: Pick<Line, "act">;
  tell: (at: NewsPlace, result: Omit<PresetResult, "id">, continued: boolean) => void;
  /** 当てて入れ替わったデバイスの行き先が変わった。 */
  moved: (trail: Trail) => void;
}

/** 終わっていない操作 1 つが、待っているあいだに起きたこと。 */
interface Waiting {
  /** 自分が当てて、チェーンが替わったこと (古い順)。 */
  passages: Passage[];
  /** 前の操作の結果が出た。 */
  continued: boolean;
}

const resultOf = (done: Attempt): Omit<PresetResult, "id"> | null => {
  if (done.fate !== "done") return { bad: true, texts: [done.why] };
  const did = done.view.presets?.done;
  return did === undefined ? null : { bad: false, texts: doneTexts(did, done.now.revision !== done.view.revision) };
};

/** 操作を並べる関数。`over` は、終わったら呼ぶ (`null` なら、途中で失敗した)。 */
export function createPresetActs(deps: Deps): (act: PresetAct, over: (done: Attempt | null) => void) => void {
  let trail = NO_TRAIL;
  /** 終わっていない操作。無ければ、覚えておくチェーンもない。 */
  const unfinished = new Set<Waiting>();

  const settle = (mine: Waiting, { at, aim, loads }: PresetAct, done: Attempt) => {
    const result = resultOf(done);
    if (result !== null) deps.tell(at, result, mine.continued);
    for (const other of unfinished) other.continued = true;
    if (done.fate !== "done" || aim === undefined || loads !== true) return;
    for (const { passages } of unfinished) passages.push(passageOf(aim, done));
    trail = followed(trail, aim, done);
    deps.moved(trail);
  };

  return (act, over) => {
    const { seen, aim, build, at } = act;
    const mine: Waiting = { passages: [], continued: false };
    unfinished.add(mine);
    const checked = (now: View): DocumentRequest | string => {
      const heirs = heirsIn(trail, now.document);
      const request = build(now, heirs);
      if (typeof request === "string" || aim === undefined) return request;
      return chainChanged(aim, { seen, now }, mine.passages, heirs) ?? request;
    };
    deps.line.act(
      async () => {
        const done = await attempt(deps, seen, checked);
        unfinished.delete(mine);
        settle(mine, act, done);
        over(done);
        return done.fate;
      },
      (error) => {
        unfinished.delete(mine);
        deps.tell(at, { bad: true, texts: [String(error)] }, mine.continued);
        over(null);
      },
    );
  };
}
