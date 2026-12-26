// つまみの値を持つもの: デバイスと、センドと、オーディオクリップ。値の状態機械 (src/logic/hand.ts) は、ここを通して読み書きし、どれかを区別しない。
import type { Clip, ClipId, DeviceId, Project, TrackId, TrackSend } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { gaugeOf, isClipKnob, isDeviceParam, type KnobParam } from "./chain";
import { clipValue, clipValueIn, setClipValue, withClipValue } from "./clipKnobs";
import { isNoteClip, soundClipIn } from "./clips";
import { findDevice, setParam, valueOf } from "./devices";
import { nudged } from "./paramValue";
import { setSend } from "./routing";
import { assetOf } from "./sampler";
import type { Direction } from "./trackCommands";

/** センドの名前 (`send:<送り元>:<宛先>`)。宛先 1 つにつき、センドは 1 つ。 */
export type SendKey = `send:${TrackId}:${TrackId}`;

/** オーディオクリップの名前。 */
export type ClipKey = `clip:${ClipId}`;

/** つまみの持ち主。文書の中で 1 つに決まる。 */
export type Owner = DeviceId | SendKey | ClipKey;

export const clipKey = (clip: ClipId): ClipKey => `clip:${clip}`;
/** `owner` がオーディオクリップなら、その ID。 */
export function clipOwner(owner: Owner): ClipId | null {
  const { id } = /^clip:(?<id>\d+)$/u.exec(String(owner))?.groups ?? {};
  return id === undefined ? null : Number(id);
}

export const sendKey = (from: TrackId, to: TrackId): SendKey => `send:${from}:${to}`;

/** 属性などに書いた持ち主の名前を読む。持ち主の名前でなければ null。 */
export function parseOwner(text: string): Owner | null {
  if (/^\d+$/u.test(text)) return Number(text);
  const { clip } = /^clip:(?<clip>\d+)$/u.exec(text)?.groups ?? {};
  if (clip !== undefined) return clipKey(Number(clip));
  const { from, to } = /^send:(?<from>\d+):(?<to>\d+)$/u.exec(text)?.groups ?? {};
  return from === undefined || to === undefined ? null : sendKey(Number(from), Number(to));
}

/** 持ち主 1 つの、いまの値と、値を決める Command。 */
export interface Knobs {
  /** 数の値。その持ち主に無いパラメータなら undefined。 */
  read: (param: KnobParam) => number | undefined;
  set: (param: KnobParam, value: number) => ScreenCommand;
  /** 変わったと言える、いちばん小さい動き。無ければ、いくらでも細かい。 */
  least?: number;
}

/** オーディオクリップのつまみ。 */
function clipKnobs(project: Project, id: ClipId): Knobs | null {
  const found = soundClipIn(project, id);
  if (found === null) return null;
  const { audio } = found.clip;
  const { frames } = found.asset.source;
  return {
    read: (param) => (isClipKnob(param) ? clipValue(audio, frames, param) : undefined),
    set: (param, value) => {
      if (!isClipKnob(param)) throw new Error(`${param} は、オーディオクリップの値ではありません`);
      return setClipValue(found, param, value);
    },
    least: 1 / frames,
  };
}

/** `project` の中の、いまのその持ち主。もう無ければ null。 */
export function findKnobs(project: Project, owner: Owner): Knobs | null {
  const clip = clipOwner(owner);
  if (clip !== null) return clipKnobs(project, clip);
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
        const value = isDeviceParam(param) ? valueOf(found.device, param) : undefined;
        return typeof value === "number" ? value : undefined;
      },
      set: (param, value) => {
        if (!isDeviceParam(param)) throw new Error(`${param} は、デバイスの値ではありません`);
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
    const inClip = clipValueIn(command, project);
    if (inClip !== null) found.push({ owner: clipKey(inClip.clip), param: inClip.param, value: inClip.value });
    else if (command.type === "send_set") {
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

/** `values` にする Command を、`project` の中身から作る。持ち主がもう無ければ null。 */
export function settingValues(project: Project, { owner, values }: Values): readonly ScreenCommand[] | null {
  const found = findKnobs(project, owner);
  return found && values.map(({ param, value }) => found.set(param, value));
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
  const overClip = (clip: Clip | null): Clip | null => {
    if (clip === null || isNoteClip(clip) || !touched(clipKey(clip.id))) return clip;
    const asset = assetOf(project, clip.audio.asset);
    if (asset === null) return clip;
    const { frames } = asset.source;
    const values = all.flatMap((one) => (one.owner === clipKey(clip.id) ? one.values : []));
    const audio = values.reduce(
      (now, { param, value }) => (isClipKnob(param) ? withClipValue(now, frames, param, value) : now),
      clip.audio,
    );
    return { ...clip, audio };
  };
  const tracks = project.tracks.map((track) => {
    const ownerOf = ({ to }: TrackSend) => sendKey(track.id, to);
    const devices = track.devices.some(({ id }) => touched(id));
    const sends = track.sends.some((send) => touched(ownerOf(send)));
    const clips = track.clips.some((clip) => clip !== null && touched(clipKey(clip.id)));
    if (!devices && !sends && !clips) return track;
    return {
      ...track,
      clips: clips ? track.clips.map((clip) => overClip(clip)) : track.clips,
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
    const next = now === undefined ? null : nudged(param, now, direction, fine, found?.least);
    return found === null || next === null ? null : found.set(param, next);
  };

/** 数の値を、既定値に戻す。持ち主がもう無ければ、何も送らない。 */
export const resetKnob =
  (owner: Owner, param: KnobParam): Intent =>
  (project) => {
    const { default: initial } = gaugeOf(param);
    return typeof initial === "number" ? (findKnobs(project, owner)?.set(param, initial) ?? null) : null;
  };
