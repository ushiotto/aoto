// MIDI ファイルのトラックを置く依頼。押したときのスロットが、送る直前にも空かを確かめる。
import { midiOrder } from "./midiFile";
import { objection, stated, type Stated } from "./premiseFiles";
import { believedOf, expecting } from "./request";
import type { Slot } from "./slots";
import type { View } from "../types";

/** 置く依頼か、送れない理由。`seen` は、押したときに見ていた表示、`now` は、送る直前に読んだ表示。 */
export function midiPlacing(
  path: string,
  chosen: { from: number; channel: number | null },
  at: Slot,
  { seen, now }: { seen: View; now: View },
): { request: Stated | null } | { why: string } {
  const request = { op: "midi_import" as const, order: midiOrder(path, chosen, at), ...expecting(believedOf(now)) };
  const why = objection(request, seen, now);
  return why === null ? { request: stated(request, seen, now) } : { why };
}
