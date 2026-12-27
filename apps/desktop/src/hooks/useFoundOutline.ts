import { useEffect, useState } from "react";
import { createFoundOutline, type FoundWave } from "../logic/foundOutline";
import type { SoundEntry } from "../types";
import type { SoundActions } from "./useSounds";

const ASKING: FoundWave = { state: "asking" };

/** 見つけた音の波形の絵。音が替わったら読み直し、null になるか欄を閉じたら、頼みをやめる。返すのは、いつも `sound` のもの。 */
export function useFoundOutline(
  sound: SoundEntry | null,
  jobs: SoundActions["jobs"],
): { wave: FoundWave; again: () => void } {
  const [read, setRead] = useState<{ wave: FoundWave; path: string; seen: string } | null>(null);
  const [outline] = useState(() =>
    createFoundOutline({
      ...jobs,
      changed: (wave, { path, seen }) => {
        setRead({ wave, path, seen });
      },
    }),
  );
  const path = sound?.path;
  const seen = sound?.seen;
  useEffect(() => {
    outline.want(path === undefined || seen === undefined ? null : { path, seen });
  }, [outline, path, seen]);
  useEffect(
    () => () => {
      outline.want(null);
    },
    [outline],
  );
  return { wave: read !== null && read.path === path && read.seen === seen ? read.wave : ASKING, again: outline.again };
}
