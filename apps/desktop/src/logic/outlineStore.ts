// 波形の絵の置き場。絵は 1 枚で 11 KB ほどあり、表示 (`View`) には入らない。使う部品 (スロット、波形の欄) がいくつあっても、
// 同じ中身 (指紋) の絵は 1 枚だけを、1 度だけ尋ねる。React にも Tauri にも依存しない (尋ね方は引数で受け取る)。
import type { AssetId, SampleOutline } from "../types";

/** 欲しい絵: 中身の指紋と、いまの文書でその中身を持つ音声ファイル。 */
export interface OutlineWish {
  sha256: string;
  asset: AssetId;
}

export interface OutlineStore {
  /** 絵を欲しいと言う。まだ無ければ尋ねる。戻り値を呼ぶと、要らなくなったと言う。 */
  want: (wish: OutlineWish) => () => void;
  /** 中身 `sha256` の絵。まだ無ければ null。 */
  outline: (sha256: string) => SampleOutline | null;
  subscribe: (changed: () => void) => () => void;
}

interface Entry {
  /** いちばん新しい頼まれ方。ID は文書の中のものなので、答えが違っていたら、これで尋ね直す。 */
  wish: OutlineWish;
  users: number;
  outline: SampleOutline | null;
  /** 最後に尋ねたあとに、また頼まれたか。 */
  due: boolean;
}

/**
 * 絵の置き場を作る。`ask` は、音声ファイル `asset` の絵をアプリに尋ねる (断られたら null)。
 *
 * - 尋ねるのは 1 つずつ: 64 本のトラックを開いた直後でも、ほかの依頼のあいだに割り込める。
 * - 答えは、頼んだ中身のものだけを採る。待つあいだに文書が替わると、同じ ID が別の音を指していることがある。
 * - どの部品も使わなくなった絵は、捨てる。
 */
export function createOutlineStore(ask: (asset: AssetId) => Promise<SampleOutline | null>): OutlineStore {
  const entries = new Map<string, Entry>();
  const watchers = new Set<() => void>();
  let running = false;

  const pump = async () => {
    if (running) return;
    running = true;
    for (;;) {
      const entry = Array.from(entries.values()).find(({ due }) => due);
      if (entry === undefined) break;
      const asked = entry.wish;
      entry.due = false;
      // oxlint-disable-next-line no-await-in-loop -- 1 つずつ尋ねる
      const outline = await ask(asked.asset).catch(() => null);
      if (outline?.content.sha256 === asked.sha256) {
        entry.outline = outline;
        entry.due = false;
        for (const changed of watchers) changed();
      }
    }
    running = false;
  };

  return {
    want(wish) {
      const entry = entries.get(wish.sha256) ?? { wish, users: 0, outline: null, due: false };
      entries.set(wish.sha256, entry);
      entry.wish = wish;
      entry.users += 1;
      // 尋ねている最中の頼みは、その答えが採れなかったときだけ、尋ね直す。
      entry.due = entry.outline === null;
      void pump();
      let done = false;
      return () => {
        if (done) return;
        done = true;
        entry.users -= 1;
        // 同じ絵を使う部品が入れ替わるとき (描き直し) に、捨てて尋ね直さないように、少し待つ。
        queueMicrotask(() => {
          if (entry.users === 0 && entries.get(wish.sha256) === entry) {
            entry.due = false;
            entries.delete(wish.sha256);
          }
        });
      };
    },
    outline: (sha256) => entries.get(sha256)?.outline ?? null,
    subscribe(changed) {
      watchers.add(changed);
      return () => {
        watchers.delete(changed);
      };
    },
  };
}
