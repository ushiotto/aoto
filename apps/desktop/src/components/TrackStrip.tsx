import { chainOf, type Placed } from "../logic/chain";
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

/**
 * トラックの音作り: 音源、Gain、歪み、ビットクラッシャー、フィルター。
 * それぞれ、チェーンの中で最初のその種類のデバイスを動かす。その種類のデバイスがなければ、その項目は出ない。
 */
export function TrackStrip({ track, number, run }: Props) {
  const { instrument, drive, crush, filter, gain } = chainOf(track);
  return (
    <div className="strip">
      {instrument && (
        <div className="param">
          <span className="dim">Src</span>
          <Choice
            label={`${track.name} の音源`}
            value={instrument.instrument}
            options={INSTRUMENTS}
            onChange={(value) => {
              run(setInstrument(number, instrument, value));
            }}
          />
        </div>
      )}
      {gain && (
        <Stepper
          name="Gain"
          label={`${track.name} のGain`}
          value={formatDb(gain.gain_db)}
          hot={gain.gain_db > 0}
          onStep={(d) => {
            run(stepGain(number, gain, d));
          }}
        />
      )}
      {drive && (
        <Stepper
          name={
            <Choice
              label={`${track.name} の歪みの種類`}
              value={drive.distortion}
              options={DISTORTIONS}
              onChange={(value) => {
                run(setDistortion(number, drive, value));
              }}
            />
          }
          label={`${track.name} のDrive`}
          value={formatDb(drive.drive_db)}
          hot={drive.drive_db > 0}
          onStep={(d) => {
            run(stepDrive(number, drive, d));
          }}
        />
      )}
      {crush && <CrushSteppers name={track.name} number={number} crush={crush} run={run} />}
      {filter && <FilterSteppers name={track.name} number={number} filter={filter} run={run} />}
    </div>
  );
}

interface DeviceProps {
  /** トラックの名前 (ボタンの読み上げに使う) */
  name: string;
  /** トラック番号 (1 始まり) */
  number: number;
  run: (command: Command) => void;
}

/** ビットクラッシャー: ビット数とレート。 */
function CrushSteppers({ name, number, crush, run }: DeviceProps & { crush: Placed<"crush"> }) {
  return (
    <>
      <Stepper
        name="Bits"
        label={`${name} のビット数`}
        value={formatBits(crush.crush_bits)}
        hot={crush.crush_bits > 0}
        onStep={(d) => {
          run(stepCrushBits(number, crush, d));
        }}
      />
      <Stepper
        name="Rate"
        label={`${name} のクラッシャーのレート`}
        value={formatRate(crush.crush_rate_hz)}
        hot={crush.crush_rate_hz > 0}
        onStep={(d) => {
          run(stepCrushRate(number, crush, d));
        }}
      />
    </>
  );
}

/** フィルター: 種類、カットオフ、レゾナンス。 */
function FilterSteppers({ name, number, filter, run }: DeviceProps & { filter: Placed<"filter"> }) {
  return (
    <>
      <Stepper
        name={
          <Choice
            label={`${name} のフィルター`}
            value={filter.filter}
            options={FILTERS}
            onChange={(value) => {
              run(setFilter(number, filter, value));
            }}
          />
        }
        label={`${name} のカットオフ`}
        value={formatHz(filter.cutoff_hz)}
        onStep={(d) => {
          run(stepTrackCutoff(number, filter, d));
        }}
      />
      <Stepper
        name="Reso"
        label={`${name} のレゾナンス`}
        value={formatResonance(filter.resonance)}
        onStep={(d) => {
          run(stepTrackResonance(number, filter, d));
        }}
      />
    </>
  );
}
