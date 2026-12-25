import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { mappable } from "../logic/mapTargets";
import { formatPan, stepMix, toggleArm, toggleMute, toggleSolo } from "../logic/mixer";
import { formatDb } from "../logic/trackCommands";
import type { Track } from "../types";
import { LevelMeter } from "./LevelMeter";
import { OpButton } from "./OpButton";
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
    { mark: "M", name: "mute", operation: "track_mute", label: "ミュート", on: muted, toggle: toggleMute },
    { mark: "S", name: "solo", operation: "track_solo", label: "ソロ", on: soloed, toggle: toggleSolo },
    { mark: "R", name: "arm", operation: "track_arm", label: "録音と MIDI の対象", on: armed, toggle: toggleArm },
  ] as const;
  // 弾いて鳴らせるのも、録音の対象になるのも、トラックだけ。
  const shown = switches.filter(({ name }) => name !== "arm" || track.role === "track");
  return (
    <div className="mixer">
      <Stepper
        operation="track_mix"
        map={{ type: "track_mix", track: { id: track.id }, param: "volume_db" }}
        name="Vol"
        label={`${track.name} の音量`}
        value={formatDb(volume)}
        hot={volume > 0}
        onStep={(d) => {
          run(stepMix(track, "volume_db", d));
        }}
      />
      <Stepper
        operation="track_mix"
        map={{ type: "track_mix", track: { id: track.id }, param: "pan" }}
        name="Pan"
        label={`${track.name} のパン`}
        value={formatPan(pan)}
        onStep={(d) => {
          run(stepMix(track, "pan", d));
        }}
      />
      <div className="param">
        {shown.map(({ mark, name, operation, label, on, toggle }) => (
          <OpButton
            key={name}
            operation={operation}
            {...mappable({ type: operation, track: { id: track.id } })}
            className={`switch ${name}`}
            aria-label={`${track.name} の${label}`}
            aria-pressed={on}
            title={label}
            onClick={() => {
              run(toggle(track));
            }}
          >
            {mark}
          </OpButton>
        ))}
        <LevelMeter label={`${track.name} のメーター`} feed={meters} source={track.id} />
      </div>
    </div>
  );
}
