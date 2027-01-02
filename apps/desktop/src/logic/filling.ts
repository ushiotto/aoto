// 送る依頼の元にする表示に、押したときに見ていた中身 (開いているクリップと、開いている曲の時間の線の点) を足す。前の答えには、付いていないことが
// ある。React にも Tauri にも時計にも依存しない。
import type { View } from "../types";
import { contentIn, lacks, withContent, type Content } from "./clipContent";
import { filled, type Courier } from "./courier";
import { lacksLists } from "./toldLists";
import { lacksLine, lineIn, placeOf, withLine, type LineContent } from "./lineContent";

/** 見ていた中身 1 つ。 */
export interface SeenPart {
  lacksIn: (base: View) => boolean;
  /** `base` のときの中身と同じなら、入れる。 */
  into: (base: View) => View;
  read: (courier: Courier, base: View) => Promise<View | null>;
}

const clipPart = (seen: Content): SeenPart => ({
  // 並びが無いと、クリップが「もう無い」のか分からない。
  lacksIn: (base) => lacksLists(base.project) || lacks(base, seen.clip.id),
  into: (base) => withContent(base, seen),
  async read(courier, base) {
    const listed = await courier.withLists(base);
    const full = listed && withContent(listed, seen);
    return full && lacks(full, seen.clip.id) ? courier.withClip(full, seen.clip.id) : full;
  },
});
const linePart = (seen: LineContent): SeenPart => ({
  lacksIn: (base) => lacksLine(base, placeOf(seen.detail)),
  into: (base) => withLine(base, seen),
  read: (courier, base) => courier.withLine(base, placeOf(seen.detail)),
});

/** 表示 `view` に見えている中身のすべて。 */
export function partsSeen(view: View): readonly SeenPart[] {
  const [clip, line] = [contentIn(view), lineIn(view)];
  return [...(clip ? [clipPart(clip)] : []), ...(line ? [linePart(line)] : [])];
}

/** 中身を足す先。 */
interface Filling {
  chain: { base: View } | null;
  seen: readonly SeenPart[];
  /** `seen` のどれかの、いまの中身を読めなかった。中身の要らない操作 (Undo など) は、そのまま送れる。 */
  unread?: true;
}

/** 足りない中身を足す。あいだに変わっていなければ、見ていたものがいまの中身。変わっていれば読む。待つことがなければ null。 */
export function fillFor(courier: Courier, entry: Filling): Promise<void> | null {
  const { chain: own } = entry;
  if (own === null) return null;
  const missing = entry.seen.filter((part) => {
    if (!part.lacksIn(own.base)) return false;
    own.base = part.into(own.base);
    return part.lacksIn(own.base);
  });
  if (missing.length === 0) return null;
  entry.seen = [];
  return (async () => {
    for (const part of missing) {
      // oxlint-disable-next-line no-await-in-loop -- 読んだものを、次の読みの元にする
      const base = await filled(courier, () => part.read(courier, own.base));
      if (base === null) entry.unread = true;
      else own.base = base;
    }
  })();
}
