import { useEffect } from "react";
import { useKeyTarget } from "./useKeyTarget";
import { useLanding } from "./useLanding";
import type { SoundActions } from "./useSounds";

/**
 * 音を探す欄が出ているあいだの、フォーカスと「やめる」。出たときに探す。Escape は、探す言葉があれば消し、なければ欄を閉じる。
 * `add` は、フォルダを足して、できたら、次にすること (いま調べる) へフォーカスを移す。
 */
export function useBrowsing({ typed, search, watch, add }: SoundActions, close: () => void) {
  useEffect(() => watch(), [watch]);
  const { root, land } = useLanding<HTMLElement, null>((panel) =>
    panel.querySelector<HTMLElement>("[data-operation=sound_scan]"),
  );
  const target = useKeyTarget({
    cancel:
      typed === ""
        ? close
        : () => {
            search("");
          },
  });
  const addAndLand = async () => {
    if (await add()) land(null);
  };
  return {
    root,
    target,
    add: () => {
      void addAndLand();
    },
  };
}
