import type { RefObject } from "react";
import { foundTargets, unusable, type FoundTarget } from "../logic/foundImport";
import type { View } from "../types";
import { useFoundImport, type FoundImport } from "./useFoundImport";
import { useFoundList, type FoundList } from "./useFoundList";
import type { Session } from "./useSession";

/**
 * 見つけた音を選ぶことと、取り込むこと。一覧の上の Enter は、選んでいる空のスロットに置く: スロットを選んでいなければ、何もしない
 * (ほかの行き先は、名前の出ているボタンで選ぶ)。
 */
export function useFound(
  root: RefObject<HTMLElement | null>,
  { sounds, assets, selected }: Pick<Session, "sounds" | "assets" | "selected">,
  view: View,
): { found: FoundList; targets: readonly FoundTarget[]; importing: FoundImport } {
  const targets = foundTargets(view.project, selected);
  const importing = useFoundImport(assets, view, sounds.chosen?.sound.path ?? null);
  const found = useFoundList(root, sounds, (choice) => {
    const slot = targets.find(({ what }) => what === "slot");
    if (slot === undefined || unusable(choice) !== null) return;
    importing.start(choice.sound, slot);
  });
  return { found, targets, importing };
}
