import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { formatPan, stepMix, toggleArm, toggleMute, toggleSolo } from "../logic/mixer";
import { formatDb } from "../logic/trackCommands";
import type { Track } from "../types";
import { LevelMeter } from "./LevelMeter";
import { Stepper } from "./Stepper";

interface Props {
  track: Track;
  meters: MeterFeed;
  run: (action: Action) => void;
}

/** トラックのチャンネルストリップ: チェーンを出たあとの音量とパン、ミュート・ソロ・アーム、メーター。 */
export function TrackMixer({ track, meters, run }: Props) {
  const { volume_db: volume, pan, muted, soloed, armed } = track.strip;
  const switches = [
    { mark: "M", name: "mute", label: "ミュート", on: muted, toggle: toggleMute },
    { mark: "S", name: "solo", label: "ソロ", on: soloed, toggle: toggleSolo },
    { mark: "R", name: "arm", label: "録音の対象", on: armed, toggle: toggleArm },
  ];
  return (
    <div className="mixer">
      <Stepper
        name="Vol"
        label={`${track.name} の音量`}
        value={formatDb(volume)}
        hot={volume > 0}
        onStep={(d) => {
          run(stepMix(track, "volume_db", d));
        }}
      />
      <Stepper
        name="Pan"
        label={`${track.name} のパン`}
        value={formatPan(pan)}
        onStep={(d) => {
          run(stepMix(track, "pan", d));
        }}
      />
      <div className="param">
        {switches.map(({ mark, name, label, on, toggle }) => (
          <button
            key={name}
            className={`switch ${name}`}
            aria-label={`${track.name} の${label}`}
            aria-pressed={on}
            title={label}
            onClick={() => {
              run(toggle(track));
            }}
          >
            {mark}
          </button>
        ))}
        <LevelMeter label={`${track.name} のメーター`} feed={meters} source={track.id} />
      </div>
    </div>
  );
}
