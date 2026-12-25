import { type MeterFeed, useMeter } from "../hooks/useMeters";
import type { TrackId } from "../types";

interface Props {
  label: string;
  feed: MeterFeed;
  source: TrackId | "master";
}

const SIDES = [0, 1] as const;

/** 左右 2 本の棒。濃いところが RMS、薄いところがピーク。0 dB を超えると色が変わる。 */
export function LevelMeter({ label, feed, source }: Props) {
  const { peak, rms, over } = useMeter(feed, source);
  return (
    <figure className={`meter${over ? " over" : ""}`} aria-label={label} title="左右のピークと RMS (0.4 秒)">
      {SIDES.map((side) => (
        <div key={side} className="meter-side">
          <span className="meter-peak" style={{ width: `${peak[side]}%` }} />
          <span className="meter-rms" style={{ width: `${rms[side]}%` }} />
        </div>
      ))}
    </figure>
  );
}
