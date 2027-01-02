// 線が動かしている値の知らせ (`MovingChange`) から、部品の名前ごとの、いま鳴っている値を引く表を作る。数えるのはアプリ (Rust の `Moment::moving`) で、ここでは数えない。
import type { DocumentId, MovingChange, ParamValue } from "../types";
import { nameOf } from "./driven";

/** 手元の並びと、その値。並びは、文書と番号で見分ける。 */
export interface Moved {
  document: DocumentId;
  list: number;
  /** 並びのとおりの、部品の名前 (`data-map` と同じ書き方)。 */
  names: readonly string[];
  values: ReadonlyMap<string, ParamValue>;
}

const valuesOf = (names: readonly string[], values: MovingChange["values"]): Moved["values"] =>
  new Map(
    names.flatMap((name, place) => {
      const value = values[place] ?? null;
      return value === null ? [] : [[name, value] as const];
    }),
  );

/** 知らせを受け取ったあとの手元。並びのない知らせは、手元の並びのものだけを受け取り、ほかの並びのもの (遅れて届いたもの) は捨てる。 */
export function received(before: Moved | null, change: MovingChange): Moved | null {
  const { document, list, targets, values } = change;
  if (targets !== undefined) {
    const names = targets.map(({ track, target }) => nameOf(track, target));
    return { document, list, names, values: valuesOf(names, values) };
  }
  if (before?.document !== document || before.list !== list) return before;
  return { ...before, values: valuesOf(before.names, values) };
}

/** 文書 `document` の部品 `name` の、いま鳴っている値。線が動かしていなければ null。別の文書の値は、同じ名前でも使わない。 */
export const movedValue = (moved: Moved | null, document: DocumentId, name: string): ParamValue | null =>
  moved?.document === document ? (moved.values.get(name) ?? null) : null;
