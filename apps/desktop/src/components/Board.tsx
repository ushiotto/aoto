import type { ComponentProps } from "react";
import { useKeptScroll } from "../hooks/useKeptScroll";
import { useSongSight } from "../hooks/useSongHand";
import { chosenSlot, type Chosen } from "../logic/slots";
import { SessionGrid } from "./SessionGrid";
import { SongView } from "./SongView";

interface Props extends Omit<ComponentProps<typeof SessionGrid>, "keep" | "selected"> {
  selected: Chosen | null;
  /** 曲の画面を開いているか。 */
  song: boolean;
}

/** 開いているほうの画面: トラックとシーンのマス目か、曲。どこを見ていたかは、どちらの画面のものも、ここが持つ (行って戻っても、同じところ)。 */
export function Board({ song, selected, ...grid }: Props) {
  const sight = useSongSight();
  const rows = useKeptScroll();
  const cells = useKeptScroll();
  if (!song) return <SessionGrid {...grid} selected={chosenSlot(selected)} keep={cells} />;
  return <SongView run={grid.run} view={grid.view} selected={selected} sight={sight} keep={rows} />;
}
