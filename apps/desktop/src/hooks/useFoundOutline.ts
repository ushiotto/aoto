import { useEffect, useState } from "react";
import { createFoundOutline, type FoundWave } from "../logic/foundOutline";
import type { SoundEntry } from "../types";
import type { SoundActions } from "./useSounds";

/** 見つけた音の波形の絵。音が替わったら読み直し、消えたら (欄を閉じた、別のものを選んだ) 頼みをやめる。 */
export function useFoundOutline(
  { path, seen }: SoundEntry,
  jobs: SoundActions["jobs"],
): { wave: FoundWave; again: () => void } {
  const [wave, setWave] = useState<FoundWave>({ state: "asking" });
  const [outline] = useState(() => createFoundOutline({ ...jobs, changed: setWave }));
  useEffect(() => {
    outline.want({ path, seen });
  }, [outline, path, seen]);
  useEffect(
    () => () => {
      outline.want(null);
    },
    [outline],
  );
  return { wave, again: outline.again };
}
