import type { ComponentProps } from "react";
import { takesNotes } from "../logic/clips";
import { BlankSlot } from "./BlankSlot";
import { EmptySlot } from "./EmptySlot";

type Props = ComponentProps<typeof EmptySlot> & Pick<ComponentProps<typeof BlankSlot>, "midi">;

/** 選んだ空のスロット: ノートのトラックなら MIDI ファイルを、オーディオトラックなら音を置ける。 */
export function SlotToFill({ midi, ...empty }: Props) {
  const { view, track, slot } = empty;
  const key = `${track.id}:${slot.scene.id}`;
  return takesNotes(track) ? (
    <BlankSlot key={key} view={view} track={track} slot={slot} midi={midi} />
  ) : (
    <EmptySlot key={key} {...empty} />
  );
}
