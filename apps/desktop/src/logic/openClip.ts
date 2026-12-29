// 開いているクリップの中身の、ただ 1 つの持ち主。中身は、クリップを開いて読んだときと、変わったときにだけ、表示に付いて届く
// (src/logic/clipContent.ts)。ここは、届いた中身を持ち、そのあとに届く表示にも、番号が合えば入れる。合うものが無ければ読む。部品は読まない。
//
// 読んだ答えも、ほかと同じ表示 1 つ: 中身と要約は、いつも同じ状態のもの。画面が持つ表示より新しければ、表示ごと入れ替わる
// (届かなかった知らせがあっても、ここで追いつく)。
//
// React にも Tauri にも時計にも依存しない (読み方と待ち方は引数で受け取る)。
import type { ClipId, View } from "../types";
import { contentIn, lacks, withContent, type Content } from "./clipContent";
import { clipIn } from "./clips";
import { refusalText, type Outcome } from "./refusal";
import type { ClipRequest } from "./request";
import { openClip, type Chosen } from "./slots";
import { isNewer } from "./viewOrder";

export interface OpenClip {
  /** 画面が `view` で、スロットか配置 `selected` のクリップを開いている。中身が無ければ、届くまで読む。 */
  want: (view: View | null, selected: Chosen | null) => void;
  /** 画面に届いた表示に、開いているクリップの中身を入れて返す。待たない。 */
  seen: (view: View) => View;
  /** 送る依頼の元にする表示 `view` に、クリップ `clip` の、`view` のときの中身を足す。もう読めなければ null。 */
  forSending: (view: View, clip: ClipId) => Promise<View | null>;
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

const keyOf = (view: View, clip: ClipId) =>
  `${view.document} ${clip} ${clipIn(view.project, clip)?.clip.changed_at ?? ""}`;

export interface OpenClipDeps {
  /** クリップを読む。答えは、読んだときの表示に、その中身を付けたもの。 */
  read: (request: ClipRequest) => Promise<Outcome>;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** 開いているクリップを読んだ答え。 */
  opened: (view: View) => void;
  /** 開いているクリップを読めない理由。読めたか、別のクリップを開いたら null。 */
  unread: (why: string | null) => void;
}

export function createOpenClip({ read, after, opened, unread }: OpenClipDeps): OpenClip {
  /** 開いているクリップと、それを開いている、いちばん新しい表示。 */
  let wanted: { view: View; clip: ClipId } | null = null;
  /** 開いているクリップの、最後に届いた中身。 */
  let held: Content | null = null;
  /** 最後に始めた読み。`key` は、どのクリップの、いつの中身か。 */
  let asking: { key: string; stop: () => void } | null = null;
  let told: string | null = null;

  const tell = (why: string | null) => {
    if (why !== told) unread((told = why));
  };
  const stop = () => {
    asking?.stop();
    asking = null;
  };
  const seen = (view: View): View => {
    const content = contentIn(view);
    if (wanted === null || content?.clip.id !== wanted.clip) return withContent(view, held);
    // 順番が入れ替わって届いた、古い表示の中身に戻さない。
    if (held?.document !== content.document || held.changed_at < content.changed_at) held = content;
    return view;
  };
  const ask = (view: View, clip: ClipId): Promise<Outcome> | null => {
    const track = clipIn(view.project, clip)?.track.id;
    return track === undefined ? null : read({ op: "clip_detail", track: { id: track }, scene: { clip } });
  };
  /** 開いているクリップを読む。読めなくても、開いていて中身が無いあいだは、間をあけて読み直す。 */
  const start = (key: string, tries = 0) => {
    stop();
    const answer = wanted && ask(wanted.view, wanted.clip);
    if (answer === null) return;
    let cancel: () => void = nothing;
    const own = {
      key,
      stop: () => {
        cancel();
      },
    };
    asking = own;
    const has = () => wanted === null || !lacks(seen(wanted.view), wanted.clip);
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
      // もう開いていないクリップの、新しくもない答えは、開いているクリップの中身を押し出すだけなので、渡さない。
      if (newer || contentIn(view)?.clip.id === wanted.clip) opened(view);
      if (!enough) failed("答えが、いまの表示より古いものでした");
      else if (asking === own) cancel();
    };
    void answer.catch(unanswered).then(take);
  };

  return {
    want(view, selected) {
      const clip = view && openClip(view.project, selected)?.clip.id;
      if (!view || clip === null || clip === undefined) {
        wanted = null;
        held = null;
        stop();
        tell(null);
        return;
      }
      const isNew = wanted?.clip !== clip || wanted.view.document !== view.document;
      if (isNew) held = null;
      wanted = { view, clip };
      const has = !lacks(seen(view), clip);
      if (isNew || has) tell(null);
      const key = keyOf(view, clip);
      // 開いたら、手元にあっても 1 度読む: アプリは、画面が最後に読んだクリップの中身を、変わったときに付けてくる。
      if (isNew || (!has && asking?.key !== key)) start(key);
    },
    seen,
    async forSending(view, clip) {
      const here = seen(view);
      if (!lacks(here, clip)) return here;
      const outcome = await ask(view, clip);
      // アプリは、いま読んだものを開いていると思っている。開いているものに戻す。
      if (wanted !== null && wanted.clip !== clip) start(keyOf(wanted.view, wanted.clip));
      if (outcome?.ok !== true) return null;
      const full = withContent(view, contentIn(outcome.view));
      return lacks(full, clip) ? null : full;
    },
  };
}
