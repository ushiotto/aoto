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
import type { MeterFeed } from "../hooks/useMeters";
import type { Track } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import { Stepper } from "./Stepper";
import { TrackMixer } from "./TrackMixer";
import type { Action } from "../logic/action";

interface Props {
  track: Track;
  meters: MeterFeed;
  /** このトラックのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  toggleChain: () => void;
}

/**
 * トラックの音作り (音源、Gain、歪み、ビットクラッシャー、フィルター) と、その下にミキサー。
 * それぞれ、チェーンの中で最初のその種類のデバイスを動かす。その種類のデバイスがなければ、その項目は出ない。
 */
export function TrackStrip({ track, meters, chained, run, toggleChain }: Props) {
  const { instrument, drive, crush, filter, gain } = chainOf(track);
  return (
    <div className={`strip ${track.role}`}>
      <div className="param">
        <span className="dim">{instrument ? "Src" : "Chain"}</span>
        {instrument && (
          <Choice
            label={`${track.name} の音源`}
            value={instrument.instrument}
            options={INSTRUMENTS}
            onChange={(value) => {
              run(setInstrument(track, instrument, value));
            }}
          />
        )}
        <OpButton
          operation="chain_open"
          className="switch"
          aria-label={`${track.name} のデバイスチェーン`}
          aria-pressed={chained}
          title={chained ? "デバイスチェーンを閉じる" : "デバイスチェーンを開く"}
          onClick={toggleChain}
        >
          FX
        </OpButton>
      </div>
      {gain && (
        <Stepper
          operation="device_param"
          name="Gain"
          label={`${track.name} のGain`}
          value={formatDb(gain.gain_db)}
          hot={gain.gain_db > 0}
          onStep={(d) => {
            run(stepGain(track, gain, d));
          }}
        />
      )}
      {drive && (
        <Stepper
          operation="device_param"
          name={
            <Choice
              label={`${track.name} の歪みの種類`}
              value={drive.distortion}
              options={DISTORTIONS}
              onChange={(value) => {
                run(setDistortion(track, drive, value));
              }}
            />
          }
          label={`${track.name} のDrive`}
          value={formatDb(drive.drive_db)}
          hot={drive.drive_db > 0}
          onStep={(d) => {
            run(stepDrive(track, drive, d));
          }}
        />
      )}
      {crush && <CrushSteppers track={track} crush={crush} run={run} />}
      {filter && <FilterSteppers track={track} filter={filter} run={run} />}
      <TrackMixer track={track} meters={meters} run={run} />
    </div>
  );
}

interface DeviceProps {
  /** デバイスが入っているトラック (名前は、ボタンの読み上げに使う) */
  track: Track;
  run: (action: Action) => void;
}

/** ビットクラッシャー: ビット数とレート。 */
function CrushSteppers({ track, crush, run }: DeviceProps & { crush: Placed<"crush"> }) {
  return (
    <>
      <Stepper
        operation="device_param"
        name="Bits"
        label={`${track.name} のビット数`}
        value={formatBits(crush.crush_bits)}
        hot={crush.crush_bits > 0}
        onStep={(d) => {
          run(stepCrushBits(track, crush, d));
        }}
      />
      <Stepper
        operation="device_param"
        name="Rate"
        label={`${track.name} のクラッシャーのレート`}
        value={formatRate(crush.crush_rate_hz)}
        hot={crush.crush_rate_hz > 0}
        onStep={(d) => {
          run(stepCrushRate(track, crush, d));
        }}
      />
    </>
  );
}

/** フィルター: 種類、カットオフ、レゾナンス。 */
function FilterSteppers({ track, filter, run }: DeviceProps & { filter: Placed<"filter"> }) {
  return (
    <>
      <Stepper
        operation="device_param"
        name={
          <Choice
            label={`${track.name} のフィルター`}
            value={filter.filter}
            options={FILTERS}
            onChange={(value) => {
              run(setFilter(track, filter, value));
            }}
          />
        }
        label={`${track.name} のカットオフ`}
        value={formatHz(filter.cutoff_hz)}
        onStep={(d) => {
          run(stepTrackCutoff(track, filter, d));
        }}
      />
      <Stepper
        operation="device_param"
        name="Reso"
        label={`${track.name} のレゾナンス`}
        value={formatResonance(filter.resonance)}
        onStep={(d) => {
          run(stepTrackResonance(track, filter, d));
        }}
      />
    </>
  );
}
