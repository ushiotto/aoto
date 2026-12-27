import { useEffect } from "react";
import type { FoundTarget } from "../logic/foundImport";
import { plain } from "../logic/plainText";
import { slotAttribute, type Slot } from "../logic/slots";
import type { SoundEntry, View } from "../types";
import type { AssetActions } from "./useAssets";
import { useBound } from "./useBound";

/** 最後に頼んだ、見つけた音の取り込み。どの文書の、どの中身の音のことか。 */
export interface FoundImport {
  document: string;
  sound: Pick<SoundEntry, "path" | "seen">;
  /** まだ終わっていない。 */
  busy: boolean;
  text: string;
  /** ポインターを重ねると出る、すべて。 */
  full: string;
  bad: boolean;
  /** 入ったスロット。スロットでなければ null。 */
  at: Slot | null;
}

export interface FoundImports {
  last: FoundImport | null;
  /** 音を取り込む。取り込んでよいかは、頼むほうが決めてある (`whyNotImport`)。 */
  start: (seen: View, sound: SoundEntry, target: FoundTarget) => void;
}

/**
 * 見つけた音を取り込むことと、その結果。持つのは、欄ではなくここ: 欄を閉じて開き直しても、進んでいるものと結果を忘れない。
 * 文書が替わったら、終わりを待たずに捨てる (アプリも、そこでやめる)。
 */
export function useFoundImport(importFound: AssetActions["importFound"], document: string | null): FoundImports {
  const [last, setLast] = useBound<FoundImport>((held) => (held.document === document ? held : null));
  // 入ったスロットが見えていなければ、そこまで送る。フォーカスは動かさない: 続けて、次の音を選べる。
  const at = last?.at ?? null;
  useEffect(() => {
    if (at === null) return;
    const name = slotAttribute(at)["data-slot"];
    globalThis.document.querySelector(`[data-slot="${name}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [at]);
  const run = async (seen: View, { path, seen: mark }: SoundEntry, { label, into }: FoundTarget) => {
    const text = "取り込んでいます…";
    const begun = {
      document: seen.document,
      sound: { path, seen: mark },
      busy: true,
      text,
      full: text,
      bad: false,
      at: null,
    };
    setLast(begun);
    const result = await importFound(seen, begun.sound, into);
    const done = into === undefined ? "取り込みました" : plain(`取り込みました: ${label}`);
    const end: FoundImport =
      "why" in result
        ? { ...begun, busy: false, text: plain(result.why.text), full: plain(result.why.full), bad: true }
        : { ...begun, busy: false, text: done, full: done, at: result.at };
    setLast((now) => (now === begun ? end : now));
  };
  return {
    last,
    start: (seen, sound, target) => {
      void run(seen, sound, target);
    },
  };
}
