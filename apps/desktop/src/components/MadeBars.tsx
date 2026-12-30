import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { BounceBar } from "./BounceBar";
import { SliceNews } from "./SliceNews";

/** できたトラックの帯: バウンスと、クリップの切り分け。 */
export function MadeBars({ view, session }: { view: View; session: Pick<Session, "bounces" | "slices" | "run"> }) {
  return (
    <>
      <BounceBar view={view} bounces={session.bounces} />
      <SliceNews view={view} slices={session.slices} run={session.run} />
    </>
  );
}
