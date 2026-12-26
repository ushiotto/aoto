import { type MeterFeed, useMeter } from "../hooks/useMeters";
import { loudestOf, type MeterSource } from "../logic/meters";

interface Props {
  label: string;
  feed: MeterFeed;
  source: MeterSource;
  /** 左だけの音か (モノラルの入力)。棒を 1 本にする。 */
  mono?: boolean;
}

const STEREO = [0, 1] as const;
const MONO = [0] as const;

/** 左右 2 本の棒。濃いところが RMS、薄いところがピーク。0 dB を超えると色が変わる。 */
export function LevelMeter({ label, feed, source, mono = false }: Props) {
  const bars = useMeter(feed, source);
  const { peak, rms, over, level } = bars;
  return (
    <div
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role -- <meter> は、左右 2 本の棒と、ピークと RMS の重なりを描けない
      role="meter"
      className={`meter${over ? " over" : ""}`}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={loudestOf(bars)}
      aria-valuetext={`ピーク ${level}`}
      title={`${mono ? "" : "左右の"}ピークと RMS (0.4 秒)。いまのピーク ${level}`}
    >
      {(mono ? MONO : STEREO).map((side) => (
        <div key={side} className="meter-side">
          <span className="meter-peak" style={{ width: `${peak[side]}%` }} />
          <span className="meter-rms" style={{ width: `${rms[side]}%` }} />
        </div>
      ))}
    </div>
  );
}
