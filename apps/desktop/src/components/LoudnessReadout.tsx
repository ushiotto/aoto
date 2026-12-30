import { type MeterFeed, useLoudness } from "../hooks/useMeters";
import { OpButton } from "./OpButton";

/** マスターの聞こえる大きさ (S: 直近 3 秒、I: 再生を始めてから) と、そのあいだのピーク (TP)。押すと、I と TP を測り直す。音声の流れがなければ、出ない。 */
export function LoudnessReadout({ feed }: { feed: MeterFeed }) {
  const own = useLoudness(feed);
  if (own === null) return null;
  const mark = own.partial ? "*" : "";
  return (
    <div className="param">
      <OpButton
        operation="meter_reset"
        className="loudness"
        aria-label="マスターの大きさを測り直す"
        title={`${own.told}。押すと、I と TP をここから測り直す (再生を始めたときは、ひとりでに測り直す)`}
        onClick={feed.remeasure}
      >
        <span>
          <i>S</i> {own.shortTerm}
        </span>
        <span>
          <i>I</i> {own.integrated}
          {mark}
        </span>
        <span className={own.over ? "hot" : ""}>
          <i>TP</i> {own.truePeak}
          {mark}
        </span>
      </OpButton>
    </div>
  );
}
