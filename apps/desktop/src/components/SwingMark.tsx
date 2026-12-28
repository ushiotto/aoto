import { useContext } from "react";
import { Swung } from "../hooks/useDriven";
import { usePlayhead } from "../hooks/usePlayhead";
import { bandAt, bandStyles, bandText, swingMoves, type Swing } from "../logic/swing";
import { still } from "../logic/playhead";
import type { View } from "../types";

interface Props {
  swing: Swing;
  /** つまみの値。 */
  value: number;
}

/** つまみの上の、LFO の揺れの届くところ (帯) と、いまの値 (印)。塗りと数字は、しまってある値のまま。 */
export function SwingMark(props: Props) {
  const { view } = useContext(Swung);
  if (view === null) return null;
  if (swingMoves(props.swing)) return <Moving {...props} view={view} />;
  return <Marks text={bandText(bandAt(props.swing, props.value, still(view.playhead, false)))} />;
}

const Moving = ({ swing, value, view }: Props & { view: View }) => (
  <Marks text={usePlayhead(view, (moment) => bandText(bandAt(swing, value, moment)))} />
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
