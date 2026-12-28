// どのスロットを描き直したか。使うテストファイルで `vi.mock(import("../logic/mapTargets"), { spy: true })` を書くこと。
import { vi } from "vitest";
import { mapSlot } from "../logic/mapTargets";
import { settled } from "./chainHarness";

/** `act` をして、答えが出そろうまでに描いたスロット (`トラック/シーン`)。スロットは、描くたびに 1 度、割り当ての名前を求める。 */
export async function redrawn(act: () => unknown): Promise<string[]> {
  vi.mocked(mapSlot).mockClear();
  await act();
  await settled();
  return [...new Set(vi.mocked(mapSlot).mock.calls.map(([track, scene]) => `${track}/${scene}`))].toSorted();
}
