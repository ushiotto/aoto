// 文書の外で起きていること (進んでいる仕事、ディスクの上のライブラリと音のフォルダ) の、画面の状態。
import type { Job, JobChange, Request, Saving, View } from "../types";
import { shelvedBy } from "./presets";
import { soundedBy } from "./sounds";
import { isNewer, jobSeen } from "./viewOrder";

export interface Aside {
  /** いま進んでいる仕事 (アプリの状態。画面が始めたものとは限らない)。無ければ null。 */
  job: Job | null;
  /**
   * 進んでいる、尋ねるだけの仕事 (`table_ask`)。ほかの仕事が始まれば譲るので、`job` には入れない: 下の帯にも出さず、ほかの操作も
   * 待たせない。無ければ null。
   */
  asking: Job | null;
  /** 並んで進んでいる、音のフォルダを見る仕事。無ければ null。 */
  scan: Job | null;
  /** 並んで進んでいる、音を読む仕事 (見つけた音の絵とテンポ、長いクリップのテンポ)。無ければ null。 */
  reading: Job | null;
  /** 並んで進んでいる、音の書き出し。無ければ null。 */
  exporting: Job | null;
  /** いまの文書の、長びいている保存。無ければ null。 */
  saving: Saving | null;
  /** 画面の外 (CLI) が、ライブラリを変えた回数。変わったら、開いているプリセットの一覧を読み直す。 */
  shelved: number;
  /** 画面の外 (CLI) が、音のフォルダか索引を変えた回数。変わったら、開いている欄が探し直す。 */
  sounded: number;
  /** 画面の外 (CLI) が、キーの割り当てを変えた回数。変わったら、読み直す。 */
  keyed: number;
}

export const NOTHING_ASIDE: Aside = {
  job: null,
  asking: null,
  scan: null,
  reading: null,
  exporting: null,
  saving: null,
  shelved: 0,
  sounded: 0,
  keyed: 0,
};

/** 進んでいる仕事 `job` を、ふつうの仕事と、尋ねるだけのものに分ける。 */
export const apart = (job: Job | null): Pick<Aside, "job" | "asking"> =>
  job?.kind === "table_ask" ? { job: null, asking: job } : { job, asking: null };

/**
 * 届いた表示から、進んでいる仕事を採る。進み具合は、通し番号が同じでも変わるので、いま出しているのと同じ番号の表示からも
 * 採る (古い表示からは採らない)。知らせ (`job_changed`) が届かなくても、出している仕事と、やめるボタンが合う。
 */
export function working<S extends Aside & { view: View | null }>(state: S, view: View): S {
  if (state.view !== null && isNewer(state.view, view)) return state;
  const { job, asking } = apart(jobSeen(state.job ?? state.asking, view));
  const scan = jobSeen(state.scan, { job: view.scan });
  const reading = jobSeen(state.reading, { job: view.read });
  const exporting = jobSeen(state.exporting, { job: view.export });
  const saving = view.saving ?? null;
  const isSettled =
    job === state.job &&
    asking === state.asking &&
    scan === state.scan &&
    reading === state.reading &&
    exporting === state.exporting &&
    saving === state.saving;
  return isSettled ? state : { ...state, job, asking, scan, reading, exporting, saving };
}

/** 進んでいる仕事の知らせ `change` から採るもの。 */
export const jobsTold = ({
  job,
  scan,
  read: reading,
  export: exporting,
  saving,
}: JobChange): Omit<Aside, "shelved" | "sounded" | "keyed"> => ({
  ...apart(job ?? null),
  scan: scan ?? null,
  reading: reading ?? null,
  exporting: exporting ?? null,
  saving: saving ?? null,
});

const keyedBy = <S extends Aside>(state: S, { op }: Request): S =>
  op === "keys_set" || op === "keys_reset" ? { ...state, keyed: state.keyed + 1 } : state;

/** 画面の外から来た依頼 `request` のあとの状態。 */
export const changedBy = <S extends Aside>(state: S, request: Request): S =>
  keyedBy(soundedBy(shelvedBy(state, request), request), request);

/** 画面下部に出す、最後に実行した操作。 */
export interface LastRun {
  line: string;
  /** CLI など画面の外から実行された */
  external?: boolean;
  error?: string;
  /** `error` は、失敗ではない (止めたので鳴らさなかった)。 */
  calm?: true;
  /** `error` の、ポインターを重ねると出るすべて (英語の文も)。`error` と同じなら、ない。 */
  full?: string;
  /** この依頼の答えのせいで送らなかった、うしろで待っていた操作の数。 */
  dropped?: number;
}
