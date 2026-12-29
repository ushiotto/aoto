import type { ComponentProps } from "react";
import { NAMED } from "../logic/songBlocks";
import type { SongRowShown } from "../logic/songRows";
import { spansIn } from "../logic/songSight";
import { SongMoving } from "./SongMoving";
import { SongPerformed } from "./SongPerformed";

type Props = ComponentProps<typeof SongPerformed> & Pick<SongRowShown, "chosen" | "lifted" | "moving">;

/** 曲の 1 行の、並べてある配置の上に描くもの: 録っている演奏、選んでいる配置の枠、掴んで動かしているもの。 */
export function SongMarks({ chosen, lifted, moving, ...lane }: Props) {
  const { seen, width } = lane;
  return (
    <>
      <SongPerformed {...lane} />
      {spansIn(seen, width, chosen, NAMED).map((span) => (
        <span key={span.left} className="song-chosen" style={span} />
      ))}
      {spansIn(seen, width, lifted, NAMED).map((span) => (
        <span key={span.left} className="song-lifted" style={span} />
      ))}
      {moving && <SongMoving moving={moving} seen={seen} width={width} />}
    </>
  );
}
