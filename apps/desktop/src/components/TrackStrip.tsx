import { formatHz } from "../logic/sound";
import {
  DISTORTIONS,
  FILTERS,
  formatBits,
  formatDb,
  formatRate,
  formatResonance,
  INSTRUMENTS,
  setDistortion,
  setFilter,
  setInstrument,
  stepCrushBits,
  stepCrushRate,
  stepDrive,
  stepGain,
  stepTrackCutoff,
  stepTrackResonance,
} from "../logic/trackCommands";
import type { Command, Track } from "../types";
import { Choice } from "./Choice";
import { Stepper } from "./Stepper";

interface Props {
  track: Track;
  /** トラック番号 (1 始まり) */
  number: number;
  run: (command: Command) => void;
}

/** トラックの音作り: 音源、Gain、歪み、ビットクラッシャー、フィルター。 */
export function TrackStrip({ track, number, run }: Props) {
  return (
    <div className="strip">
      <div className="param">
        <span className="dim">Src</span>
        <Choice
          label={`${track.name} の音源`}
          value={track.instrument}
          options={INSTRUMENTS}
          onChange={(instrument) => {
            run(setInstrument(number, instrument));
          }}
        />
      </div>
      <Stepper
        name="Gain"
        label={`${track.name} のGain`}
        value={formatDb(track.gain_db)}
        hot={track.gain_db > 0}
        onStep={(d) => {
          run(stepGain(number, track, d));
        }}
      />
      <Stepper
        name={
          <Choice
            label={`${track.name} の歪みの種類`}
            value={track.distortion}
            options={DISTORTIONS}
            onChange={(distortion) => {
              run(setDistortion(number, distortion));
            }}
          />
        }
        label={`${track.name} のDrive`}
        value={formatDb(track.drive_db)}
        hot={track.drive_db > 0}
        onStep={(d) => {
          run(stepDrive(number, track, d));
        }}
      />
      <Stepper
        name="Bits"
        label={`${track.name} のビット数`}
        value={formatBits(track.crush_bits)}
        hot={track.crush_bits > 0}
        onStep={(d) => {
          run(stepCrushBits(number, track, d));
        }}
      />
      <Stepper
        name="Rate"
        label={`${track.name} のクラッシャーのレート`}
        value={formatRate(track.crush_rate_hz)}
        hot={track.crush_rate_hz > 0}
        onStep={(d) => {
          run(stepCrushRate(number, track, d));
        }}
      />
      <Stepper
        name={
          <Choice
            label={`${track.name} のフィルター`}
            value={track.filter}
            options={FILTERS}
            onChange={(filter) => {
              run(setFilter(number, filter));
            }}
          />
        }
        label={`${track.name} のカットオフ`}
        value={formatHz(track.cutoff_hz)}
        onStep={(d) => {
          run(stepTrackCutoff(number, track, d));
        }}
      />
      <Stepper
        name="Reso"
        label={`${track.name} のレゾナンス`}
        value={formatResonance(track.resonance)}
        onStep={(d) => {
          run(stepTrackResonance(number, track, d));
        }}
      />
    </div>
  );
}
