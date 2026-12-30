import { useEffect, useEffectEvent } from "react";
import { flushSync } from "react-dom";
import type { Spots } from "../logic/spread";
import { onFileDrag, type FileDrag } from "../api";
import { filesArrival, filesAt, liveFiles, type FileHold } from "../logic/fileDrop";
import { droppedAt, type Arrival } from "../logic/foundDrag";
import type { View } from "../types";
import type { Session } from "./useSession";
import { useBound } from "./useBound";
import { pointingAt } from "./useSlotDrag";

/**
 * Finder から窓に落とす音声ファイルと MIDI ファイル。上にいるあいだは、行き先を見せるだけで、何も送らない。落とすと、取り込む依頼を 1 つだけ送るか、
 * 取り込まないわけを、下の帯で言う。ダイアログが出ているあいだは、何も受け取らない。
 */
export function useFileDrop(
  {
    assets,
    imports,
    midiFiles,
    select,
    job,
    modal,
  }: Pick<Session, "assets" | "imports" | "midiFiles" | "select" | "job" | "modal">,
  view: View,
): Arrival | null {
  const { refuse } = assets;
  const [hold, setHold] = useBound<FileHold>((held) => (modal ? null : liveFiles(held, view)));
  const arrival = filesArrival(view, hold, imports.last?.busy === true || job !== null);
  /** いくつもの音を取り込み、入ったら、はじめのクリップを選ぶ。 */
  const takeAll = async (paths: readonly string[], { track, scenes: [scene], into }: Spots) => {
    const isIn = await assets.importSeveral(view, paths, into);
    if (isIn && track !== null && scene !== undefined) select({ track, scene });
  };
  const drop = ({ at }: Extract<FileDrag, { type: "drop" }>) => {
    if (modal) {
      refuse("ダイアログが出ているあいだは、ファイルを取り込めません。閉じてから、もう 1 度落としてください");
      return;
    }
    const slot = arrival?.at ?? null;
    const target = droppedAt(arrival, pointingAt(at, false));
    const [path] = hold?.paths ?? [];
    const spots = target === null ? undefined : arrival?.spots;
    if (spots !== undefined) {
      void takeAll(hold?.paths ?? [], spots);
    } else if (target?.what === "midi" && path !== undefined && slot !== null) {
      select(slot);
      midiFiles.reading.open(slot, path);
    } else if (target !== null && path !== undefined) assets.importDropped(view, path, target.into);
    else if (arrival?.target === null) refuse(arrival.words);
    else refuse("運んでいるあいだに、行き先が変わりました。もう 1 度落としてください");
  };
  const follow = useEffectEvent((drag: FileDrag) => {
    if (drag.type === "drop") drop(drag);
    // すぐに描く: 続けて落としても、そのときには、いまの行き先を見せている。
    flushSync(() => {
      if (drag.type === "enter") setHold(filesAt(drag.paths, view.document, pointingAt(drag.at, false)));
      else if (drag.type === "over")
        setHold((held) => held && filesAt(held.paths, held.document, pointingAt(drag.at, false)));
      else setHold(null);
    });
  });
  useEffect(() => {
    let isGone = false;
    let stop: (() => void) | null = null;
    const listen = async () => {
      const end = await onFileDrag((drag) => {
        follow(drag);
      });
      if (isGone) end();
      else stop = end;
    };
    listen().catch((error: unknown) => {
      refuse(`Finder からのファイルを受け取れません: ${String(error)}`);
    });
    return () => {
      isGone = true;
      stop?.();
    };
  }, [refuse]);
  return arrival;
}
