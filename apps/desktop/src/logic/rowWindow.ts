// 長い一覧 (プリセット 2,000 個) の、見えているところだけを描くための計算。React にも DOM にも依存しない。

/** 見えている範囲の上下に、余分に描く行の数。Tab で次の行へ移れるように、見えていない行もいくつか置いておく。 */
const SPARE = 4;

/** 描く行 (`from` から `to` の手前まで) と、その前後の、描かない行の高さの合計。 */
export interface RowWindow {
  from: number;
  to: number;
  before: number;
  after: number;
}

/** 上から `top` だけ送った、高さ `room` の枠に見える行。どの行も高さ `height` で、`count` 行ある。行の数によらず、すぐ決まる。 */
export function evenWindow(count: number, height: number, top: number, room: number): RowWindow {
  const start = Math.max(0, Math.min(top, count * height - room));
  const from = Math.max(0, Math.floor(start / height) - SPARE);
  const to = Math.min(count, Math.ceil((start + room) / height) + SPARE);
  return { from, to, before: from * height, after: (count - to) * height };
}

/** 上から `top` だけ送った、高さ `room` の枠に見える行。`heights` は、行ごとの高さ。 */
export function windowOf(heights: readonly number[], top: number, room: number): RowWindow {
  const ends: number[] = [];
  let total = 0;
  for (const height of heights) {
    total += height;
    ends.push(total);
  }
  // 絞って短くなった一覧では、送った先がもう無いことがある。
  const start = Math.max(0, Math.min(top, total - room));
  const first = ends.findIndex((end) => end > start);
  if (first === -1) return { from: 0, to: 0, before: 0, after: 0 };
  const last = ends.findIndex((end) => end >= start + room);
  const from = Math.max(0, first - SPARE);
  const to = Math.min(heights.length, (last === -1 ? heights.length : last + 1) + SPARE);
  return { from, to, before: ends[from - 1] ?? 0, after: total - (ends[to - 1] ?? 0) };
}
