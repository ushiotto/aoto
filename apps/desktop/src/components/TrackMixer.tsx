import type { MeterFeed } from "../hooks/useMeters";
import type { Action } from "../logic/action";
import { hasClips, takesNotes } from "../logic/clips";
import { mappable } from "../logic/mapTargets";
import { formatPan, stepMix, offTitle, toggleArm, toggleMute, toggleOff, toggleSolo } from "../logic/mixer";
import { formatDb } from "../logic/trackCommands";
import type { Track } from "../types";
import { LevelMeter } from "./LevelMeter";
import { OpButton } from "./OpButton";
import { HeardStepper } from "./HeardStepper";

interface Props {
  track: Track;
  meters: MeterFeed;
  /** 外側のグループがオフなら、その名前。 */
  offBy: string | null;
  run: (action: Action) => void;
}

/** トラックのチャンネルストリップ: チェーンを出たあとの音量とパン、ミュート・ソロ・アーム・オフ、メーター。 */
export function TrackMixer({ track, meters, offBy, run }: Props) {
  const { volume_db: volume, pan, muted, soloed, armed, off } = track.strip;
  const played = takesNotes(track);
  const switches = [
    { mark: "M", name: "mute", operation: "track_mute", label: "ミュート", on: muted, toggle: toggleMute },
    { mark: "S", name: "solo", operation: "track_solo", label: "ソロ", on: soloed, toggle: toggleSolo },
    {
      mark: "R",
      name: "arm",
      operation: "track_arm",
      label: played ? "録音と MIDI の対象" : "録音の対象",
      on: armed,
      toggle: toggleArm,
    },
    { mark: "オフ", name: "off", operation: "track_off", label: "オフ", on: off, toggle: toggleOff },
  ] as const;
  // 録音の対象になるのは、クリップを置けるトラックだけ。
  const shown = switches.filter(({ name }) => name !== "arm" || hasClips(track));
  return (
    <div className="mixer">
      <HeardStepper
        operation="track_mix"
        map={{ type: "track_mix", track: { id: track.id }, param: "volume_db" }}
        name="Vol"
        label={`${track.name} の音量`}
        value={volume}
        show={formatDb}
        warns
        onStep={(d) => {
          run(stepMix(track, "volume_db", d));
        }}
      />
      <HeardStepper
        operation="track_mix"
        map={{ type: "track_mix", track: { id: track.id }, param: "pan" }}
        name="Pan"
        label={`${track.name} のパン`}
        value={pan}
        show={formatPan}
        onStep={(d) => {
          run(stepMix(track, "pan", d));
        }}
      />
      <div className="param switches">
        {shown.map(({ mark, name, operation, label, on, toggle }) => (
          <OpButton
            key={name}
            operation={operation}
            // MIDI で切り替えられる R は、弾いて鳴らせるトラックのものだけ (アプリが、ほかのトラックへの割り当てを断る)。
            {...(name === "arm" && !played ? {} : mappable({ type: operation, track: { id: track.id } }))}
            className={`switch ${name}`}
            aria-label={`${track.name} の${label}`}
            aria-pressed={on}
            title={name === "off" ? offTitle(offBy) : label}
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
