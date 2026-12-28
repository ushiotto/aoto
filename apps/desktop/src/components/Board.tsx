import type { ComponentProps } from "react";
import { useSongSight } from "../hooks/useSongHand";
import { SessionGrid } from "./SessionGrid";
import { SongView } from "./SongView";

interface Props extends ComponentProps<typeof SessionGrid> {
  /** 曲の画面を開いているか。 */
  song: boolean;
}

/** 開いているほうの画面: トラックとシーンのマス目か、曲。曲のどこを見ていたかは、ここが持つ (行って戻っても、同じところ)。 */
export function Board({ song, ...grid }: Props) {
  const sight = useSongSight();
  return song ? <SongView view={grid.view} selected={grid.selected} sight={sight} /> : <SessionGrid {...grid} />;
}
