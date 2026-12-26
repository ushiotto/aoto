import { useEffect, useState } from "react";
import { execute } from "../api";
import { stateOf } from "../logic/sampleState";
import type { Asset, SampleOutline, View } from "../types";

/** 読み終えた絵と、どの文書のものか。 */
interface Drawn {
  document: string;
  outline: SampleOutline;
}

/**
 * 音 `asset` の波形の絵。読み込みが済んだ (`ready`) ときと、中身が替わったときに 1 度だけ尋ねる。まだ無い・読み直している
 * あいだは null: 前の中身の絵を、新しい音のものとして見せない。
 */
export function useOutline(view: View, asset: Asset): SampleOutline | null {
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const { document } = view;
  const { id } = asset;
  const { sha256 } = asset.source.content;
  const ready = stateOf(view, id)?.state === "ready";
  useEffect(() => {
    let current = ready;
    const ask = async () => {
      const outcome = await execute({ op: "sample_outline", asset: { id } });
      const outline = outcome.ok && outcome.view.document === document ? outcome.view.sample_outline : undefined;
      // 断られたら (読み込みが取り消された)、次に `ready` になったときに尋ね直す。
      if (current && outline?.content.sha256 === sha256) setDrawn({ document, outline });
    };
    if (ready) void ask();
    return () => {
      current = false;
    };
  }, [ready, document, id, sha256]);
  if (!ready || drawn === null || drawn.document !== document) return null;
  const { outline } = drawn;
  return outline.asset === id && outline.content.sha256 === sha256 ? outline : null;
}
