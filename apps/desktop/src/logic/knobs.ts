// つまみの値を持つもの: デバイスと、センドと、ラックのチェーンとマクロと、オーディオクリップ。値の状態機械 (src/logic/hand.ts) は、ここを通して読み書きし、どれかを区別しない。
import type { Clip, ClipId, ClipSummary, Macro, Project, Rack, RackChain, TrackSend } from "../types";
import type { SentCommand } from "./action";
import { isClipKnob, isDeviceParam, type KnobParam } from "./chain";
import { chainKnobs, sendKnobs, withGains } from "./chainGain";
import { clipValue, mendsPlace, setClipValue, withClipValue } from "./clipKnobs";
import { clipIn, isNoteClip, soundClipIn } from "./clips";
import { findDevice, setParam, valueOf } from "./devices";
import { macroKnobs, withPositions, withTargets } from "./macroKnobs";
import { chainKey, clipKey, clipOwner, macroKey, sendKey, type Owner } from "./owner";
import { assetOf } from "./sampler";

/** 持ち主 1 つの、いまの値と、値を決める Command。 */
export interface Knobs {
  /** 数の値。その持ち主に無いパラメータなら undefined。 */
  read: (param: KnobParam) => number | undefined;
  set: (param: KnobParam, value: number) => SentCommand;
  /** 変わったと言える、いちばん小さい動き。無ければ、いくらでも細かい。 */
  least?: number;
  /** 値を決めると、ほかの値 (同じ範囲の反対の端) まで直してしまうか。はみ出した範囲を、ファイルの中に収めるとき。 */
  mends?: (param: KnobParam) => boolean;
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
    mends: (param) => isClipKnob(param) && mendsPlace(audio, frames, param),
  };
}

/** `project` の中の、いまのその持ち主。もう無ければ null。 */
export function findKnobs(project: Project, owner: Owner): Knobs | null {
  const clip = clipOwner(owner);
  if (clip !== null) return clipKnobs(project, clip);
  if (typeof owner === "string")
    return sendKnobs(project, owner) ?? chainKnobs(project, owner) ?? macroKnobs(project, owner);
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

/** 持ち主が、まだあるか。クリップは、中身を持っていなくても (別のクリップを開いた)、あればある。 */
export function isThere(project: Project, owner: Owner): boolean {
  const clip = clipOwner(owner);
  return clip === null ? findKnobs(project, owner) !== null : clipIn(project, clip) !== null;
}

/** 1 つの持ち主の、数の値の書き換え。 */
export interface Values {
  owner: Owner;
  values: readonly { param: KnobParam; value: number }[];
}

/**
 * `commands` が、1 つの持ち主の数の値を書き換えるだけのものなら、その値。`project` にまだ無いセンドへの `send_set` は、
 * 値の書き換えではなく、センドを足す操作。オーディオクリップの値は、ここへは来ない ({@link KnobAction} だけが作る)。
 */
export function valuesIn(commands: readonly SentCommand[], project: Project): Values | null {
  const found: { owner: Owner; param: KnobParam; value: number }[] = [];
  for (const command of commands) {
    if (command.type === "send_set") {
      const owner = sendKey(command.track.id, command.to.id);
      if (findKnobs(project, owner) === null) return null;
      found.push({ owner, param: "level_db", value: command.level_db });
    } else if (command.type === "rack_chain_set_gain")
      found.push({ owner: chainKey(command.chain.id), param: "level_db", value: command.gain_db });
    else if (command.type === "macro_set")
      found.push({ owner: macroKey(command.macro.id), param: "share", value: command.value });
    else if (command.type === "device_set_param" && typeof command.value === "number")
      found.push({ owner: command.device.id, param: command.param, value: command.value });
    else return null;
  }
  const [first] = found;
  if (first === undefined || found.some(({ owner }) => owner !== first.owner)) return null;
  return { owner: first.owner, values: found.map(({ param, value }) => ({ param, value })) };
}

/** `values` にする Command を、`project` の中身から作る。持ち主がもう無ければ null。 */
export function settingValues(project: Project, { owner, values }: Values): readonly SentCommand[] | null {
  const found = findKnobs(project, owner);
  return found && values.map(({ param, value }) => found.set(param, value));
}

/** `project` の値に、`set` (古い順) を重ねたもの。マクロを回せば、その先も動く。 */
export function withValues(project: Project, set: readonly Values[]): Project {
  if (set.length === 0) return project;
  const all = withTargets(project, set);
  const over = <T extends object>(owner: Owner, thing: T): T => ({
    ...thing,
    ...Object.fromEntries(
      all.flatMap((one) => (one.owner === owner ? one.values.map(({ param, value }) => [param, value]) : [])),
    ),
  });
  const touched = (owner: Owner) => all.some((one) => one.owner === owner);
  const overOpen = (clip: Clip): Clip => {
    const asset = isNoteClip(clip) || !touched(clipKey(clip.id)) ? null : assetOf(project, clip.audio.asset);
    if (isNoteClip(clip) || asset === null) return clip;
    const { frames } = asset.source;
    const values = all.flatMap((one) => (one.owner === clipKey(clip.id) ? one.values : []));
    const audio = values.reduce(
      (now, { param, value }) => (isClipKnob(param) ? withClipValue(now, frames, param, value) : now),
      clip.audio,
    );
    return { ...clip, audio };
  };
  // クリップの値を動かせるのは、開いているクリップだけ。スロットの絵も、同じ区間を見せる。
  const open = project.open && overOpen(project.open);
  const overClip = (clip: ClipSummary | null): ClipSummary | null => {
    if (clip === null || clip.id !== open?.id || isNoteClip(clip) || isNoteClip(open)) return clip;
    return { ...clip, audio: { ...clip.audio, region: open.audio.region } };
  };
  const gainOf = (chain: RackChain) => over(chainKey(chain.id), { level_db: chain.gain_db }).level_db;
  const positionIn = (macro: Macro) => over(macroKey(macro.id), { share: macro.value }).share;
  const overRacks = (racks: readonly Rack[] | undefined) => {
    const mixed = withGains(racks, gainOf);
    return withPositions(mixed ?? racks, positionIn) ?? mixed;
  };
  const tracks = project.tracks.map((track) => {
    const ownerOf = ({ to }: TrackSend) => sendKey(track.id, to);
    const devices = track.devices.some(({ id }) => touched(id));
    const sends = track.sends.some((send) => touched(ownerOf(send)));
    const clips = track.clips.some((clip) => clip !== null && touched(clipKey(clip.id)));
    const racks = overRacks(track.racks);
    if (!devices && !sends && !clips && !racks) return track;
    return {
      ...track,
      ...(racks && { racks }),
      clips: clips ? track.clips.map((clip) => overClip(clip)) : track.clips,
      devices: devices ? track.devices.map((device) => over(device.id, device)) : track.devices,
      sends: sends ? track.sends.map((send) => over(ownerOf(send), send)) : track.sends,
    };
  });
  const { devices } = project.master;
  const racks = overRacks(project.master.racks);
  const master =
    racks !== null || devices.some(({ id }) => touched(id))
      ? { ...project.master, devices: devices.map((device) => over(device.id, device)), ...(racks && { racks }) }
      : project.master;
  return { ...project, tracks, master, ...(open && { open }) };
}
