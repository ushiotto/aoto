// Finder からファイルを運んでくる手つき。知らせは、アプリが送る形のまま、手で渡す (本物の窓での動きは、これでは分からない)。
import { act } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import { point, slot } from "./moveHarness";

export { settled } from "./chainHarness";

const AT = { x: 10, y: 10 };
export const tellDrag = (drag: api.FileDrag) => {
  act(() => {
    vi.mocked(api.onFileDrag).mock.lastCall?.[0](drag);
  });
};
/** `paths` を持って窓に入り、`under` (無ければ、何もないところ) の上まで来た。戻り値は、そこで落とす。 */
export function carryFiles(paths: string[], under: Element | null): () => void {
  point(null);
  tellDrag({ type: "enter", paths, at: AT });
  point(under);
  tellDrag({ type: "over", at: AT });
  return () => {
    tellDrag({ type: "drop", at: AT });
  };
}
export const carryTo = (name: string, paths = ["/tmp/Snare.wav"]) => carryFiles(paths, slot(name));
