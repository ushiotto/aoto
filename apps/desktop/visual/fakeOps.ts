// 画面の依頼を、偽のアプリ (fakeApi.ts) の答え方で分ける。
import type { ClipRequest, LineRequest, ReadRequest } from "../src/logic/request";
import type { Request } from "../src/types";

export type AudioRequest = Extract<
  Request,
  {
    op:
      | `audio_${string}`
      | "meters"
      | "midi_status"
      | "midi_set"
      | "midi_send"
      | "midi_learn"
      | "monitor_listen"
      | "sound_play"
      | "sound_stop"
      | "sound_play_set";
  }
>;
/** 音声のほかで、前提の付かない依頼。送られるのは、文書の台本にあるものだけ。 */
export type JobRequest = Extract<
  Request,
  {
    op:
      | "asset_verify"
      | "asset_unused"
      | "take_status"
      | "take_list"
      | "preset_list"
      | "sound_folders"
      | "sound_folder_add"
      | "sound_folder_remove"
      | "sound_scan"
      | "sound_search"
      | "sound_outline"
      | "export"
      | "job_status"
      | "job_cancel";
  }
>;
/** 画面が、操作されなくても自分で読むもの。 */
type OwnRead = Extract<Request, { op: "show" | ClipRequest["op"] | LineRequest["op"] | ReadRequest["op"] }>;
export type DocumentRequest = Exclude<Request, AudioRequest | JobRequest | OwnRead>;

const AUDIO_OPS: ReadonlySet<string> = new Set<AudioRequest["op"]>([
  "audio_status",
  "audio_devices",
  "audio_set",
  "audio_restart",
  "meters",
  "midi_status",
  "midi_set",
  "midi_send",
  "midi_learn",
  "monitor_listen",
  "sound_play",
  "sound_stop",
  "sound_play_set",
]);
const JOB_OPS: ReadonlySet<string> = new Set<JobRequest["op"]>([
  "asset_verify",
  "asset_unused",
  "take_status",
  "take_list",
  "preset_list",
  "sound_folders",
  "sound_folder_add",
  "sound_folder_remove",
  "sound_scan",
  "sound_search",
  "sound_outline",
  "export",
  "job_status",
  "job_cancel",
]);
export const isJob = (request: Exclude<Request, OwnRead>): request is JobRequest => JOB_OPS.has(request.op);
export const isAudio = (request: DocumentRequest | AudioRequest): request is AudioRequest => AUDIO_OPS.has(request.op);
