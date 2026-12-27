import { useEffect, useState } from "react";
import type { FoundTarget } from "../logic/foundImport";
import { plain } from "../logic/plainText";
import { slotAttribute, type Slot } from "../logic/slots";
import type { SoundEntry, View } from "../types";
import type { AssetActions } from "./useAssets";
import { useBound } from "./useBound";

/** 取り込みのいまと、結果。 */
interface Told {
  path: string;
  text: string;
  /** ポインターを重ねると出る、すべて。 */
  full: string;
  bad: boolean;
}

export interface FoundImport {
  told: Pick<Told, "text" | "full" | "bad"> | null;
  /** 音を取り込む。取り込んでいるあいだに押しても、2 つめは始めない。 */
  start: (sound: SoundEntry, target: FoundTarget) => void;
}

/** 見つけた音を取り込むことと、その結果の言葉。別の音を選んだら、結果は消える (文書が替われば、画面ごと作り直される)。 */
export function useFoundImport(assets: AssetActions, view: View, path: string | null): FoundImport {
  const [busy, setBusy] = useState(false);
  const [told, tell] = useBound<Told>((held) => (held.path === path ? held : null));
  // 入ったスロットが見えていなければ、そこまで送る。フォーカスは動かさない: 続けて、次の音を選べる。
  const [landed, land] = useState<Slot | null>(null);
  useEffect(() => {
    if (landed === null) return;
    const name = slotAttribute(landed)["data-slot"];
    document.querySelector(`[data-slot="${name}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [landed]);
  const run = async (sound: SoundEntry, { label, into }: FoundTarget) => {
    const say = (text: string, full = text, bad = false) => {
      tell({ path: sound.path, text: plain(text), full: plain(full), bad });
    };
    setBusy(true);
    say("取り込んでいます…");
    const result = await assets.importFound(view, sound, into);
    setBusy(false);
    if ("why" in result) {
      say(result.why.text, result.why.full, true);
      return;
    }
    say(into === undefined ? "取り込みました" : `取り込みました: ${label}`);
    land(result.at);
  };
  return {
    told,
    start: (sound, target) => {
      if (!busy) void run(sound, target);
    },
  };
}
