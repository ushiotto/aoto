import { useEffect, useState } from "react";
import { createFoundOutline, type FoundTempo, type FoundWave } from "../logic/foundOutline";
import type { SoundEntry } from "../types";
import type { SoundActions } from "./useSounds";

const ASKING = { state: "asking" } as const;

interface Of<T> {
  path: string;
  seen: string;
  told: T;
}

/** 見つけた音の波形の絵と、テンポ。音が替わったら読み直し、null になるか欄を閉じたら、頼みをやめる。返すのは、いつも `sound` のもの。 */
export function useFoundOutline(
  sound: SoundEntry | null,
  jobs: SoundActions["jobs"],
): { wave: FoundWave; tempo: FoundTempo; again: () => void } {
  const [wave, setWave] = useState<Of<FoundWave> | null>(null);
  const [tempo, setTempo] = useState<Of<FoundTempo> | null>(null);
  const [outline] = useState(() =>
    createFoundOutline({
      ...jobs,
      changed: (told, { path, seen }) => {
        setWave({ told, path, seen });
      },
      heard: (told, { path, seen }) => {
        setTempo({ told, path, seen });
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
  const its = <T>(read: Of<T> | null) => (read?.path === path && read?.seen === seen ? read?.told : undefined);
  return { wave: its(wave) ?? ASKING, tempo: its(tempo) ?? ASKING, again: outline.again };
}
