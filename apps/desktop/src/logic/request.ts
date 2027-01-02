// アプリに送る依頼の組み立て。画面からの依頼には、必ず「見ていた文書と revision」を添える。
import type { DocumentId, Expected, FileIdentity, Request, Revision, TableCutOrder, View } from "../types";
import type { SentCommand } from "./action";

/** 画面が見ていた文書と、その revision。依頼の前提になる。 */
export interface Believed {
  document: DocumentId;
  revision: Revision;
}

export const believedOf = (view: View): Believed => ({ document: view.document, revision: view.revision });

/** 依頼に添える前提。アプリは、いまの文書と revision がこれと違えば、何も変えずに断る (`stale`)。 */
export const expecting = (believed: Believed): Required<Expected> => ({
  expected_document: believed.document,
  expected_revision: believed.revision,
});

/** 波形の絵を読む依頼。答えに、表示の全体は付かない (`ReadAnswer`)。列に並べず、src/api.ts の `read` で送る。 */
export type ReadRequest = Extract<Request, { op: "sample_outline" | "table_outline" | "clip_tempo" }>;
/** 開くクリップを読む依頼。答えは、中身の付いた表示。列に並べず、src/api.ts の `readClip` で送る。 */
export type ClipRequest = Extract<Request, { op: "clip_detail" }>;
/** 開く曲の時間の線を読む依頼。答えは、その点の付いた表示。列に並べず、src/api.ts の `readLine` で送る。 */
export type LineRequest = Extract<Request, { op: "line_detail" }>;

/** 文書の外の依頼 (アプリの設定、キーの割り当て、音のフォルダ、進んでいる仕事) と、読むだけの依頼。文書についての前提を持たない。 */
export type OutsideRequest = Extract<
  Request,
  {
    op:
      | "show"
      | "meters"
      | "meter_reset"
      | "take_status"
      | "take_list"
      | "preset_list"
      | "sound_folders"
      | "keys"
      | "keys_set"
      | "keys_reset"
      | "sound_folder_add"
      | "sound_folder_remove"
      | "sound_scan"
      | "sound_search"
      | "sound_outline"
      | "sound_tempo"
      | "clip_tempo"
      | "sound_play"
      | "sound_stop"
      | "sound_play_set"
      | "export"
      | "job_status"
      | "job_cancel"
      | "audio_status"
      | "audio_devices"
      | "audio_set"
      | "audio_restart"
      | "midi_status"
      | "midi_set"
      | "midi_send";
  }
>;

/**
 * 次に動いたつまみを割り当てる依頼。文書を必ず書く (違えば、アプリが断る)。先は ID で指し、ID は使い回さないので、
 * 送るまでに別のものを指すことはない: 送る直前に確かめ直すものがない。
 */
export type LearnRequest = Extract<Request, { op: "midi_learn" }> & { expected_document: DocumentId };

/**
 * 進んでいる録音を終える依頼。文書と、見ていたテイクを必ず書く: 送るまでに別の録音が始まっていたら、アプリが断る。
 * テイクの名前は使い回さないので、送る直前に確かめ直すものがない。
 */
export type StopRequest = Extract<Request, { op: "record_stop" }> & { take: string; expected_document: DocumentId };

/**
 * 入力の音を聞き始める・やめる依頼。文書を必ず書く: 送るまでに別の曲に替わっていたら、アプリが断る (見ていない曲では、マイクを
 * スピーカーに出さない)。
 */
export type ListenRequest = Extract<Request, { op: "monitor_listen" }> & { expected_document: DocumentId };

/**
 * 演奏を曲に録る・終えて並べる・捨てる依頼。文書を必ず書く。終える・捨てるなら、見ていた演奏の番号も: 送るまでに終わって、別の演奏に
 * なっていたら、アプリが断る。
 */
export type PerformRequest = { expected_document: DocumentId } & (
  | Extract<Request, { op: "song_record_start" }>
  | (Extract<Request, { op: "song_record_stop" | "song_record_cancel" }> & { turn: number })
);

/**
 * 曲に並べた演奏だけを取り消す依頼。revision は、演奏が終わったときのもの: そのあとに誰かの (自分でも) 編集が 1 つでもあれば、アプリが断る。
 * ふつうの Undo は、続けて押した自分の操作のあとの状態に送るので、待っていた操作のほうを取り消しうる。
 */
export type UndoPerformanceRequest = { op: "dispatch"; command: { type: "undo" } } & Required<Expected>;

/** 文書 `document` の、revision `revision` で終わった演奏 (`SongRecorded`) を取り消す。 */
export const undoPerformance = ({ document, revision }: Believed): UndoPerformanceRequest => ({
  op: "dispatch",
  command: { type: "undo" },
  ...expecting({ document, revision }),
});

/** 曲を止める、前提のない依頼。文書の版を添えると、答えを待っている編集が通ったあとで、断られる (src/logic/hurry.ts)。 */
export const STOP_SONG: Request = { op: "dispatch", command: { type: "transport_stop" } };

/**
 * ドラムのパッドを 1 度鳴らす依頼。何も変えない。文書を必ず書く: 送るまでに別の曲に替わっていたら、アプリが断る (パッドは ID で指すので、
 * 同じ文書の中で別のものを鳴らすことはない)。
 */
