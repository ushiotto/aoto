// 開いているもの 1 つの中身の、ただ 1 つの持ち主。開くものは 2 通り: クリップ (src/logic/openClip.ts) と、曲の時間の線 (src/logic/openLine.ts)。
// 中身は、開いて読んだときと、変わったときにだけ、表示に付いて届く。ここは、届いた中身を持ち、そのあとに届く表示にも、番号が合えば入れる。
// 合うものが無ければ読む。部品は読まない。
//
// 読んだ答えも、ほかと同じ表示 1 つ: 中身と要約は、いつも同じ状態のもの。画面が持つ表示より新しければ、表示ごと入れ替わる
// (届かなかった知らせがあっても、ここで追いつく)。
//
// React にも Tauri にも時計にも依存しない (読み方と待ち方は引数で受け取る)。
import type { DocumentId, View } from "../types";
import { refusalText, type Outcome } from "./refusal";
import { isNewer } from "./viewOrder";

/** 中身が、どの文書の、いつのものか。 */
interface Dated {
  document: DocumentId;
  changed_at: number;
}

/** 開くものの種類。`key` は、文書の中での名前。 */
export interface Kind<Held extends Dated> {
  keyOf: (held: Held) => string;
  /** 表示 `view` に入っている中身。 */
  contentIn: (view: View) => Held | null;
  /** `view` に、中身 `held` を入れたもの。別の文書のもの・`view` のときの中身ではないものなら、入れない。 */
  withContent: (view: View, held: Held | null) => View;
}

/** 開くもの 1 つ。 */
export interface Part {
  key: string;
  /** `view` で、最後に変わった revision。`view` に無ければ null。 */
  changedAt: (view: View) => number | null;
  /** `view` を見て読む。`view` に無ければ、読まずに null。 */
  read: (view: View) => Promise<Outcome> | null;
}

export interface OpenPart {
  /** 画面が `view` で `part` を開いている。中身が無ければ、届くまで読む。 */
  want: (view: View | null, part: Part | null) => void;
  /** 画面に届いた表示に、開いているものの中身を入れて返す。待たない。 */
  seen: (view: View) => View;
  /** 送る依頼の元にする表示 `view` に、`part` の、`view` のときの中身を足す。もう読めなければ null。 */
  forSending: (view: View, part: Part) => Promise<View | null>;
}

/** 読みの答えを待つのをやめるまで (ミリ秒)。 */
export const READ_TIMEOUT_MS = 5000;
/** 読めなかったとき、もう 1 度読むまで (ミリ秒)。続けて `tries` 回読めなければ、倍ずつ延ばす。 */
export const readAgainMs = (tries: number): number => Math.min(30_000, 1000 * 2 ** tries);

const nothing = () => {};
const unanswered = (error: unknown): Outcome => ({
  ok: false,
  refusal: { kind: "outcome_unknown", message: String(error) },
});

const askedFor = (view: View, part: Part) => `${view.document} ${part.key} ${part.changedAt(view) ?? ""}`;

export interface OpenPartDeps {
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** 開いているものを読んだ答え。 */
  opened: (view: View) => void;
  /** 開いているものを読めない理由。読めたか、別のものを開いたら null。 */
  unread: (why: string | null) => void;
}

export function createOpenPart<Held extends Dated>(
  { keyOf, contentIn, withContent }: Kind<Held>,
  { after, opened, unread }: OpenPartDeps,
): OpenPart {
  /** 開いているものと、それを開いている、いちばん新しい表示。 */
  let wanted: { view: View; part: Part } | null = null;
  /** 開いているものの、最後に届いた中身。 */
  let held: Held | null = null;
  /** 最後に始めた読み。`key` は、どれの、いつの中身か。 */
  let asking: { key: string; stop: () => void } | null = null;
  let told: string | null = null;

  const tell = (why: string | null) => {
    if (why !== told) unread((told = why));
  };
  const stop = () => {
    asking?.stop();
    asking = null;
  };
  const keyIn = (view: View) => {
    const content = contentIn(view);
    return content && keyOf(content);
  };
  const carries = (view: View, { key }: Part) => keyIn(view) === key;
  /** `view` に、`part` はあるが、その中身が無い。 */
  const lacks = (view: View, part: Part) => part.changedAt(view) !== null && !carries(view, part);
  const seen = (view: View): View => {
    const content = contentIn(view);
    if (wanted === null || content === null || keyOf(content) !== wanted.part.key) return withContent(view, held);
    // 順番が入れ替わって届いた、古い表示の中身に戻さない。
    if (held?.document !== content.document || held.changed_at < content.changed_at) held = content;
    return view;
  };
  /** 開いているものを読む。読めなくても、開いていて中身が無いあいだは、間をあけて読み直す。 */
  const start = (key: string, tries = 0) => {
    stop();
    if (wanted === null) return;
    const answer = wanted.part.read(wanted.view);
    if (answer === null) return;
    let cancel: () => void = nothing;
    const own = {
      key,
      stop: () => {
        cancel();
      },
    };
    asking = own;
    const has = () => wanted === null || !lacks(seen(wanted.view), wanted.part);
    const failed = (why: string) => {
      if (asking !== own) return;
      cancel();
      if (has()) return;
      tell(why);
      cancel = after(readAgainMs(tries), () => {
        if (!has()) start(key, tries + 1);
      });
    };
    cancel = after(READ_TIMEOUT_MS, () => {
      failed("答えがありません");
    });
    const take = (outcome: Outcome) => {
      if (!outcome.ok) {
        failed(refusalText(outcome.refusal));
        return;
      }
      if (wanted === null) return;
      const view = seen(outcome.view);
      const newer = isNewer(view, wanted.view);
      const enough = has() || newer;
      // もう開いていないものの、新しくもない答えは、開いているものの中身を押し出すだけなので、渡さない。
      if (newer || carries(view, wanted.part)) opened(view);
      if (!enough) failed("答えが、いまの表示より古いものでした");
      else if (asking === own) cancel();
    };
    void answer.catch(unanswered).then(take);
  };

  return {
    want(view, part) {
      if (!view || !part) {
        wanted = null;
        held = null;
        stop();
        tell(null);
        return;
      }
      const isNew = wanted?.part.key !== part.key || wanted.view.document !== view.document;
      if (isNew) held = null;
      wanted = { view, part };
      const has = !lacks(seen(view), part);
      if (isNew || has) tell(null);
      const key = askedFor(view, part);
      // 開いたら、手元にあっても 1 度読む: アプリは、画面が最後に読んだものの中身を、変わったときに付けてくる。
      if (isNew || (!has && asking?.key !== key)) start(key);
    },
    seen,
    async forSending(view, part) {
      const here = seen(view);
      if (!lacks(here, part)) return here;
      const outcome = await part.read(view);
      // アプリは、いま読んだものを開いていると思っている。開いているものに戻す。
      if (wanted !== null && wanted.part.key !== part.key) start(askedFor(wanted.view, wanted.part));
      if (outcome?.ok !== true) return null;
      const full = withContent(view, contentIn(outcome.view));
      return lacks(full, part) ? null : full;
    },
  };
}
