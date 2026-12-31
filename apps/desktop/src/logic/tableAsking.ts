// 音から表を切る欄が、いつ尋ねるか。選んでいるものが変わるたびに尋ね、前の問いはやめる。仕事は 1 つしか進まないので、ほかの仕事が
// 進んでいれば、空くまで待つ。React にも Tauri にも依存しない。
import type { Job, JobId, TableCutReport } from "../types";
import type { CutAnswer } from "./tableCut";

/** 空いていると見えたのに先を越されたとき、もう 1 度尋ねるまでの時間 (ミリ秒)。 */
export const AGAIN_MS = 500;

/** 尋ねた結果。`busy` は、ほかの仕事に先を越されたか、場所を譲った。`stopped` は、途中でやめた。 */
export type Asked = { report: TableCutReport } | { why: string } | "busy" | "stopped";

/** いま知りたいこと。 */
export interface Wanted {
  /** 選んでいるもの (まだ尋ねられなければ null)。同じなら、答えも同じ。 */
  question: string | null;
  /** 進んでいる仕事 (この欄が始めたものかもしれない)。 */
  job: Job | null;
  ask: (begun: (job: JobId) => void) => Promise<Asked>;
}

/** 見せるもの。 */
export interface Asking {
  /** 最後に届いた答え。選んでいるものと違っていても、次が届くまで、薄くして見せておく。 */
  answer: CutAnswer | null;
  /** 断られた問いと、そのわけ。同じことは、選び直すまで尋ねない。 */
  refused: { question: string; why: string } | null;
  /** 待っている、ほかの仕事。無ければ null。 */
  other: Job | null;
}

const NOT_ASKED: Asking = { answer: null, refused: null, other: null };

/** 尋ねているところ。 */
interface Flying {
  question: string;
  /** 始まった仕事。まだ名前が届いていなければ null。 */
  job: JobId | null;
  /** もう要らないので、やめると伝えたか。 */
  left: boolean;
}

/** 自分の問いか。名前が届くまでは、表を切る仕事としてだけ分かる。 */
const isOwn = (job: Job, flying: Flying): boolean =>
  flying.job === null ? job.kind === "table_ask" : job.id === flying.job;

interface AskerDeps {
  stop: (job: JobId) => void;
  /** `ms` のあとに呼ぶ。返すのは、やめる関数。 */
  after: (ms: number, act: () => void) => () => void;
}

export interface Asker {
  state: () => Asking;
  subscribe: (heard: () => void) => () => void;
  /** いま知りたいことを伝える。要るなら、尋ねるか、前の問いをやめる。 */
  want: (wanted: Wanted) => void;
  /** 欄を閉じた。尋ねている途中のものはやめ、もう何も尋ねない。 */
  leave: () => void;
}

export function createAsker({ stop, after }: AskerDeps): Asker {
  let state = NOT_ASKED;
  let wanted: Wanted | null = null;
  let flying: Flying | null = null;
  let waiting: (() => void) | null = null;
  const listeners = new Set<() => void>();

  const show = (change: Partial<Asking>) => {
    state = { ...state, ...change };
    for (const heard of listeners) heard();
  };
  /** もう要らない問いを、1 度だけやめる。名前が届いていなければ、届いたときに。 */
  const drop = (own: Flying) => {
    if (own.left || own.job === null || own.question === wanted?.question) return;
    own.left = true;
    stop(own.job);
  };
  const land = (own: Flying, asked: Asked) => {
    flying = null;
    if (wanted === null) return;
    const { question } = own;
    if (asked === "busy") {
      waiting = after(AGAIN_MS, () => {
        waiting = null;
        step();
      });
      return;
    }
    if (asked !== "stopped") {
      if ("why" in asked) show({ refused: { question, why: asked.why } });
      else show({ answer: { question, report: asked.report }, refused: null });
    } else if (!own.left) {
      // 下の帯などから、人がやめた。ひとりでに、もう 1 度始めない。
      show({ refused: { question, why: "やめました。値を選び直すと、もう 1 度調べます" } });
    }
    step();
  };
  const start = async ({ ask }: Wanted, question: string) => {
    const own: Flying = { question, job: null, left: false };
    flying = own;
    const asked = await ask((job) => {
      own.job = job;
      drop(own);
    });
    land(own, asked);
  };
  const step = () => {
    if (wanted === null) return;
    const { question, job } = wanted;
    const other = job === null || (flying !== null && isOwn(job, flying)) ? null : job;
    if (other?.id !== state.other?.id) show({ other });
    if (flying !== null) {
      drop(flying);
      return;
    }
    if (question === null || other !== null || waiting !== null) return;
    if (state.answer?.question === question || state.refused?.question === question) return;
    void start(wanted, question);
  };

  return {
    state: () => state,
    subscribe: (heard) => {
      listeners.add(heard);
      return () => {
        listeners.delete(heard);
      };
    },
    want: (next) => {
      // 選び直したら、断られたことは忘れる: 戻ってきたら、もう 1 度尋ねる。
      if (state.refused !== null && state.refused.question !== next.question) show({ refused: null });
      wanted = next;
      step();
    },
    leave: () => {
      wanted = null;
      waiting?.();
      waiting = null;
      if (flying !== null) drop(flying);
    },
  };
}
