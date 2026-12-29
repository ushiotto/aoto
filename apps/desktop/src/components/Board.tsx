import type { ComponentProps } from "react";
import { useKeptScroll } from "../hooks/useKeptScroll";
import { useSongSight } from "../hooks/useSongHand";
import { chosenSlot, type Chosen } from "../logic/slots";
import { SessionGrid } from "./SessionGrid";
import { SongView } from "./SongView";

interface Props
  extends
    Omit<ComponentProps<typeof SessionGrid>, "keep" | "selected" | "select">,
    Pick<ComponentProps<typeof SongView>, "line" | "unread" | "showLine" | "performed"> {
  selected: Chosen | null;
  select: (at: Chosen | null) => void;
  /** 曲の画面を開いているか。 */
  song: boolean;
}

/** 開いているほうの画面: トラックとシーンのマス目か、曲。どこを見ていたかは、どちらの画面のものも、ここが持つ (行って戻っても、同じところ)。 */
export function Board({ song, selected, select, line, unread, showLine, performed, ...grid }: Props) {
  const sight = useSongSight();
  const rows = useKeptScroll();
  const cells = useKeptScroll();
  const { view, run, panel, showChain } = grid;
  if (!song) return <SessionGrid {...grid} select={select} selected={chosenSlot(selected)} keep={cells} />;
  const desk = { view, run, select, selected, sight, line, unread, showLine, showChain, performed };
  return <SongView {...desk} host={panel?.host ?? null} keep={rows} />;
}
