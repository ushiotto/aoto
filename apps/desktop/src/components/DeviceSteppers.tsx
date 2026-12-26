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
import { Stepper } from "./Stepper";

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
        <Stepper
          key={`gain ${gain.id}`}
          operation="device_param"
          name="Gain"
          label={`${track.name} のGain`}
          value={formatDb(gain.gain_db)}
          map={paramTarget(track, gain, "gain_db")}
          hot={gain.gain_db > 0}
          onStep={(d) => {
            run(stepGain(track, gain, d));
          }}
        />
      )}
      {drive && (
        <Stepper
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
          value={formatDb(drive.drive_db)}
          map={paramTarget(track, drive, "drive_db")}
          hot={drive.drive_db > 0}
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
      <Stepper
        operation="device_param"
        name="Bits"
        label={`${track.name} のビット数`}
        value={formatBits(crush.crush_bits)}
        map={paramTarget(track, crush, "crush_bits")}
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
        map={paramTarget(track, crush, "crush_rate_hz")}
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
            map={paramTarget(track, filter, "filter")}
            options={FILTERS}
            onChange={(value) => {
              run(setFilter(track, filter, value));
            }}
          />
        }
        label={`${track.name} のカットオフ`}
        value={formatHz(filter.cutoff_hz)}
        map={paramTarget(track, filter, "cutoff_hz")}
        onStep={(d) => {
          run(stepTrackCutoff(track, filter, d));
        }}
      />
      <Stepper
        operation="device_param"
        name="Reso"
        label={`${track.name} のレゾナンス`}
        value={formatResonance(filter.resonance)}
        map={paramTarget(track, filter, "resonance")}
        onStep={(d) => {
          run(stepTrackResonance(track, filter, d));
        }}
      />
    </>
  );
}
