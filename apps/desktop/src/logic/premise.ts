// 送る依頼が、対象について当てにしていること。押したときに見ていた中身と、送る直前の中身を、ID で突き合わせる。
//
// 続けて押した操作は、前の自分の依頼が通ったあとの中身へ送られる (src/logic/outbox.ts)。revision は合っているので、アプリは
// 断らない。だが、前の依頼が対象そのものを変えていたら (消した、中身を入れ替えた)、見て押したものとは違う操作になる。
// だから Command の種類ごとに、何を当てにしているかをここに書く。種類を足したら、書くまで型が通らない。
import type { Project, Request, Track, View } from "../types";
import type { ScreenCommand } from "./action";
import { mappables } from "./mapTargets";
import { targetText } from "./mapWords";
import { believedOf, commandsRequest } from "./request";
import { insideOf, keyOf } from "./routing";

/** 押したときに見ていた中身 (`seen`) と、送る直前の中身 (`now`)。 */
interface Between {
  seen: Project;
  now: Project;
}

/** 当てにしていることが、送る直前にも成り立つか。 */
type Premise<C> = (command: C, between: Between) => boolean;

interface Id {
  id: number;
}

const trackIn = (project: Project, { id }: Id): Track | undefined => project.tracks.find((track) => track.id === id);
const trackThere: Premise<{ track: Id }> = ({ track }, { now }) => trackIn(now, track) !== undefined;
const deviceThere: Premise<{ track: Id; device: Id }> = ({ track, device }, { now }) =>
  trackIn(now, track)?.devices.some(({ id }) => id === device.id) === true;

type InSlot = Pick<Extract<ScreenCommand, { type: "clip_launch" }>, "track" | "scene">;
/** そのスロットのクリップ。空なら null、スロットが無ければ undefined。 */
function clipIn(project: Project, { track, scene }: InSlot) {
  const clips = trackIn(project, track)?.clips;
  if ("clip" in scene) return clips?.find((clip) => clip?.id === scene.clip);
  return clips?.[project.scenes.findIndex(({ id }) => id === scene.id)];
}
/** スロットにあるものが、見ていたものと同じ。 */
const sameClip: Premise<InSlot> = (at, { seen, now }) => {
  const clip = clipIn(now, at);
  return clip !== undefined && clip?.id === clipIn(seen, at)?.id;
};
const noteThere: Premise<InSlot & { note: Id }> = (at, { now }) =>
  clipIn(now, at)?.notes.some(({ id }) => id === at.note.id) === true;

const sendIn = (project: Project, track: Id, to: Id) =>
  trackIn(project, track)?.sends.find((send) => send.to === to.id);
const sendThere: Premise<{ track: Id; to: Id }> = ({ track, to }, { now }) => sendIn(now, track, to) !== undefined;

const mappingThere: Premise<{ mapping: Id }> = ({ mapping }, { now }) =>
  now.mappings?.some(({ id }) => id === mapping.id) === true;

const contentOf = (project: Project, { id }: Id) =>
  project.assets?.find((asset) => asset.id === id)?.source.content.sha256;

/** 一緒に消える中身。 */
const members = (project: Project, { id }: Id) => keyOf(insideOf(project.tracks, id).map(({ track }) => track));

/** `command` が当てにしていることが、送る直前にも成り立つか。種類を足すと、ここに書くまで型が通らない。 */
function holds(command: ScreenCommand, between: Between): boolean {
  const { seen, now } = between;
  switch (command.type) {
    case "track_rename":
    case "track_set_mix":
    case "track_set_mute":
    case "track_set_solo":
    case "track_set_arm":
    case "track_stop":
    case "track_stop_now":
    case "device_insert":
    case "track_clear_sample":
      return trackThere(command, between);
    case "track_set_sample":
      // 選んだ音声ファイルが、まだあり、中身も見ていたもの。
      return (
        trackThere(command, between) &&
        contentOf(now, command.asset) !== undefined &&
        contentOf(now, command.asset) === contentOf(seen, command.asset)
      );
    case "track_remove":
      // 一緒に消える中身が、確かめたものと 1 本ずつ同じ。
      return trackThere(command, between) && members(now, command.track) === members(seen, command.track);
    case "track_set_output":
      return trackThere(command, between) && (command.group === null || trackIn(now, command.group) !== undefined);
    case "send_set":
      // 見ていたセンドの量を変えるなら、まだある。無かったところに足すなら、まだ無い。
      return (
        trackThere(command, between) &&
        trackIn(now, command.to) !== undefined &&
        sendThere(command, between) === sendThere(command, { seen, now: seen })
      );
    case "send_set_pre":
    case "send_remove":
      return sendThere(command, between);
    case "device_remove":
    case "device_move":
    case "device_set_bypass":
    case "device_set_param":
      return deviceThere(command, between);
    case "scene_launch":
      return now.scenes.some(({ id }) => id === command.scene.id);
    case "clip_set":
    case "clip_clear":
    case "clip_set_length":
    case "clip_launch":
    case "clip_set_launch_mode":
    case "clip_set_launch_quantize":
    case "clip_set_follow":
    case "clip_clear_follow":
    case "note_add":
    case "notes_clear":
      // フォローアクションの移る先は、送る直前の中身から選ぶ (src/logic/follow.ts)。
      return sameClip(command, between);
    case "note_remove":
    case "note_move":
    case "note_set_length":
    case "note_set_velocity":
      return noteThere(command, between);
    case "mapping_add":
      return mappables(now).has(targetText(command.target));
    case "mapping_set_source":
    case "mapping_set_range":
    case "mapping_remove":
      return mappingThere(command, between);
    // 何も指さない操作。asset_* は、画面からは送らない (src/cliOnly.ts)。
    case "track_add":
    case "return_add":
    case "group_add":
    case "scene_add":
    case "tempo_set":
    case "time_signature_set":
    case "loop_set":
    case "loop_set_enabled":
    case "punch_set":
    case "punch_set_enabled":
    case "metronome_set_enabled":
    case "metronome_set_level":
    case "count_in_set":
    case "transport_start":
    case "transport_stop":
    case "transport_toggle":
    case "transport_seek":
    case "follow_set_seed":
    case "launch_set_quantize":
    case "launch_set_empty_slots":
    case "master_set_volume":
    case "undo":
    case "redo":
    case "asset_add":
    case "asset_remove":
    case "asset_replace":
      return true;
    default:
      // 書いていない種類があると、ここで型が通らない。
      return command satisfies never;
  }
}

/**
 * `commands` の依頼。当てにしていることが 1 つでも崩れていたら null (送らない)。`seen` は押したときに見ていた表示、`base` は
 * 送る直前の表示。画面の Command は、どれもここを通ってから送る (src/test/structure.test.ts)。
 */
export const checkedRequest = (
  commands: readonly ScreenCommand[],
  seen: View,
  base: View,
  gesture?: string,
): Request | null =>
  commands.every((command) => holds(command, { seen: seen.project, now: base.project }))
    ? commandsRequest(commands, believedOf(base), gesture)
    : null;
