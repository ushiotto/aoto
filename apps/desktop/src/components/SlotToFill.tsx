import type { ComponentProps } from "react";
import { takesNotes } from "../logic/clips";
import { BlankSlot } from "./BlankSlot";
import { EmptySlot } from "./EmptySlot";

type Props = ComponentProps<typeof EmptySlot> & Pick<ComponentProps<typeof BlankSlot>, "midi" | "noteGrid">;

/** 選んだ空のスロット: ノートのトラックなら弾いた音か MIDI ファイルを、オーディオトラックなら音を置ける。 */
export function SlotToFill({ midi, noteGrid, ...empty }: Props) {
  const { view, track, slot, takes, run } = empty;
  const key = `${track.id}:${slot.scene.id}`;
  return takesNotes(track) ? (
    <BlankSlot
      key={key}
      view={view}
      track={track}
      slot={slot}
      midi={midi}
      noteGrid={noteGrid}
      takes={takes}
      run={run}
    />
  ) : (
    <EmptySlot key={key} {...empty} />
  );
}
