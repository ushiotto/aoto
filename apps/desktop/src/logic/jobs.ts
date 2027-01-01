// 仕事 (音声ファイルを持っていく保存など、アプリが別のスレッドで進める長い準備)。その結果を待つところと、下の帯に出す文。
// React にも Tauri にも時計にも依存しない。
import type { Refused } from "./refusals/command";
import type { Job, JobEnd, JobId, JobKind, Request, Saving, View } from "../types";
import { fileName } from "./cli";
import type { After } from "./closeWait";
import type { Delivery } from "./outbox";
import type { Outcome } from "./refusal";
import type { OutsideRequest } from "./request";

/** 終わった知らせが届かないときに、アプリへ尋ねる間隔 (ミリ秒)。ふつうは、尋ねる前に知らせが届く。 */
export const ASK_MS = 2000;

/**
 * 進んでいる仕事の知らせが途絶えたとき、アプリのいまの状態を読み直すまでの間隔 (ミリ秒)。進んでいるあいだは 1 秒ごとに
 * 知らせが届くので、ふつうは読み直さない。終わった知らせが届かなくても、終わった仕事を出し続けない。
 */
export const JOB_SILENCE_MS = 3000;

/** 答えより先に終わった仕事を、いくつまで覚えるか。1 つごとに表示がまるごと付いてくる。忘れたものは、アプリに尋ねれば分かる。 */
export const MAX_EARLY = 4;

/** 仕事をやめる依頼。見ているのと別の仕事は、やめない。 */
export const cancelJobRequest = (job: JobId): OutsideRequest => ({ op: "job_cancel", job });

const statusRequest = (job: JobId): OutsideRequest => ({ op: "job_status", job });

export interface JobDeps {
  execute: (request: Request) => Promise<Outcome>;
  after: After;
}

/** 仕事の終わり。表示は、画面が描く形にしたもので、断りには、画面の文が付いている (src/logic/arrival.ts)。 */
export type HeardEnd = Omit<JobEnd, "view" | "refusal"> & { view?: View; refusal?: Refused };

export interface Jobs {
  /**
   * 依頼 `delivery` が仕事を始めていたら、それが終わるのを待って、その結果を依頼の結果にする。始めていなければ、そのまま。
   *
   * 待つのは、依頼の列の外: 待っているあいだも、ほかの操作は送られ、答えが返る。待つ前に、仕事の名前を `begun` に渡す。
   */
  settled: (delivery: Delivery, begun?: (job: JobId) => void) => Promise<Delivery>;
  /** 画面が始めた仕事が終わった、という知らせ。 */
  ended: (end: HeardEnd) => void;
}

const outcomeOf = ({ view, refusal }: HeardEnd): Outcome | null => {
  if (view !== undefined) return { ok: true, view };
  return refusal === undefined ? null : { ok: false, refusal };
};

const nothing = () => {};

/** 仕事 `id` が終わったか。音のフォルダの確認 (`scan`)、見つけた音の読み込み (`read`)、書き出し (`export`) は、ほかの仕事と並んで進む。 */
const isOver = (outcome: Outcome, id: JobId): boolean =>
  !outcome.ok ||
  [outcome.view.job, outcome.view.scan, outcome.view.read, outcome.view.export].some(
    (job) => job?.id === id && job.state === "done",
  );

export function createJobs({ execute, after }: JobDeps): Jobs {
  /** 依頼の答えより先に届いた、終わった知らせ。並んで進む仕事があるので、1 つとは限らない。古いものから捨てる。 */
  const early = new Map<JobId, Outcome>();
  const waiting = new Map<JobId, (outcome: Outcome) => void>();

  const result = (job: JobId): Promise<Outcome> =>
    new Promise((resolve) => {
      const known = early.get(job);
      if (known !== undefined) {
        early.delete(job);
        resolve(known);
        return;
      }
      let stop = nothing;
      const settle = (outcome: Outcome) => {
        waiting.delete(job);
        stop();
        resolve(outcome);
      };
      const ask = async () => {
        const outcome = await execute(statusRequest(job));
        if (!waiting.has(job)) return;
        if (isOver(outcome, job)) settle(outcome);
        else later();
      };
      const later = () => {
        stop = after(ASK_MS, () => {
          void ask();
        });
      };
      waiting.set(job, settle);
      later();
    });

  return {
    async settled(delivery, begun) {
      if (!delivery.sent || !delivery.outcome.ok || delivery.outcome.view.started === undefined) return delivery;
      const { started } = delivery.outcome.view;
      begun?.(started);
      return { ...delivery, outcome: await result(started) };
    },
    ended(end) {
      const outcome = outcomeOf(end);
      if (outcome === null) return;
      const settle = waiting.get(end.id);
      if (settle !== undefined) {
        settle(outcome);
        return;
      }
      early.set(end.id, outcome);
      const [oldest] = early.keys();
      if (early.size > MAX_EARLY && oldest !== undefined) early.delete(oldest);
    },
  };
}

const NAMES: Readonly<Record<JobKind, string>> = {
  import: "音声ファイルの取り込み",
  locate: "音声ファイルの差し替え",
  collect: "音声ファイルの収集",
  verify: "音声ファイルの確認",
  unused: "使われていない音声ファイルの確認",
  purge: "使われていない音声ファイルの隔離",
  restore: "隔離した音声ファイルの復元",
  save: "音声ファイルごとの保存",
  recover: "作業の取り戻し",
  take: "録音したテイクの取り込み",
  takes: "録音したテイクの一覧",
  library: "ライブラリの読み書き",
  preset: "プリセットの読み込み",
  sounds: "音の索引の読み込み",
  scan: "音のフォルダの確認",
  outline: "音の波形の読み込み",
  tempo: "音のテンポの推定",
  export: "音の書き出し",
  bounce: "トラックのバウンス",
  table_cut: "音から切る表の作成",
  table_ask: "音の切るところの確認",
  midi: "MIDI ファイルの読み書き",
};

const MIB = 1024 * 1024;

export const jobName = ({ kind }: Job): string => NAMES[kind];

/** 長びいている保存の文。 */
export const savingText = ({ path }: Saving): string => `${fileName(path)} に、まだ書いています…`;

/** その文にポインターを重ねると出るもの: どうできるか。 */
export const savingHelp = ({ path }: Saving): string =>
  `${path} のディスクが、答えないのかもしれません。待つか、やめるか、「Save As」で別の場所に保存できます`;

/** 進み具合の文 (`音声ファイルの取り込み 42% (430 / 1024 MiB)`)。合計が分からないあいだは、数を出さない。 */
export function jobText({ kind, state, done_bytes: done, total_bytes: total }: Job): string {
  const name = NAMES[kind];
  if (state === "cancelling") return `${name}をやめています…`;
  if (total === undefined || total === 0) return `${name}…`;
  const [read, all] = [done, total].map((bytes) => String(Math.floor(bytes / MIB)));
  return `${name} ${Math.floor((done / total) * 100)}% (${read} / ${all} MiB)`;
}
