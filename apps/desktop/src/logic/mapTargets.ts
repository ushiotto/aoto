// MIDI の割り当ての先: 画面の部品が名乗る名前と、割り当てられるもののすべて。React にも Tauri にも依存しない。
// ここの `{ type: "clip_launch", … }` は、先の名前で、アプリに送る操作ではない (src/test/parity.test.ts は、ここを数えない)。
import { hasClips, takesNotes } from "./clips";
import type { DeviceId, MacroId, Mapping, MapTarget, ParamId, Project, SceneId, TrackId } from "../types";
import { KIND_NAMES, paramsOf } from "./devices";
import { macroViews } from "./macros";
import { hostsOf, pointAt } from "./host";
import type { HostId } from "./slots";
import type { OperationId } from "./keymap";
import { targetText } from "./mapWords";
import { labelsOf } from "./routing";

interface Id<T> {
  id: T;
}

/** 割り当ての先。画面からは、ID でしか指さない。 */
export type ScreenTarget = MapTarget<Id<TrackId>, Id<DeviceId>, Id<SceneId>, Id<MacroId>>;
/** プロジェクトに入っている、割り当ての先。 */
export type MappedTarget = Mapping["target"];

/** 割り当てられるものと、それをする画面の操作。先の種類を足したら、ここに書くまで型が通らない。 */
export const MAPPED_OPERATIONS: Readonly<Record<MappedTarget["type"], OperationId>> = {
  device_param: "device_param",
  track_mix: "track_mix",
  send_level: "send_add",
  master_volume: "master_volume",
  macro: "param_step_up",
  clip_launch: "slot_click",
  scene_launch: "scene_launch",
  track_stop: "slot_click",
  play_stop: "play_stop",
  transport_start: "transport_start",
  transport_stop: "transport_stop",
  track_arm: "track_arm",
  track_mute: "track_mute",
  track_solo: "track_solo",
  track_off: "track_off",
};

/** 部品が、割り当ての先としての自分の名前を書く属性。 */
export const MAP_ATTRIBUTE = "data-map";

/** 部品に付ける属性。割り当てるあいだに押すと、この先が選ばれる (src/hooks/useMapping.ts)。割り当てられない部品なら、何も付けない。 */
export const mappable = (target: ScreenTarget | undefined): { [MAP_ATTRIBUTE]?: string } =>
  target === undefined ? {} : { [MAP_ATTRIBUTE]: targetText(target) };

/** プロジェクトの中の先を、画面からの指し方にする。 */
export function pointing(target: MappedTarget): ScreenTarget {
  switch (target.type) {
    case "device_param":
      return { ...target, track: pointAt(target.track), device: { id: target.device } };
    case "macro":
      return { ...target, track: pointAt(target.track), macro: { id: target.macro } };
    case "send_level":
      return { ...target, track: { id: target.track }, to: { id: target.to } };
    case "clip_launch":
      return { ...target, track: { id: target.track }, scene: { id: target.scene } };
    case "scene_launch":
      return { ...target, scene: { id: target.scene } };
    case "track_mix":
      return { ...target, track: { id: target.track } };
    case "track_stop":
      return { type: target.type, track: { id: target.track } };
    case "track_arm":
      return { type: target.type, track: { id: target.track } };
    case "track_mute":
      return { type: target.type, track: { id: target.track } };
    case "track_solo":
      return { type: target.type, track: { id: target.track } };
    case "track_off":
      return { type: target.type, track: { id: target.track } };
    case "master_volume":
    case "play_stop":
    case "transport_start":
    case "transport_stop":
      return target;
    default:
      return target satisfies never;
  }
}

/** 割り当てられる先 1 つと、その名前。 */
export interface Mappable {
  target: MappedTarget;
  label: string;
}

const TRANSPORT = [
  { target: { type: "play_stop" }, label: "再生・停止の切り替え" },
  { target: { type: "transport_start" }, label: "再生" },
  { target: { type: "transport_stop" }, label: "停止" },
  { target: { type: "master_volume" }, label: "マスターの音量" },
] as const satisfies readonly Mappable[];

