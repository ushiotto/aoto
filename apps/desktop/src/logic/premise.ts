// 送る依頼が、対象について当てにしていること。押したときに見ていた中身と、送る直前の中身を、ID で突き合わせる。
//
// 続けて押した操作は、前の自分の依頼が通ったあとの中身へ送られる (src/logic/outbox.ts)。revision は合っているので、アプリは
// 断らない。だが、前の依頼が対象そのものを変えていたら (消した、中身を入れ替えた)、見て押したものとは違う操作になる。
// だから Command の種類ごとに、何を当てにしているかをここに書く。種類を足したら、書くまで型が通らない。
// ファイルを扱う依頼が当てにしていることは、src/logic/premiseFiles.ts。
import type { Request, View } from "../types";
import type { SentCommand } from "./action";
import { believedOf, commandsRequest } from "./request";
import {
  type Between,
  hostIn,
  trackIn,
  trackThere,
  deviceThere,
  sameClip,
  sameTarget,
  noteThere,
  onlySeenNotes,
  isApart,
  holdsApart,
  type ApartCommand,
  sameClipSound,
  sendThere,
  mappingThere,
  sameSound,
  sameSampler,
  sameAsset,
  members,
  samePlace,
  sameSend,
} from "./premiseParts";
import { holdsSong, isSong, type SongCommand } from "./premiseSong";
import { isMappable } from "./mapTargets";
import { holdsScene, isScene, type SceneCommand } from "./premiseScenes";
import { holdsRack, isRack, laneThere, type RackCommand } from "./premiseRacks";
import { holdsPad, holdsParam, isPad, type PadCommand } from "./premisePads";

/** 曲への戻しと、いくつものノートの編集。 */
type Unsent = Extract<SentCommand, { now: unknown } | { notes: unknown }>;
const isUnsent = (command: SentCommand): command is Unsent => ["now", "notes"].some((key) => key in command);

/** 当てにしていることを、ほかのファイルに書いた Command。 */
type Elsewhere = ApartCommand | RackCommand | SceneCommand | SongCommand | PadCommand;

/** `command` が当てにしていることが、送る直前にも成り立つか。種類を足すと、ここに書くまで型が通らない。 */
function holds(command: Exclude<SentCommand, Elsewhere>, between: Between): boolean {
  const { seen, now } = between;
  // 移す・写すは、運ぶクリップが同じで、行き先も見ていたまま (空だったスロットは、まだ空)。
  if ("to_scene" in command) return sameClip(command, between) && sameTarget(command, between);
  if ("mapping" in command) return mappingThere(command, between);
  if ("note" in command) return noteThere(command, between);
  if ("armed" in command || "monitor" in command) return trackThere(command, between);
  if (isUnsent(command)) return true;
  switch (command.type) {
    case "track_rename":
    case "track_set_mix":
    case "track_set_mute":
    case "track_set_solo":
    case "track_set_off":
    case "track_stop":
    case "track_stop_now":
      return trackThere(command, between);
    case "device_insert":
      return hostIn(now, command.track) !== undefined;
    case "track_clear_sample":
      return trackThere(command, between) && sameSound(command, between);
    case "track_set_sample":
      return sameSampler(command, between) && sameAsset(command, between);
    case "track_move":
      // 置く位置は番号で言う。並びも、一緒に動く中身も、見ていたまま。
      return trackThere(command, between) && samePlace(command, between);
    case "track_remove":
    case "track_duplicate":
      // 一緒に消える (写る) 中身が、見ていたものと 1 本ずつ同じ。
      return trackThere(command, between) && members(now, command.track) === members(seen, command.track);
    case "track_set_output":
      return trackThere(command, between) && (command.group === null || trackIn(now, command.group) !== undefined);
    case "send_set":
      return sameSend(command, between);
    case "send_set_pre":
    case "send_remove":
      return sendThere(command, between);
    case "device_remove":
    case "device_move":
    case "device_set_bypass":
      return deviceThere(command, between);
    case "device_set_key":
      return deviceThere(command, between) && (command.source === null || trackIn(now, command.source) !== undefined);
    case "device_set_param":
      return holdsParam(command, between);
    case "clip_set":
    case "clip_clear":
    case "clip_set_length":
    case "clip_launch":
    case "clip_set_launch_mode":
    case "clip_set_launch_quantize":
    case "clip_set_follow":
    case "clip_clear_follow":
    case "note_add":
    case "clip_duplicate":
      // 複製の行き先は、アプリが選ぶ (下の最初の空き)。フォローアクションの移る先は、送る直前の中身から選ぶ (src/logic/follow.ts)。
      return sameClip(command, between);
    case "notes_clear":
      return sameClip(command, between) && onlySeenNotes(command, between);
    case "clip_set_audio":
      return sameClip(command, between) && sameAsset(command, between);
    case "clip_set_region":
    case "clip_set_start":
    case "clip_set_loop":
    case "clip_set_loop_enabled":
    case "clip_set_sound":
      return sameClip(command, between) && sameClipSound(command, between);
    case "mapping_add":
      return isMappable(now, command.target);
    // 何も指さない操作。asset_* と、表にする音と、途中のテンポの Command は、画面からは送らない (src/cliOnly.ts)。
    case "track_add":
    case "audio_track_add":
    case "return_add":
    case "group_add":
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
    case "track_set_table":
    case "track_clear_table":
    case "tempo_change_set":
    case "tempo_change_remove":
    case "tempo_change_move":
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
  commands: readonly SentCommand[],
  seen: View,
  base: View,
  gesture?: string,
): Request | null =>
  commands.every((command) => {
    const between = { seen: seen.project, now: base.project };
    if (isRack(command)) return holdsRack(command, between);
    if (isSong(command)) return holdsSong(command, between);
    if (isScene(command)) return holdsScene(command, between);
    if (isPad(command)) return holdsPad(command, between);
    if (!laneThere(command, base.project)) return false;
    return isApart(command) ? holdsApart(command, between) : holds(command, between);
  })
    ? commandsRequest(commands, believedOf(base), gesture)
    : null;
