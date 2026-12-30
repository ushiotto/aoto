import { useEffect, useState } from "react";
import { notesOf } from "../logic/clips";
import { initialLowest, shiftOctave } from "../logic/rollMath";
import { SLOT_ATTRIBUTE, slotAttribute, type Slot } from "../logic/slots";
import type { Clip, Track } from "../types";

interface Opened {
  /** 開いているクリップの名前。中身が無ければ ""。 */
  key: string;
  /** ピアノロールの、下の端の音。 */
  lowest: number;
  shiftOctaves: (octaves: number) => void;
}

/** 欄が低くて、ノートが下に隠れていたら、見えるところまで動かす。全部は入らないなら、はじめに鳴るノートを見せる。 */
function showNotes() {
  const notes = [...document.querySelectorAll<HTMLElement>(".roll .note")];
  const [first] = notes.toSorted((a, b) => a.offsetLeft - b.offsetLeft);
  const [low] = notes.toSorted((a, b) => b.offsetTop - a.offsetTop);
  for (const note of [low, first]) note?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

/**
 * 中身の届いたクリップ `open` を、欄に開く。表示範囲は、開いたときに 1 度だけ決める: ノートを足すたびに動くと、狙いがずれる。
 *
 * 選んだスロット `selected` は、もう 1 度、見えるところに出す: 欄が高くなると (音、エンベロープの線)、上のマス目は低くなり、選んだときには
 * 見えていたスロットが、下に隠れることがある。
 */
export function useOpened(selected: Slot | null, open: { track: Track; clip: Clip } | null): Opened {
  const [range, setRange] = useState({ key: "", lowest: 36 });
  const key = open ? `${open.track.id}:${open.clip.id}` : "";
  if (open && range.key !== key) {
    setRange({ key, lowest: initialLowest(notesOf(open.clip).map((n) => n.pitch)) });
  }
  const slot = selected && slotAttribute(selected)[SLOT_ATTRIBUTE];
  useEffect(() => {
    if (key === "" || slot === null) return;
    document.querySelector(`[${SLOT_ATTRIBUTE}="${slot}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [key, slot]);
  useEffect(() => {
    if (key !== "") showNotes();
  }, [key]);
  return {
    key,
    lowest: range.lowest,
    shiftOctaves: (octaves) => {
      setRange((v) => ({ ...v, lowest: shiftOctave(v.lowest, octaves) }));
    },
  };
}
