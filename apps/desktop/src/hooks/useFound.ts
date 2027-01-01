import type { RefObject } from "react";
import type { FoundTempo, FoundWave } from "../logic/foundOutline";
import { foundTargets, unusable, whyNotImport, type FoundTarget } from "../logic/foundImport";
import { choiceIn } from "../logic/soundChoice";
import type { View } from "../types";
import type { FoundImport } from "./useFoundImport";
import { useFoundList, type FoundList } from "./useFoundList";
import { useFoundOutline } from "./useFoundOutline";
import { usePreview, type Previewing } from "./usePreview";
import type { Session } from "./useSession";

export interface Found {
  list: FoundList;
  targets: readonly FoundTarget[];
  wave: FoundWave;
  tempo: FoundTempo;
  /** 波形を、もう 1 度読む。 */
  again: () => void;
  /** 選んでいる音を、取り込まずに聞くこと。 */
  hear: Previewing;
  /** 選んでいる音の、取り込みのいまと結果。 */
  told: FoundImport | null;
  /** 選んでいる音を、いま取り込めないわけ。取り込めるなら null。 */
  why: string | null;
  /** 選んでいる音を取り込む。取り込めないなら、何もしない。 */
  start: (target: FoundTarget) => void;
}

/**
 * 見つけた音を選ぶことと、取り込むこと。キーもボタンも、同じ `start` を通る。一覧の上の Enter は、選んでいる空のスロットに置く:
 * スロットを選んでいなければ、何もしない (ほかの行き先は、名前の出ているボタンで選ぶ)。
 */
export function useFound(
  root: RefObject<HTMLElement | null>,
  { sounds, imports, selected, sound, audio }: Pick<Session, "sounds" | "imports" | "selected" | "sound" | "audio">,
  view: View,
): Found {
  const choice = choiceIn(sounds.list, sounds.chosen);
  const usable = choice !== null && unusable(choice) === null ? choice.sound : null;
  const { wave, tempo, again } = useFoundOutline(usable, sounds.jobs);
  const hear = usePreview({ sound, audio }, usable, view);
  const { last } = imports;
  const why = choice && whyNotImport(choice, wave, last?.busy === true);
  const start = (target: FoundTarget) => {
    if (choice !== null && why === null) imports.start(view, choice.sound, target);
  };
  const targets = foundTargets(view.project, selected);
  const list = useFoundList(root, sounds, choice, {
    place: () => {
      const slot = targets.find(({ what }) => what === "slot");
      if (slot !== undefined) start(slot);
    },
    play: hear.play,
    stop: hear.stop,
    picked: hear.picked,
  });
  const isIts = last?.sound.path === choice?.sound.path && last?.sound.seen === choice?.sound.seen;
  return { list, targets, wave, tempo, again, hear, told: isIts ? last : null, why, start };
}
