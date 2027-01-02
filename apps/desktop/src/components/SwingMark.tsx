import { useContext } from "react";
import { Swung } from "../hooks/useDriven";
import { usePlayhead } from "../hooks/usePlayhead";
import { bandAt, bandStyles, bandText, type Swing } from "../logic/swing";
import type { View } from "../types";

interface Props {
  swing: Swing;
  /** 揺れる前の値。線が動かしていて、まだ届いていなければ null: 描かない。 */
  base: number | null;
}

/** つまみの上の、LFO の揺れの届くところ (帯) と、いまの値 (印)。塗りと数字は、揺れる前の値のまま。 */
export function SwingMark({ swing, base }: Props) {
  const { view } = useContext(Swung);
  return view === null || base === null ? null : <Swinging swing={swing} base={base} view={view} />;
}

const Swinging = ({ swing, base, view }: Props & { view: View }) => (
  <Marks text={usePlayhead(view, (moment) => bandText(bandAt(swing, base, moment)))} />
);

function Marks({ text }: { text: string }) {
  const styles = bandStyles(text);
  if (styles === null) return null;
  return (
    <>
      <span className="swing-band" style={styles.band} />
      {styles.mark && <span className="swing-mark" style={styles.mark} />}
    </>
  );
}
