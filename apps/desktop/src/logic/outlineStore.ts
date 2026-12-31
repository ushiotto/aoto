// 波形の絵の置き場。絵は 1 枚で 11 KB ほどあり、表示 (`View`) には入らない。使う部品 (スロット、波形の欄) がいくつあっても、
// 同じ中身 (指紋) の絵は 1 枚だけを、1 度だけ尋ねる。React にも Tauri にも依存しない (尋ね方は引数で受け取る)。
import type { AssetId, Identity } from "../types";

/** 欲しい絵: 中身の指紋と、いまの文書でその中身を持つ音声ファイル。 */
export interface OutlineWish {
  sha256: string;
  asset: AssetId;
}

/** 絵: 波形でも、ウェーブテーブルの表でも、どの中身のものかを名乗る。 */
interface Drawn {
  content: Identity;
}

export interface OutlineStore<Outline extends Drawn> {
  /** 絵を欲しいと言う。まだ無ければ尋ねる。戻り値を呼ぶと、要らなくなったと言う。 */
  want: (wish: OutlineWish) => () => void;
  /** 中身 `sha256` の絵。まだ無ければ null。 */
  outline: (sha256: string) => Outline | null;
  /** 中身 `sha256` の絵が届いたら知らせる。ほかの中身の絵では、知らせない: 512 個のスロットが待っていても、描くのは 8 個だけのことが多い。 */
  subscribe: (sha256: string, changed: () => void) => () => void;
}

interface Entry<Outline> {
  /**
   * いま頼んでいる音声ファイルと、頼んでいる部品の数。同じ中身を、別の ID のファイルが持つことがある: 片方が消えても、残ったほうの
   * ID で尋ねられるように、ID ごとに数える。
   */
  users: Map<AssetId, number>;
  /** 尋ねて、絵をもらえなかった ID。また頼まれるまでは、尋ね直さない。 */
  tried: Set<AssetId>;
  outline: Outline | null;
}

/** 次に尋ねる ID。もう絵があるか、どの ID でも尋ね終えていれば undefined。 */
const untried = ({ users, tried, outline }: Entry<unknown>): AssetId | undefined =>
  outline === null ? Array.from(users.keys()).find((asset) => !tried.has(asset)) : undefined;

/**
 * 絵の置き場を作る。`ask` は、音声ファイル `asset` の絵をアプリに尋ねる (断られたら null)。
 *
 * - 尋ねるのは 1 つずつ: 64 本のトラックを開いた直後でも、ほかの依頼のあいだに割り込める。
 * - 答えは、頼んだ中身のものだけを採る。待つあいだに文書が替わると、同じ ID が別の音を指していることがある。
 * - 断られたら、同じ中身を持つ、ほかの ID で尋ねる。
 * - どの部品も使わなくなった絵は、捨てる。
 */
export function createOutlineStore<Outline extends Drawn>(
  ask: (asset: AssetId) => Promise<Outline | null>,
): OutlineStore<Outline> {
  const entries = new Map<string, Entry<Outline>>();
  const watchers = new Map<string, Set<() => void>>();
  let running = false;

  const pump = async () => {
    if (running) return;
    running = true;
    for (;;) {
      const [next] = Array.from(entries).flatMap(([sha256, entry]) => {
        const asset = untried(entry);
        return asset === undefined ? [] : [{ sha256, entry, asset }];
      });
      if (next === undefined) break;
      next.entry.tried.add(next.asset);
      // oxlint-disable-next-line no-await-in-loop -- 1 つずつ尋ねる
      const outline = await ask(next.asset).catch(() => null);
      if (outline?.content.sha256 === next.sha256) {
        next.entry.outline = outline;
        for (const changed of watchers.get(next.sha256) ?? []) changed();
      }
    }
    running = false;
  };

  return {
    want({ sha256, asset }) {
      const entry: Entry<Outline> = entries.get(sha256) ?? { users: new Map(), tried: new Set(), outline: null };
      entries.set(sha256, entry);
      entry.users.set(asset, (entry.users.get(asset) ?? 0) + 1);
      // 尋ねている最中の頼みは、その答えが採れなかったときだけ、尋ね直す。
      entry.tried.delete(asset);
      void pump();
      let done = false;
      return () => {
        if (done) return;
        done = true;
        const left = (entry.users.get(asset) ?? 0) - 1;
        if (left > 0) entry.users.set(asset, left);
        else entry.users.delete(asset);
        // 同じ絵を使う部品が入れ替わるとき (描き直し) に、捨てて尋ね直さないように、少し待つ。
        queueMicrotask(() => {
          if (entry.users.size === 0 && entries.get(sha256) === entry) entries.delete(sha256);
        });
      };
    },
    outline: (sha256) => entries.get(sha256)?.outline ?? null,
    subscribe(sha256, changed) {
      const own = watchers.get(sha256) ?? new Set();
      watchers.set(sha256, own.add(changed));
      return () => {
        own.delete(changed);
        if (own.size === 0 && watchers.get(sha256) === own) watchers.delete(sha256);
      };
    },
  };
}
