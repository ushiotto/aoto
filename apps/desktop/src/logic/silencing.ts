// 音を止める依頼と、音を出す依頼の表。止める依頼は、前の依頼の答えが返らなくても送る (src/logic/hurry.ts)。React にも Tauri にも依存しない。
import type { PLAYBACK } from "../parameters";
import type { SendTurn, Request, AppSetting, Sounding } from "../types";
import type { AsideRequest } from "./request";

/**
 * 依頼が、音をどうするか。`starts` は出す、`stops` は止める、`turns` は逆にする。`waits` は、音に関わるが、列の順番のまま送るもので、
 * 書くのは、そのわけ。`sets` は、プロジェクトの外の設定を替えるもの: 版を前提にしないので、アプリは、あとから送った同じ設定より前のものを断る。
 * null は、音に関わらない。
 */
export type Voice =
  | { starts: Sounding }
  | { stops: readonly Sounding[] }
  | { turns: Sounding }
  | { waits: string }
  | { sets: AppSetting; waits: string }
  | null;

const NOT_STARTING = { waits: "止まっている曲を、鳴らし始めない" };
const ONE_TRACK = {
  waits: "止めるのは 1 本だけで、前に並んでいるシーンの起動が、同じトラックを鳴らし直す。急ぐなら、曲ごと止める",
};

/** 曲の停止は、試し聞きも止める (アプリの決まり)。再生の Command。編集は、音を変えても (ミュート、音量)、見ていたプロジェクトを前提にするので、いつも順番のまま。 */
const COMMANDS: Record<(typeof PLAYBACK)[number], Voice> = {
  transport_stop: { stops: ["song", "preview"] },
  transport_start: { starts: "song" },
  transport_toggle: { turns: "song" },
  clip_launch: { starts: "song" },
  scene_launch: { starts: "song" },
  track_stop: ONE_TRACK,
  track_stop_now: ONE_TRACK,
  arrange_return: NOT_STARTING,
  transport_seek: NOT_STARTING,
  envelope_arm: null,
  envelope_resume: null,
  follow_set_seed: null,
};

/** 前提を確かめ直さずに送る依頼。 */
const REQUESTS: Record<Exclude<AsideRequest["op"], "dispatch" | "monitor_listen">, Voice> = {
  sound_stop: { stops: ["preview"] },
  sound_play: { starts: "preview" },
  clip_hear: { starts: "preview" },
  pad_play: { starts: "song" },
  midi_send: { starts: "song" },
  record_stop: { waits: "録音を終えるもので、鳴っている音は止めない" },
  song_record_stop: { waits: "演奏を録り終えるもので、鳴っている音は止めない" },
  song_record_cancel: { waits: "演奏を捨てるもので、鳴っている音は止めない" },
  song_record_start: NOT_STARTING,
  audio_set: { sets: "audio", waits: "流れを開き直す設定で、続けて選んだ順に当てる" },
  audio_restart: { sets: "audio", waits: "流れを開き直すもので、設定の続きに当てる" },
  sound_play_set: { sets: "preview", waits: "試し聞きの設定で、続けて選んだ順に当てる" },
  sound_outline: null,
  sound_tempo: null,
  clip_tempo: null,
  sound_scan: null,
  sound_search: null,
  sound_folders: null,
  keys: null,
  keys_set: null,
  keys_reset: null,
  sound_folder_add: null,
  sound_folder_remove: null,
  show: null,
  meters: null,
  meter_reset: null,
  take_status: null,
  take_list: null,
  preset_list: null,
  export: null,
  job_status: null,
  job_cancel: null,
  audio_status: null,
  audio_devices: null,
  midi_status: null,
  midi_set: { sets: "midi", waits: "MIDI の入力の設定で、続けて選んだ順に当てる" },
  midi_learn: null,
  clip_slice: null,
  table_cut: null,
  midi_read: null,
  midi_export: null,
};

const isPlayback = (type: string): type is keyof typeof COMMANDS => Object.hasOwn(COMMANDS, type);
const isAside = (op: string): op is keyof typeof REQUESTS => Object.hasOwn(REQUESTS, op);

/** Command が、音をどうするか。 */
export const voiceOfCommand = (type: string): Voice => (isPlayback(type) ? COMMANDS[type] : null);

/** 依頼が、音をどうするか。まとめて実行するものは、止めるものとしては扱わない (ほかの Command も運んでいる)。 */
export function voiceOf(request: Request): Voice {
  const { op } = request;
  if (op === "dispatch") return voiceOfCommand(request.command.type);
  if (op === "batch")
    return request.commands.map(({ type }) => voiceOfCommand(type)).find((own) => startsOf(own) !== undefined) ?? null;
  if (op === "monitor_listen") return request.listening ? { starts: "monitor" } : { stops: ["monitor"] };
  return isAside(op) ? REQUESTS[op] : null;
}

/** 出すことがある音。逆にするものは、止まっていれば、出す。 */
export function startsOf(voice: Voice): Sounding | undefined {
  if (voice === null) return undefined;
  if ("turns" in voice) return voice.turns;
  return "starts" in voice ? voice.starts : undefined;
}

/** 必ず止める音。 */
export const stopsOf = (voice: Voice): readonly Sounding[] => (voice !== null && "stops" in voice ? voice.stops : []);

/**
 * 音がどうなるつもりの依頼 `voice` かで、送る形にする。必ず止めるものは、前提 (文書と revision) を外す: ほかの誰かが編集したすぐあとでも、
 * 「古い」と断られて鳴りつづけることがない。止めるのに、見ていた中身は要らない。
 */
export function unconditional(request: Request, voice: Voice): Request {
  if (stopsOf(voice).length === 0) return request;
  const {
    expected_document: _,
    expected_revision: __,
    ...bare
  } = { expected_document: null, expected_revision: null, ...request };
  return bare;
}

/** 替える設定。 */
const setsOf = (voice: Voice): AppSetting | undefined => (voice !== null && "sets" in voice ? voice.sets : undefined);

/** 送る依頼に、送った順と、音をどうするか、どの設定を替えるかを添える口。`page` は、この画面の名前。アプリは、もう止めた音を、あとから出さず、設定を、前に頼んだものに戻さない。 */
export function createTurns(page: string): (request: Request) => SendTurn {
  let number = 0;
  return (request) => {
    number += 1;
    const voice = voiceOf(request);
    const starts = startsOf(voice);
    const sets = setsOf(voice);
    return { page, number, stops: [...stopsOf(voice)], ...(starts && { starts }), ...(sets && { sets }) };
  };
}
