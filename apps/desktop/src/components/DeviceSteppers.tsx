import type { Action } from "../logic/action";
import type { Chain, Placed } from "../logic/chain";
import { paramTarget } from "../logic/mapTargets";
import { formatHz } from "../logic/sound";
import {
  DISTORTIONS,
  FILTERS,
  formatBits,
  formatDb,
  formatRate,
  formatResonance,
  setDistortion,
  setFilter,
  stepCrushBits,
  stepCrushRate,
  stepDrive,
  stepGain,
  stepTrackCutoff,
  stepTrackResonance,
} from "../logic/trackCommands";
import type { Track } from "../types";
import { Choice } from "./Choice";
import { HeardStepper } from "./HeardStepper";

interface DeviceProps {
  /** デバイスが入っているトラック (名前は、ボタンの読み上げに使う) */
  track: Track;
  run: (action: Action) => void;
}

/** 帯に出るデバイスの項目。チェーンに無い種類のものは出ない。別のデバイスに替わったら作り直す: 開いた選択欄で、替わったほうの値を変えない。 */
export function DeviceSteppers({ track, chain, run }: DeviceProps & { chain: Chain }) {
  const { drive, crush, filter, gain } = chain;
  return (
    <>
      {gain && (
        <HeardStepper
          key={`gain ${gain.id}`}
          operation="device_param"
          name="Gain"
          label={`${track.name} のGain`}
          value={gain.gain_db}
          show={formatDb}
          map={paramTarget(track, gain, "gain_db")}
          warns
          onStep={(d) => {
            run(stepGain(track, gain, d));
          }}
        />
      )}
      {drive && (
        <HeardStepper
          key={`drive ${drive.id}`}
          operation="device_param"
          name={
            <Choice
              label={`${track.name} の歪みの種類`}
              value={drive.distortion}
              map={paramTarget(track, drive, "distortion")}
              options={DISTORTIONS}
              onChange={(value) => {
                run(setDistortion(track, drive, value));
              }}
            />
          }
          label={`${track.name} のDrive`}
          value={drive.drive_db}
          show={formatDb}
          map={paramTarget(track, drive, "drive_db")}
          warns
          onStep={(d) => {
            run(stepDrive(track, drive, d));
          }}
        />
      )}
      {crush && <CrushSteppers key={`crush ${crush.id}`} track={track} crush={crush} run={run} />}
      {filter && <FilterSteppers key={`filter ${filter.id}`} track={track} filter={filter} run={run} />}
    </>
  );
}

/** ビットクラッシャー: ビット数とレート。 */
function CrushSteppers({ track, crush, run }: DeviceProps & { crush: Placed<"crush"> }) {
  return (
    <>
      <HeardStepper
        operation="device_param"
        name="Bits"
        label={`${track.name} のビット数`}
        value={crush.crush_bits}
        show={formatBits}
        map={paramTarget(track, crush, "crush_bits")}
        warns
        onStep={(d) => {
          run(stepCrushBits(track, crush, d));
        }}
      />
      <HeardStepper
        operation="device_param"
        name="Rate"
        label={`${track.name} のクラッシャーのレート`}
        value={crush.crush_rate_hz}
        show={formatRate}
        map={paramTarget(track, crush, "crush_rate_hz")}
        warns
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
      <HeardStepper
        operation="device_param"
        name={
          <Choice
            label={`${track.name} のフィルター`}
            value={filter.filter}
            map={paramTarget(track, filter, "filter")}
            options={FILTERS}
            onChange={(value) => {
              run(setFilter(track, filter, value));
            }}
          />
        }
        label={`${track.name} のカットオフ`}
        value={filter.cutoff_hz}
        show={formatHz}
        map={paramTarget(track, filter, "cutoff_hz")}
        onStep={(d) => {
          run(stepTrackCutoff(track, filter, d));
        }}
      />
      <HeardStepper
        operation="device_param"
        name="Reso"
        label={`${track.name} のレゾナンス`}
        value={filter.resonance}
        show={formatResonance}
        map={paramTarget(track, filter, "resonance")}
        onStep={(d) => {
          run(stepTrackResonance(track, filter, d));
        }}
      />
    </>
  );
}
