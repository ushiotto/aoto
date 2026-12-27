// 拡大した波形の絵の置き場。全体の絵 (src/logic/outlineStore.ts) とは別に、見ている範囲の細かい絵だけを持つ。
// React にも Tauri にも依存しない (尋ね方は引数で受け取る)。
import type { AssetId, OutlinePart, SampleOutline } from "../types";
import { grainOf, type WaveWindow } from "./waveWindow";

/** 欲しい絵: どの音の、どこか。 */
export interface PartWish {
  sha256: string;
  asset: AssetId;
  part: OutlinePart;
}

export interface PartStore {
  /** この範囲の絵を欲しいと言う。前に言ったものは、もう尋ねない。戻り値を呼ぶと、要らなくなったと言う。 */
  want: (wish: PartWish) => () => void;
  /** 音 `sha256` の、いま持っている絵。中身が変わるまで、同じ配列を返す。 */
  parts: (sha256: string) => readonly SampleOutline[];
  subscribe: (changed: () => void) => () => void;
}

/** 持っておく枚数。同じところを行き来しても、尋ね直さない。 */
const KEPT = 8;
const NO_PARTS: readonly SampleOutline[] = [];

const answers = ({ span }: SampleOutline, { start, end }: OutlinePart): boolean =>
  span.start === start && span.end === end;

/**
 * 絵の置き場を作る。`ask` は、音声ファイルのその範囲の絵をアプリに尋ねる (断られたら null)。
 *
 * - 尋ねるのは 1 つずつで、待っているあいだに頼まれたものは、いちばん新しい 1 つだけを尋ねる。
 * - 答えは、頼んだ中身のものだけを採る。待つあいだに文書が替わると、同じ ID が別の音を指していることがある。
 * - 持つのは、いま見ている音 1 つのものだけ。
 */
export function createPartStore(ask: (wish: PartWish) => Promise<SampleOutline | null>): PartStore {
  const watchers = new Set<() => void>();
  let kept: { sha256: string; parts: readonly SampleOutline[] } = { sha256: "", parts: NO_PARTS };
  let wish: PartWish | null = null;
  let running = false;

  const partsOf = (sha256: string) => (kept.sha256 === sha256 ? kept.parts : NO_PARTS);
  const pump = async () => {
    if (running) return;
    running = true;
    while (wish !== null) {
      const now: PartWish = wish;
      wish = null;
      if (partsOf(now.sha256).some((outline) => answers(outline, now.part))) continue;
      // oxlint-disable-next-line no-await-in-loop -- 1 つずつ尋ねる
      const outline = await ask(now).catch(() => null);
      if (outline?.content.sha256 !== now.sha256) continue;
      kept = { sha256: now.sha256, parts: [...partsOf(now.sha256), outline].slice(-KEPT) };
      for (const changed of watchers) changed();
    }
    running = false;
  };

  return {
    want(next) {
      wish = next;
      void pump();
      return () => {
        if (wish === next) wish = null;
      };
    },
    parts: partsOf,
    subscribe(changed) {
      watchers.add(changed);
      return () => {
        watchers.delete(changed);
      };
    },
  };
}

/** 見ている範囲をすべて含む絵のうち、いちばん細かいもの。無ければ null。 */
export const finestOf = (parts: readonly SampleOutline[], { start, end }: WaveWindow): SampleOutline | null =>
  parts.filter(({ span }) => span.start <= start && span.end >= end).toSorted((a, b) => grainOf(a) - grainOf(b))[0] ??
  null;
