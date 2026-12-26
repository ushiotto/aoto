// つまみの値を持つもの: デバイスと、センド。値の状態機械 (src/logic/hand.ts) は、ここを通して読み書きし、どちらかを区別しない。
import type { DeviceId, Project, TrackId, TrackSend } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { gaugeOf, type KnobParam } from "./chain";
import { findDevice, setParam, valueOf } from "./devices";
import { nudged } from "./paramValue";
import { setSend } from "./routing";
import type { Direction } from "./trackCommands";

/** センドの名前 (`send:<送り元>:<宛先>`)。宛先 1 つにつき、センドは 1 つ。 */
export type SendKey = `send:${TrackId}:${TrackId}`;

/** つまみの持ち主。文書の中で 1 つに決まる。 */
export type Owner = DeviceId | SendKey;

export const sendKey = (from: TrackId, to: TrackId): SendKey => `send:${from}:${to}`;

/** 属性などに書いた持ち主の名前を読む。持ち主の名前でなければ null。 */
export function parseOwner(text: string): Owner | null {
  if (/^\d+$/u.test(text)) return Number(text);
  const { from, to } = /^send:(?<from>\d+):(?<to>\d+)$/u.exec(text)?.groups ?? {};
  return from === undefined || to === undefined ? null : sendKey(Number(from), Number(to));
}

/** 持ち主 1 つの、いまの値と、値を決める Command。 */
export interface Knobs {
  /** 数の値。その持ち主に無いパラメータなら undefined。 */
  read: (param: KnobParam) => number | undefined;
  set: (param: KnobParam, value: number) => ScreenCommand;
}

/** `project` の中の、いまのその持ち主。もう無ければ null。 */
export function findKnobs(project: Project, owner: Owner): Knobs | null {
  if (typeof owner === "string") {
    for (const track of project.tracks) {
      const send = track.sends.find(({ to }) => sendKey(track.id, to) === owner);
      if (send !== undefined)
        return {
          read: (param) => (param === "level_db" ? send.level_db : undefined),
          set: (_param, value) => setSend(track.id, send.to, value),
        };
    }
    return null;
  }
  const found = findDevice(project, owner);
  return (
    found && {
      read: (param) => {
        const value = param === "level_db" ? undefined : valueOf(found.device, param);
        return typeof value === "number" ? value : undefined;
      },
      set: (param, value) => {
        if (param === "level_db") throw new Error("level_db は、センドの値です");
        return setParam(found.host, found.device, param, value);
      },
    }
  );
}

/** 1 つの持ち主の、数の値の書き換え。 */
export interface Values {
  owner: Owner;
  values: readonly { param: KnobParam; value: number }[];
}

/**
 * `commands` が、1 つの持ち主の数の値を書き換えるだけのものなら、その値。`project` にまだ無いセンドへの `send_set` は、
 * 値の書き換えではなく、センドを足す操作。
 */
export function valuesIn(commands: readonly ScreenCommand[], project: Project): Values | null {
  const found: { owner: Owner; param: KnobParam; value: number }[] = [];
  for (const command of commands) {
    if (command.type === "send_set") {
      const owner = sendKey(command.track.id, command.to.id);
      if (findKnobs(project, owner) === null) return null;
      found.push({ owner, param: "level_db", value: command.level_db });
    } else if (command.type === "device_set_param" && typeof command.value === "number")
      found.push({ owner: command.device.id, param: command.param, value: command.value });
    else return null;
  }
  const [first] = found;
  if (first === undefined || found.some(({ owner }) => owner !== first.owner)) return null;
  return { owner: first.owner, values: found.map(({ param, value }) => ({ param, value })) };
}

/** `project` の値に、`all` (古い順) を重ねたもの。 */
export function withValues(project: Project, all: readonly Values[]): Project {
  if (all.length === 0) return project;
  const over = <T extends object>(owner: Owner, thing: T): T => ({
    ...thing,
    ...Object.fromEntries(
      all.flatMap((one) => (one.owner === owner ? one.values.map(({ param, value }) => [param, value]) : [])),
    ),
  });
  const touched = (owner: Owner) => all.some((one) => one.owner === owner);
  const tracks = project.tracks.map((track) => {
    const ownerOf = ({ to }: TrackSend) => sendKey(track.id, to);
    const devices = track.devices.some(({ id }) => touched(id));
    const sends = track.sends.some((send) => touched(ownerOf(send)));
    if (!devices && !sends) return track;
    return {
      ...track,
      devices: devices ? track.devices.map((device) => over(device.id, device)) : track.devices,
      sends: sends ? track.sends.map((send) => over(ownerOf(send), send)) : track.sends,
    };
  });
  const { devices } = project.master;
  const master = devices.some(({ id }) => touched(id))
    ? { ...project.master, devices: devices.map((device) => over(device.id, device)) }
    : project.master;
  return { ...project, tracks, master };
}

/** 数の値を、いまの値から 1 刻み動かす。持ち主がもう無ければ・端なら、何も送らない。 */
export const stepKnob =
  (owner: Owner, param: KnobParam, direction: Direction, fine: boolean): Intent =>
  (project) => {
    const found = findKnobs(project, owner);
    const now = found?.read(param);
    const next = now === undefined ? null : nudged(param, now, direction, fine);
    return found === null || next === null ? null : found.set(param, next);
  };

/** 数の値を、既定値に戻す。持ち主がもう無ければ、何も送らない。 */
export const resetKnob =
  (owner: Owner, param: KnobParam): Intent =>
  (project) => {
    const { default: initial } = gaugeOf(param);
    return typeof initial === "number" ? (findKnobs(project, owner)?.set(param, initial) ?? null) : null;
  };
