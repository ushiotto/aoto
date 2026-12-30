import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { BehindBar } from "./BehindBar";
import { BounceBar } from "./BounceBar";
import { MidiBar } from "./MidiBar";
import { SliceNews } from "./SliceNews";

/** 終わった仕事の帯: 写せなかった音声ファイル、バウンス、クリップの切り分け、MIDI ファイル。 */
export function MadeBars({
  view,
  session,
}: {
  view: View;
  session: Pick<Session, "bounces" | "slices" | "run" | "behind" | "assets" | "midiFiles">;
}) {
  return (
    <>
      <BehindBar view={view} behind={session.behind} assets={session.assets} />
      <BounceBar view={view} bounces={session.bounces} />
      <SliceNews view={view} slices={session.slices} run={session.run} />
      <MidiBar view={view} midi={session.midiFiles} />
    </>
  );
}
