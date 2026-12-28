import { usePlayhead } from "../hooks/usePlayhead";
import { headLeft } from "../logic/songSight";
import type { Sight } from "../logic/window";
import type { View } from "../types";

/** 再生位置の縦線。動いているあいだ、ここだけが描き直される。見ている範囲の外なら、描かない。 */
export function SongPlayhead({ view, seen, width }: { view: View; seen: Sight; width: number }) {
  const left = usePlayhead(view, ({ beats }) => headLeft(seen, width, beats));
  return left === "" ? null : <span className="song-playhead" aria-hidden="true" style={{ left }} />;
}
