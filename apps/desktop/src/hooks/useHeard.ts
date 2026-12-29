import { heardAt } from "../logic/driven";
import type { ClipId, View } from "../types";
import { usePlayhead } from "./usePlayhead";

/** いま鳴っている、曲の配置のクリップ。曲が進んでも、鳴る配置が替わるまでは描き直さない。 */
export function useHeard(view: View): readonly ClipId[] {
  const heard = usePlayhead(view, ({ beats }) => heardAt(view, beats).join(" "));
  return heard === "" ? [] : heard.split(" ").map(Number);
}