export type PadPlayRequest = Extract<Request, { op: "pad_play" }> & { expected_document: DocumentId };

/**
 * クリップの切れ目を尋ねるだけの依頼。何も変えない。文書を必ず書く。答えには、そのときの表示が付いてくるので、いつの中身の答えかが分かる。
 */
export type SliceAskRequest = Extract<Request, { op: "clip_slice" }> & {
  order: { dry_run: true };
  expected_document: DocumentId;
};

/** 音から表を切るところを尋ねるだけの依頼。何も変えない。文書を必ず書く。仕事になる。 */
export type TableAskRequest = Extract<Request, { order: TableCutOrder }> & {
  order: { dry_run: true };
  expected_document: DocumentId;
};

/** クリップの音の一部を、そのまま聞く依頼。何も変えない。文書を必ず書く。 */
export type PartHearRequest = Extract<Request, { op: "clip_hear" }> & { expected_document: DocumentId };

/** MIDI ファイルを読むだけの依頼。文書には触らない。 */
export type MidiReadRequest = Extract<Request, { op: "midi_read" }>;
/** ノートを MIDI ファイルに書く依頼。文書は変えない。どの文書のものかは、送る直前に画面が確かめる。 */
export type MidiExportRequest = Extract<Request, { op: "midi_export" }>;

/** 確かめ直さずに、ほかの依頼と同じ列で送ってよい依頼。 */
export type AsideRequest =
  | OutsideRequest
  | LearnRequest
  | StopRequest
  | ListenRequest
  | PerformRequest
  | UndoPerformanceRequest
  | PadPlayRequest
  | SliceAskRequest
  | TableAskRequest
  | PartHearRequest
  | MidiReadRequest
  | MidiExportRequest;

/**
 * Command ではない、文書の中身かファイルを扱う依頼。どの文書の、何についてのものかを確かめてから送る
 * (src/logic/premise.ts の `stated`)。依頼の種類が増えると、文書の外のものと書くまで、ここに入る。
 */
export type DocumentRequest = Exclude<
  Request,
  | Exclude<AsideRequest, SliceAskRequest | TableAskRequest>
  | ReadRequest
  | ClipRequest
  | LineRequest
  | {
      op:
        | "midi_learn"
        | "record_stop"
        | `song_record_${string}`
        | "monitor_listen"
        | "pad_play"
        | "clip_hear"
        | "dispatch"
        | "batch"
        | "touch";
    }
>;

/** いまの状態を読む。何も変えないので、前提は要らない。 */
export const SHOW: OutsideRequest = { op: "show" };

/**
 * 1 回の操作の依頼。Command が 1 つならふつうの依頼、2 つ以上 (EQ のハンドルの周波数とゲイン) なら、まとめて 1 つの依頼に
 * する: どちらかだけが通ることも、Undo が 2 回になることもない。`gesture` は、つまみを続けて動かしたときの合言葉
 * (src/logic/gesture.ts)。画面が送る Command は、対象を ID で指すものだけ ({@link SentCommand})。
 */
export function commandsRequest(commands: readonly SentCommand[], believed: Believed, gesture?: string): Request {
  const [command, ...others] = commands;
  const request: Request =
    command !== undefined && others.length === 0
      ? { op: "dispatch", command, ...expecting(believed) }
      : { op: "batch", commands: [...commands], ...expecting(believed) };
  return gesture === undefined ? request : { ...request, gesture };
}

/** 新規・開く・保存。CLI (`aoto --live new / open / save`) が送るものと同じ形。 */
export type FileRequest = Extract<Request, { op: "new" | "open" | "save" }>;

/**
 * `path` に保存する。場所は、いつも書いて送る。`overwrite` は、確かめたうえで置き換える版 (アプリは、ファイルがいまもその版の
 * ときだけ置き換える)。書かなければ、知らない中身のファイルがあると断られる。
 */
export const saveRequest = (seen: View, path: string, overwrite?: FileIdentity): FileRequest => ({
  op: "save",
  path,
  ...(overwrite === undefined ? {} : { overwrite }),
  ...expecting(believedOf(seen)),
});

/** `path` を開く。保存していない変更は捨てられるので、`seen` は、捨ててよいか確かめたときの表示。 */
export const openRequest = (seen: View, path: string): FileRequest => ({
  op: "open",
  path,
  ...expecting(believedOf(seen)),
});

/** 前の起動が残した作業を取り戻す・捨てる依頼。 */
export type RecoveryRequest = Extract<Request, { op: "recover" | "recovery_discard" }>;

/** 作業 `journal` を取り戻す。`force` は、ファイルの中身が作業を始めたときと違っても取り戻す (確かめたあとだけ)。 */
export const recoverRequest = (seen: View, journal: DocumentId, force: boolean): RecoveryRequest => ({
  op: "recover",
  journal,
  ...(force ? { force } : {}),
  ...expecting(believedOf(seen)),
});

/** 作業 `journal` を、取り戻さずに捨てる。 */
export const discardRequest = (seen: View, journal: DocumentId): RecoveryRequest => ({
  op: "recovery_discard",
  journal,
  ...expecting(believedOf(seen)),
});
