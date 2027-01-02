// トラックの並び (スロットと、曲の配置) の、ただ 1 つの持ち主。並びは、読んだときと、変わったときにだけ、表示に付いて届く (付かないトラックには、番号だけが
// ある)。ここは、届いた並びを番号と一緒に持ち、そのあとに届く表示に、番号が合えば入れる。合うものが無ければ読む。部品は読まない。
//
// アプリから届いた表示 (`SentView`) は、ここを通って初めて、画面の表示 (`View`) になる: 通し忘れると、型が合わない。無い並びは null で、
// 空の並びとは違う。
//
// React にも Tauri にも時計にも依存しない (読み方と待ち方は引数で受け取る)。
import { drawnDisk } from "./onDisk";
import type { SentView, Track, TrackId, TrackSummary, View } from "../types";
import { READ_TIMEOUT_MS, readAgainMs } from "./openPart";
import type { SentOutcome } from "./refusal";
import { filledFrom, lacksLists, withLists, type Lists } from "./toldLists";
import { isNewer } from "./viewOrder";

/** 1 つのトラックの、いちばん新しい並び。 */
type Held = Partial<Lists<TrackSummary>>;
/** `own` に並びが付いていて、`known` より新しければ、それ。順番が入れ替わって届いた、古い並びに戻さない。 */
const newer = <T extends { at: number; list?: unknown }>(own: T | undefined, known: T | undefined): T | undefined =>
  own?.list !== undefined && (known?.at ?? -1) < own.at ? own : known;

export interface HeldLists {
  /** 届いた表示に、並びを入れて返す。待たない。無い並びがあれば、読みはじめる。 */
  seen: (sent: SentView) => View;
  /** 送る依頼の元にする表示 `view` に、`view` のときの並びを足す。もう読めなければ null。 */
  forSending: (view: View) => Promise<View | null>;
}

export interface HeldListsDeps {
  /** いまの状態を読む。答えには、すべての並びが付く。 */
  read: () => Promise<SentOutcome>;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** 読んだ答え。並びは、すべて付いている。 */
  filled: (view: View) => void;
}

export function createHeldLists({ read, after, filled }: HeldListsDeps): HeldLists {
  const held = new Map<TrackId, Held>();
  /** いちばん新しい表示。並びを持つのは、その文書のものだけ。 */
  let newest: SentView | null = null;
  /** `newest` に、無い並びがあるか。 */
  let isShort = false;
  /** 読んでいるか、読み直すのを待っている。1 度に 1 つだけ。 */
  let asking = false;

  const keep = ({ project }: SentView) => {
    for (const { id, clips, song } of project.tracks) {
      const known = held.get(id);
      const [slots, placed] = [newer(clips, known?.clips), newer(song, known?.song)];
      held.set(id, { ...(slots && { clips: slots }), ...(placed && { song: placed }) });
    }
  };
  const drawn = ({ on_disk: disk, ...sent }: SentView, own: ReadonlyMap<TrackId, Held>): View => {
    const tracks = sent.project.tracks.map(({ clips, song, ...track }): Track => {
      const known = own.get(track.id);
      return {
        ...track,
        clips: filledFrom(clips, known?.clips),
        ...(song && { song: filledFrom(song, known?.song) }),
      };
    });
    return { ...sent, ...drawnDisk(disk), project: { ...sent.project, tracks } };
  };
  /** いちばん新しい表示に無い並びを読む。読めなければ、間をあけて (`tries` 回めは、倍ずつ延ばして) 読み直す。 */
  const ask = (tries: number) => {
    asking = true;
    let isOver = false;
    const finish = (answered: View | null) => {
      // 待つのをやめたあとに届いた答えも、描く (いま出ているものより新しいことがある)。
      if (answered !== null) filled(answered);
      if (isOver) return;
      isOver = true;
      cancel();
      asking = isShort;
      if (!isShort) return;
      after(readAgainMs(tries), () => {
        asking = false;
        if (isShort) ask(tries + 1);
      });
    };
    const cancel = after(READ_TIMEOUT_MS, () => {
      finish(null);
    });
    void read()
      .then((outcome) => (outcome.ok ? seen(outcome.view) : null))
      .catch(() => null)
      .then(finish);
  };
  const seen = (sent: SentView): View => {
    const isNewest = newest === null || isNewer(sent, newest);
    if (newest?.document !== sent.document) {
      // 替わる前の文書の、遅れて届いた表示。描かれないので、読みもしない。
      if (!isNewest) return drawn(sent, new Map());
      held.clear();
    }
    if (isNewest) {
      newest = sent;
      const here = new Set(sent.project.tracks.map(({ id }) => id));
      for (const id of held.keys()) if (!here.has(id)) held.delete(id);
    }
    keep(sent);
    const view = drawn(sent, held);
    // 遅れて届いた古い表示の並びで、そろうこともある (画面へは、viewOrder.ts の `completed` が入れる)。
    isShort = lacksLists((isNewest || newest === null ? view : drawn(newest, held)).project);
    if (isShort && !asking) ask(0);
    return view;
  };
  return {
    seen,
    async forSending(view) {
      if (!lacksLists(view.project)) return view;
      const outcome = await read();
      const full = outcome.ok ? withLists(view, seen(outcome.view)) : view;
      return lacksLists(full.project) ? null : full;
    },
  };
}
