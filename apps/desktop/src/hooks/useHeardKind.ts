import { storedNote } from "../logic/driven";
import type { ScreenTarget } from "../logic/mapTargets";
import { useDriven } from "./useDriven";
import { useMoved } from "./useMoving";

/**
 * 選ぶ部品が見せる種類: 線が動かしていれば、いま鳴っているもの。手が上書きしていれば、しまってある `value`。`note` は、しまってある値を言う文
 * (鳴っているものを見せているときだけ)。
 */
export function useHeardKind<T extends string>(
  map: ScreenTarget | undefined,
  value: T,
  options: readonly T[],
  nameOf: (option: T) => string,
) {
  const driven = useDriven(map);
  const moved = useMoved(map);
  const heard = driven.overridden ? undefined : options.find((option) => option === moved);
  return { driven, shown: heard ?? value, note: heard === undefined ? undefined : storedNote(nameOf(value)) };
}
