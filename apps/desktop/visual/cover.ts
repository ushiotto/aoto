// 組み合わせの多いものから、少しだけを選ぶ: どの `ways` 個の軸の、どの値の組も、選んだもののどれかに入る。

type State = readonly string[];

/** 選ぶ候補。`most` は、まだ入っていない組を、多くていくつ持つか。 */
interface Candidate {
  state: State;
  groups: readonly string[];
  most: number;
}

/** `state` に入っている、`ways` 個の軸の値の組。 */
function groupsOf(state: State, ways: number): string[] {
  const grow = (from: number, taken: readonly string[]): string[] =>
    taken.length === ways
      ? [taken.join("|")]
      : state.slice(from).flatMap((value, at) => grow(from + at + 1, [...taken, `${String(from + at)}=${value}`]));
  return grow(0, []);
}

/**
 * 軸ごとの値 `axes` の組み合わせのうち、あり得る (`isPossible`) ものから選ぶ。あり得る組は、どれも 1 度は入る。同じ入力には、いつも同じものを選ぶ
 * (テストの名前になるので)。
 */
export function cover(
  axes: readonly (readonly string[])[],
  isPossible: (state: State) => boolean,
  ways: number,
): State[] {
  const all: Candidate[] = axes
    .reduce<State[]>((states, axis) => states.flatMap((state) => axis.map((value) => [...state, value])), [[]])
    .filter((state) => isPossible(state))
    .map((state) => ({ state, groups: groupsOf(state, ways), most: Number.POSITIVE_INFINITY }));
  const left = new Set(all.flatMap(({ groups }) => groups));
  const chosen: State[] = [];
  while (left.size > 0) {
    let best: Candidate = { state: [], groups: [], most: 0 };
    for (const one of all) {
      // まだ入っていない組は減るだけなので、前に数えた数で足りなければ、数え直さない。
      if (one.most <= best.most) continue;
      one.most = one.groups.reduce((count, group) => count + (left.has(group) ? 1 : 0), 0);
      if (one.most > best.most) best = one;
    }
    chosen.push(best.state);
    for (const group of best.groups) left.delete(group);
  }
  return chosen;
}