/** いまのプロジェクトで割り当てられる先のすべて。名前 (CLI の書き方) で引く。 */
export function mappables(project: Project): ReadonlyMap<string, Mappable> {
  const names = labelsOf(project.tracks);
  const nameOf = (track: TrackId) => names.get(track) ?? "";
  const found: Mappable[] = [...TRANSPORT];
  for (const track of project.tracks) {
    const { id } = track;
    const name = nameOf(id);
    found.push(
      { target: { type: "track_mix", track: id, param: "volume_db" }, label: `${name} · 音量` },
      { target: { type: "track_mix", track: id, param: "pan" }, label: `${name} · パン` },
      { target: { type: "track_mute", track: id }, label: `${name} · ミュート` },
      { target: { type: "track_solo", track: id }, label: `${name} · ソロ` },
      { target: { type: "track_off", track: id }, label: `${name} · オフ` },
    );
    for (const send of track.sends)
      found.push({ target: { type: "send_level", track: id, to: send.to }, label: `${name} → ${nameOf(send.to)}` });
    // 弾いて鳴らせるのは、音源のあるトラックだけ。
    if (takesNotes(track)) found.push({ target: { type: "track_arm", track: id }, label: `${name} · R` });
    if (!hasClips(track)) continue;
    found.push({ target: { type: "track_stop", track: id }, label: `${name} · クリップを止める` });
    for (const scene of project.scenes)
      found.push({ target: { type: "clip_launch", track: id, scene: scene.id }, label: `${name} · ${scene.name}` });
  }
  for (const host of hostsOf(project)) {
    const { id: track, name, devices, racks = [] } = host;
    for (const [index, device] of devices.entries())
      for (const { id: param, label } of paramsOf(device.kind))
        found.push({
          target: { type: "device_param", track, device: device.id, param },
          label: `${track === "master" ? name : nameOf(track)} · ${index + 1} ${KIND_NAMES[device.kind]} · ${label}`,
        });
    const own = { ...host, name: track === "master" ? name : nameOf(track) };
    for (const [index, rack] of racks.entries())
      for (const { macro, label } of macroViews(own, index + 1, rack))
        found.push({ target: { type: "macro", track, macro: macro.id }, label });
  }
  for (const scene of project.scenes)
    found.push({ target: { type: "scene_launch", scene: scene.id }, label: `シーン ${scene.name}` });
  return new Map(found.map((one) => [targetText(pointing(one.target)), one]));
}

/** 割り当てる先が、まだあるか。 */
export const isMappable = (project: Project, target: Parameters<typeof targetText>[0]): boolean =>
  mappables(project).has(targetText(target));

/** 選んだ先。`name` は、部品が名乗っている名前 ({@link MAP_ATTRIBUTE})。もう無ければ null。 */
export function chosenTarget(project: Project, name: string): ScreenTarget | null {
  const found = mappables(project).get(name);
  return found === undefined ? null : pointing(found.target);
}

/** 画面に、押せる部品のない先 (トラックごとの停止と、再生・停止の切り替え)。一覧から選ぶ。 */
export const unseenTargets = (project: Project): (readonly [string, string])[] =>
  Array.from(mappables(project)).flatMap(([name, { target, label }]) =>
    target.type === "play_stop" || target.type === "track_stop" ? [[name, label] as const] : [],
  );

/** 部品に付ける属性: スロット。空のスロットなら、押したときと同じく、そのトラックを止める。 */
export const mapSlot = (track: TrackId, scene: SceneId) =>
  mappable({ type: "clip_launch", track: { id: track }, scene: { id: scene } });
export const mapScene = (scene: SceneId) => mappable({ type: "scene_launch", scene: { id: scene } });
export const MAP_START = mappable({ type: "transport_start" });
export const MAP_STOP = mappable({ type: "transport_stop" });
/** デバイスのパラメータの、先としての名前。 */
export const paramTarget = (host: Id<HostId>, device: Id<DeviceId>, param: ParamId): ScreenTarget => ({
  type: "device_param",
  track: pointAt(host.id),
  device: { id: device.id },
  param,
});
/** マクロのつまみの、先としての名前。 */
export const macroTarget = (host: Id<HostId>, macro: Id<MacroId>): ScreenTarget => ({
  type: "macro",
  track: pointAt(host.id),
  macro: { id: macro.id },
});
