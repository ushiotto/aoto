import type { ComponentProps } from "react";
import { useCarrying, type CarryProps } from "../hooks/useCarrying";
import type { MeterFeed } from "../hooks/useMeters";
import { useSteady } from "../hooks/useSteady";
import type { Action } from "../logic/action";
import { gridView } from "../logic/gridView";
import { keyArea } from "../logic/keyFocus";
import { isRouted } from "../logic/routing";
import type { View } from "../types";
import { GridColumns } from "./GridColumns";

type Columns = ComponentProps<typeof GridColumns>;

interface Props
  extends
    Pick<CarryProps, "selected" | "lifted" | "arrival">,
    Pick<Columns, "fold" | "select" | "showChain" | "followed" | "toggleFollow"> {
  view: View;
  /** スクロールの位置を、曲の画面を見ているあいだも覚えておく ref (src/hooks/useKeptScroll.ts)。 */
  keep: (element: HTMLElement) => () => void;
  meters: MeterFeed;
  /** 右の欄を開いているトラック (かマスター) と、その面。 */
  panel: { host: NonNullable<Columns["host"]>; face: NonNullable<Columns["face"]> } | null;
  run: (action: Action) => void;
  lift: CarryProps["lift"];
}

/**
 * トラックとシーンのマス目。キーの効く場所「セッション」(矢印で選択を動かす、Delete でクリップを消す、⌘X / ⌘C / ⌘V で移す・写す)。
 * クリップのドラッグは、トラックをまたぐので、ここが持つ。
 * マス目の中を押したら、フォーカスはここに来る (WebKit は、押したボタンにフォーカスを移さない)。
 */
export function SessionGrid({
  view,
  keep,
  selected,
  lifted,
  arrival,
  meters,
  fold,
  panel,
  run,
  select,
  lift,
  showChain,
  followed,
  toggleFollow,
}: Props) {
  const { project } = view;
  const routed = isRouted(project.tracks);
  const carrying = useCarrying({ project, arrival, selected, lifted, run, lift });
  const steadyRun = useSteady(run);
  return (
    <main ref={keep} className={`session${routed ? " routed" : ""}`} tabIndex={-1} {...keyArea("grid")}>
      <output className="spoken">{carrying.words}</output>
      <GridColumns
        view={gridView(view)}
        meters={meters}
        fold={fold}
        host={panel?.host ?? null}
        face={panel?.face ?? null}
        selected={selected}
        carrying={carrying}
        run={steadyRun}
        select={select}
        showChain={showChain}
        followed={followed}
        toggleFollow={toggleFollow}
      />
    </main>
  );
}
