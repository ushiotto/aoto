import type { ComponentProps } from "react";
import { useKeptScroll } from "../hooks/useKeptScroll";
import { useSceneFollow } from "../hooks/useSceneFollow";
import { useSongSight } from "../hooks/useSongHand";
import { chosenSlot, type Chosen } from "../logic/slots";
import { SceneFollowPanel } from "./SceneFollowPanel";
import { SessionGrid } from "./SessionGrid";
import { SongView } from "./SongView";

interface Props
  extends
    Omit<ComponentProps<typeof SessionGrid>, "keep" | "selected" | "select" | "followed" | "toggleFollow">,
    Pick<ComponentProps<typeof SongView>, "line" | "unread" | "showLine" | "performed"> {
  selected: Chosen | null;
  select: (at: Chosen | null) => void;
  /** Finder から来ているファイルをどうするか。来ていなければ null。どちらの画面にも重ねて出す。 */
  note: string | null;
  /** 曲の画面を開いているか。 */
  song: boolean;
}

/** 開いているほうの画面: トラックとシーンのマス目 (その下に、開いていれば、シーンのフォローアクションの欄) か、曲。どこを見ていたかは、どちらの画面のものも、ここが持つ (行って戻っても、同じところ)。 */
export function Board({ note, ...shown }: Props) {
  return (
    <>
      <Sheet {...shown} />
      {note !== null && <output className="drop-note">{note}</output>}
    </>
  );
}

function Sheet({ song, selected, select, line, unread, showLine, performed, ...grid }: Omit<Props, "note">) {
  const sight = useSongSight();
  const rows = useKeptScroll();
  const cells = useKeptScroll();
  const { view, run, panel, showChain } = grid;
  const { scene, toggle, close } = useSceneFollow(view.project);
  if (!song) {
    const following = { followed: scene?.id ?? null, toggleFollow: toggle };
    return (
      <>
        <SessionGrid {...grid} {...following} select={select} selected={chosenSlot(selected)} keep={cells} />
        {scene && <SceneFollowPanel project={view.project} scene={scene} run={run} close={close} />}
      </>
    );
  }
  const desk = { view, run, select, selected, sight, line, unread, showLine, showChain, performed };
  return <SongView {...desk} host={panel?.host ?? null} keep={rows} />;
}
