import { OWNER_ATTRIBUTE } from "../logic/keyFocus";
import type { DeviceId, RackChainId, RackId } from "../types";
import { LANE_ATTRIBUTE } from "./useChainDrag";
import { useLanding, type Landing } from "./useLanding";

/** プリセットの欄を開いたところ: デバイスかラックの見出しか、ラックのチェーンの「＋」か、「デバイスを足す」。 */
type Opener = { device: DeviceId | null } | { rack: RackId | null } | { lane: RackChainId } | "end";

function selectorOf(at: Opener): string {
  if (at === "end") return ".chain-add";
  if ("lane" in at) return `[${LANE_ATTRIBUTE}="${at.lane}"] .effect-add`;
  return "rack" in at
    ? `li[data-rack="${at.rack}"] .rack-presets`
    : `li[${OWNER_ATTRIBUTE}="${at.device}"] .device-presets`;
}

function findOpener(face: HTMLElement, at: Opener | null): HTMLElement | null {
  const own = at === null ? null : face.querySelector<HTMLElement>(selectorOf(at));
  return own ?? face.querySelector<HTMLElement>(".chain-presets");
}

/** プリセットの欄を閉じたあとに、フォーカスを、開いたところへ戻す。もう無ければ、チェーン全体の「プリセット…」へ。 */
export const usePresetOpener = (): Landing<HTMLDivElement, Opener> => useLanding<HTMLDivElement, Opener>(findOpener);
