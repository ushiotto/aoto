import type { ComponentProps } from "react";
import { useKeptScroll } from "../hooks/useKeptScroll";
import { useSongSight } from "../hooks/useSongHand";
import { chosenSlot, type Chosen } from "../logic/slots";
import { SessionGrid } from "./SessionGrid";
import { SongView } from "./SongView";

interface Props extends Omit<ComponentProps<typeof SessionGrid>, "keep" | "selected" | "select"> {
  selected: Chosen | null;
  select: (at: Chosen | null) => void;
  /** 曲の画面を開いているか。 */
  song: boolean;
}

/** 開いているほうの画面: トラックとシーンのマス目か、曲。どこを見ていたかは、どちらの画面のものも、ここが持つ (行って戻っても、同じところ)。 */
export function Board({ song, selected, select, ...grid }: Props) {
  const sight = useSongSight();
  const rows = useKeptScroll();
  const cells = useKeptScroll();
  const { view, run, panel, showChain } = grid;
  if (!song) return <SessionGrid {...grid} select={select} selected={chosenSlot(selected)} keep={cells} />;
  return <SongView {...{ view, run, select, selected, sight, showChain }} host={panel?.host ?? null} keep={rows} />;
}
