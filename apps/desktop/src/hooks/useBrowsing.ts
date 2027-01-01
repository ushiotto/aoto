import { useEffect } from "react";
import { useKeyTarget } from "./useKeyTarget";
import { useLanding } from "./useLanding";
import type { SoundActions } from "./useSounds";
import { BROWSER_SIDE } from "./useWide";

/**
 * 音を探す欄が出ているあいだの、フォーカスと「やめる」。出たときに探す。Escape は、探す言葉があれば消し、なければ欄を閉じる。
 * `add` は、フォルダを足して、できたら、次にすること (いま調べる) へフォーカスを移す。
 */
export function useBrowsing(
  { list: { words }, search, add, ...sounds }: Pick<SoundActions, "list" | "search" | "add" | "open" | "close">,
  close: () => void,
) {
  const { open, close: leave } = sounds;
  useEffect(() => {
    open();
    return leave;
  }, [open, leave]);
  const { root, land } = useLanding<HTMLElement, null>((panel) =>
    panel.querySelector<HTMLElement>("[data-operation=sound_scan]"),
  );
  const target = useKeyTarget({
    cancel:
      words === ""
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
    target: { ...target, ...BROWSER_SIDE },
    add: () => {
      void addAndLand();
    },
  };
}
