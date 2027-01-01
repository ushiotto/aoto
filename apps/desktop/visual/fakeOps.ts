// 画面の依頼を、偽のアプリ (fakeApi.ts) の答え方で分ける。
export { answerKeys, isKeys } from "./fakeKeys";
import type { ClipRequest, LineRequest, ReadRequest } from "../src/logic/request";
import type { Request } from "../src/types";
import type { WholeView } from "./stage";

export type AudioRequest = Extract<
  Request,
  {
    op:
      | `audio_${string}`
      | "meters"
      | "meter_reset"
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
      | "midi_read"
      | "midi_export"
      | "take_status"
      | "take_list"
      | "preset_list"
      | "sound_folders"
      | "sound_folder_add"
      | "sound_folder_remove"
      | "sound_scan"
      | "sound_search"
      | "sound_outline"
      | "sound_tempo"
      | "export"
      | "job_status"
      | "job_cancel";
  }
>;
/** 画面が、操作されなくても自分で読むもの。 */
type OwnRead = Extract<Request, { op: "show" | ClipRequest["op"] | LineRequest["op"] | ReadRequest["op"] }>;
/** キーの割り当て (visual/fakeKeys.ts が答える)。 */
type KeyRequest = Extract<Request, { op: "keys" | "keys_set" | "keys_reset" }>;
export type DocumentRequest = Exclude<Request, AudioRequest | JobRequest | OwnRead | KeyRequest>;

const AUDIO_OPS: ReadonlySet<string> = new Set<AudioRequest["op"]>([
  "audio_status",
  "audio_devices",
  "audio_set",
  "audio_restart",
  "meters",
  "meter_reset",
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
  "midi_read",
  "midi_export",
  "take_status",
  "take_list",
  "preset_list",
  "sound_folders",
  "sound_folder_add",
  "sound_folder_remove",
  "sound_scan",
  "sound_search",
  "sound_outline",
  "sound_tempo",
  "export",
  "job_status",
  "job_cancel",
]);
const OWN_READS: ReadonlySet<string> = new Set<OwnRead["op"]>([
  "clip_detail",
  "line_detail",
  "sample_outline",
  "table_outline",
  "clip_tempo",
]);
export const isOwnRead = (request: Request): request is OwnRead => OWN_READS.has(request.op);
export const isJob = (request: Exclude<Request, OwnRead>): request is JobRequest => JOB_OPS.has(request.op);
export const isAudio = (request: DocumentRequest | AudioRequest): request is AudioRequest => AUDIO_OPS.has(request.op);

/** 尋ねるか、聞くだけの依頼。何も変えないので、見ていた文書だけを添える。 */
const asksOnly = (request: DocumentRequest) =>
  request.op === "clip_hear" ||
  ((request.op === "clip_slice" || request.op === "table_cut") && request.order.dry_run === true);

/** 依頼の前提 (見ていた文書と revision) が、いまと同じか。変える依頼には、必ず両方が付いている。 */
export function expectsCurrent(request: DocumentRequest, view: WholeView): boolean {
  if (asksOnly(request)) return request.expected_document === view.document;
  return request.expected_document === view.document && request.expected_revision === view.revision;
}
