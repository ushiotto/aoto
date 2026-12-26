// 送る依頼が、対象について当てにしていること。押したときに見ていた中身と、送る直前の中身を、ID で突き合わせる。
//
// 続けて押した操作は、前の自分の依頼が通ったあとの中身へ送られる (src/logic/outbox.ts)。revision は合っているので、アプリは
// 断らない。だが、前の依頼が対象そのものを変えていたら (消した、中身を入れ替えた)、見て押したものとは違う操作になる。
// だから Command の種類ごとに、何を当てにしているかをここに書く。種類を足したら、書くまで型が通らない。
//
// ファイルを扱う依頼 (音声ファイル、開く・保存・終える・取り戻す) は、送る直前にアプリの状態を読み直して、その状態を前提に送る。
// 読み直した文書は、押したときに見ていた文書とは限らない: ID も中身も同じ、別の文書かもしれない。だから、こちらも種類ごとに
// 何を当てにしているかを書き、確かめたもの ({@link Stated}) しか送れないようにする。
import type { Project, Request, Track, View } from "../types";
import type { ScreenCommand } from "./action";
import { clipSoundOf, notesOf } from "./clips";
import { believedOf, commandsRequest, type DocumentRequest } from "./request";
import { insideOf, keyOf } from "./routing";
import { isPlace, samplerOf, soundOf } from "./sampler";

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
const notesIn = (project: Project, at: InSlot) => {
  const clip = clipIn(project, at);
  return clip ? notesOf(clip) : [];
};
/** スロットにあるものが、見ていたものと同じ。 */
const sameClip: Premise<InSlot> = (at, { seen, now }) => {
  const clip = clipIn(now, at);
  return clip !== undefined && clip?.id === clipIn(seen, at)?.id;
};
const noteThere: Premise<InSlot & { note: Id }> = (at, { now }) => notesIn(now, at).some(({ id }) => id === at.note.id);

/** 見ていたオーディオクリップが、まだ同じ音声ファイルの同じ中身を鳴らす。フレームの番号は、その中でだけ意味がある。 */
const sameClipSound: Premise<InSlot> = (at, { seen, now }) => {
  const sound = clipSoundOf(now, clipIn(now, at));
  return sound !== null && sound === clipSoundOf(seen, clipIn(seen, at));
};

const sendIn = (project: Project, track: Id, to: Id) =>
  trackIn(project, track)?.sends.find((send) => send.to === to.id);
const sendThere: Premise<{ track: Id; to: Id }> = ({ track, to }, { now }) => sendIn(now, track, to) !== undefined;

const contentOf = (project: Project, { id }: Id) =>
  project.assets?.find((asset) => asset.id === id)?.source.content.sha256;

/** サンプラーの音が、見ていたもの (同じデバイスの、同じ音声ファイルの、同じ中身)。 */
const sameSound: Premise<{ track: Id }> = ({ track }, { seen, now }) =>
  soundOf(now, track.id) === soundOf(seen, track.id);

/** 見ていたサンプラーが、まだサンプラーとして鳴る (音を選ぶと、ほかの音源はサンプラーに替わってしまう)。 */
const sameSampler: Premise<{ track: Id }> = ({ track }, { seen, now }) => {
  const sampler = samplerOf(now, track.id);
  return sampler !== null && sampler.id === samplerOf(seen, track.id)?.id;
};
/** 音声ファイルが、まだあり、中身も見ていたもの。 */
const sameAsset: Premise<{ asset: Id }> = ({ asset }, { seen, now }) => {
  const content = contentOf(now, asset);
  return content !== undefined && content === contentOf(seen, asset);
};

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
      return trackThere(command, between);
    case "track_clear_sample":
      return trackThere(command, between) && sameSound(command, between);
    case "track_set_sample":
      return sameSampler(command, between) && sameAsset(command, between);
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
      return deviceThere(command, between);
    case "device_set_key":
      return deviceThere(command, between) && (command.source === null || trackIn(now, command.source) !== undefined);
    case "device_set_param":
      // 音の中の場所は、見ていた音の中でだけ意味がある。
      return deviceThere(command, between) && (!isPlace(command.param) || sameSound(command, between));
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
    case "clip_set_audio":
      return sameClip(command, between) && sameAsset(command, between);
    case "clip_set_region":
    case "clip_set_start":
    case "clip_set_loop":
    case "clip_set_loop_enabled":
    case "clip_set_sound":
      return sameClip(command, between) && sameClipSound(command, between);
    case "note_remove":
    case "note_move":
    case "note_set_length":
    case "note_set_velocity":
      return noteThere(command, between);
    // 何も指さない操作。asset_* の Command は、画面からは送らない (src/cliOnly.ts)。
    case "track_add":
    case "audio_track_add":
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

/** ファイルを扱う依頼のうち、押したときに決まっているところ (選ぶファイルと、添える前提を除いたもの)。 */
type Aimed<R> = R extends R ? Omit<R, "path" | "expected_document" | "expected_revision"> : never;
export type Aim = Aimed<DocumentRequest>;

const ANOTHER_DOCUMENT = "別の文書に替わりました。何も送っていません";
const ANOTHER_CONTENT = "見ていた音声ファイルが、もう無いか、別の中身に替わっています。一覧から選び直してください";
const NO_JOURNAL = "その作業は、もう残っていません";

/** 残っている作業 `journal` が、見ていた一覧と、いまの一覧の、どちらにもあるか。 */
const journalThere = (journal: string, ...views: readonly View[]) =>
  views.every((view) => view.recovery?.some((entry) => entry.journal === journal) === true);

/**
 * `aim` の依頼を送れない理由。`seen` は、押した (確かめた) ときに見ていた表示、`now` は、送る直前に読んだ表示。送ってよければ
 * null。ファイルを選んでもらう前に、これで確かめる。種類を足すと、ここに書くまで型が通らない。
 */
export function objection(aim: Aim, seen: View, now: View): string | null {
  if (seen.document !== now.document) return ANOTHER_DOCUMENT;
  switch (aim.op) {
    case "asset_locate": {
      const { asset } = aim;
      const same = typeof asset !== "number" && sameAsset({ asset }, { seen: seen.project, now: now.project });
      return same ? null : ANOTHER_CONTENT;
    }
    case "recover":
    case "recovery_discard":
      return journalThere(aim.journal, seen, now) ? null : NO_JOURNAL;
    // 文書そのものと、その音声ファイルすべてについてのもの。
    case "new":
    case "open":
    case "save":
    case "quit":
    case "asset_import":
    case "asset_verify":
    case "asset_unused":
    case "asset_purge":
    case "asset_restore":
    case "asset_collect":
      return null;
    default:
      return aim satisfies never;
  }
}

declare const STATED: unique symbol;
/** 何を当てにしているかを確かめた、ファイルを扱う依頼。{@link stated} でしか作れない (そのままの `Request` では、型が通らない)。 */
export type Stated = DocumentRequest & { readonly [STATED]: true };

const checked = new WeakSet<Request>();
const isStated = (request: DocumentRequest): request is Stated => checked.has(request);

/** `request` を、確かめたものにする。当てにしていることが崩れていたら null (送らない)。 */
export function stated(request: DocumentRequest, seen: View, now: View): Stated | null {
  if (objection(request, seen, now) !== null) return null;
  checked.add(request);
  return isStated(request) ? request : null;
}
