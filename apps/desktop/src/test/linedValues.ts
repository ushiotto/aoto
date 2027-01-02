// 線で動かせる値のすべてと、それが並ぶトラック。値は Rust の表 (PARAMETERS) から読む。
import type { Gauged } from "../logic/chain";
import { applies } from "../logic/devices";
import { positionOf, valueAt } from "../logic/paramValue";
import { MIX_PARAMETERS, PARAMETERS } from "../parameters";
import type { Device, Instrument, MovingTarget, ParamValue } from "../types";
import * as fixtures from "./deviceFixtures";
import { fullChain, track } from "./fixtures";
import { present } from "./present";
import { chainOfRack, macroOf, rackOf } from "./rackFixtures";

/** 線で動かせるもの 1 つ。 */
export interface Lined {
  target: MovingTarget;
  /** 数なら、目盛り。選ぶものなら null。 */
  param: Gauged | null;
  stored: ParamValue;
  heard: ParamValue;
}

/** 線で動かせる値のあるデバイス。種類を足すと、ここに足すまで、heardFields.test.tsx が落ちる。 */
const { instrument, drive, crush, filter, gain } = fullChain({ drive_db: 6, crush_bits: 8, crush_rate_hz: 8000 });
export const DEVICES: readonly Device[] = [
  instrument,
  drive,
  crush,
  filter,
  gain,
  fixtures.eqDevice(),
  fixtures.saturatorDevice(),
  fixtures.limiterDevice(),
  fixtures.compressorDevice(),
  fixtures.delayDevice(),
  fixtures.reverbDevice(),
  fixtures.chorusDevice(),
];
const MACRO = 80;
export const lineHost = (source: Instrument) =>
  track({
    devices: DEVICES.map((one) => (one.kind === "instrument" ? { ...one, instrument: source } : one)),
    sends: [{ to: 20, level_db: -12, pre: false }],
    racks: [{ ...rackOf(70, chainOfRack(71, [gain.id])), macros: [macroOf(MACRO, [], { name: "Push", value: 0.1 })] }],
  });

/** しまってある値から離れた、つまみの位置の値。 */
const away = (param: Gauged, stored: number) => valueAt(param, positionOf(param, stored) > 0.5 ? 0.25 : 0.7, false);

export const DRIVABLE = PARAMETERS.filter(({ automation }) => automation !== "never");

/** `device` の、線で動かせる値のすべて。 */
export function linedOn(device: Device): readonly Lined[] {
  const values: Readonly<Record<string, unknown>> = device;
  return DRIVABLE.filter((one) => one.device === device.kind && applies(device, one.id)).map(({ id, range }) => {
    const target: MovingTarget = { track: 10, target: { type: "device_param", device: device.id, param: id } };
    if ("choices" in range) {
      const stored = present(range.choices.find((one) => one === values[id]));
      return { target, param: null, stored, heard: present(range.choices.find((one) => one !== stored)) };
    }
    const stored = Number(values[id]);
    return { target, param: id, stored, heard: away(id, stored) };
  });
}

/** デバイスのほか: ストリップ、マスターの音量、マクロ。 */
export const STRIPS: readonly Lined[] = [
  ...Object.values(MIX_PARAMETERS).map(({ id }): Lined => {
    const param = id === "pan" ? id : "level_db";
    return { target: { track: 10, target: { type: "track_mix", param: id } }, param, stored: 0, heard: away(param, 0) };
  }),
  {
    target: { track: "master", target: { type: "track_mix", param: "volume_db" } },
    param: "level_db",
    stored: 0,
    heard: -20,
  },
  { target: { track: 10, target: { type: "macro", macro: MACRO } }, param: "share", stored: 0.1, heard: 0.7 },
];
export const SEND: Lined = {
  target: { track: 10, target: { type: "send_level", to: 20 } },
  param: "level_db",
  stored: -12,
  heard: -40,
};

/** 開いて見る面: デバイス 1 つずつ。音源は、線で動かせる値のある種類ごと。 */
const SOURCES: readonly Instrument[] = ["fm", "wavetable", "analog"];
export const FACES = DEVICES.flatMap((device, at) => {
  const face = (source: Instrument, name: string) => ({ source, name, at });
  return device.kind === "instrument" ? SOURCES.map((one) => face(one, one)) : [face("saw", device.kind)];
});
export const faceDevice = ({ source, at }: { source: Instrument; at: number }) => present(lineHost(source).devices[at]);
