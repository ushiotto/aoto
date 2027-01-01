// トラックの曲の並びの、ただ 1 つの持ち主。並びは、読んだときと、変わったときにだけ、表示に付いて届く (付かないトラックには、番号だけが
// ある)。ここは、届いた並びを番号と一緒に持ち、そのあとに届く表示に、番号が合えば入れる。合うものが無ければ読む。部品は読まない。
//
// アプリから届いた表示 (`SentView`) は、ここを通って初めて、画面の表示 (`View`) になる: 通し忘れると、型が合わない。無い並びは null で、
// 空の並びとは違う。
//
// React にも Tauri にも時計にも依存しない (読み方と待ち方は引数で受け取る)。
import { drawnDisk } from "./onDisk";
import type { PlacementSummary, SentView, Track, TrackId, View } from "../types";
import { READ_TIMEOUT_MS, readAgainMs } from "./openPart";
import type { SentOutcome } from "./refusal";
import { lacksSongs } from "./songContent";
import { isNewer } from "./viewOrder";

/** ある番号の並び。 */
interface Held {
  at: number;
  placements: PlacementSummary[];
}

export interface HeldSongs {
  /** 届いた表示に、曲の並びを入れて返す。待たない。無い並びがあれば、読みはじめる。 */
  seen: (sent: SentView) => View;
}

export interface HeldSongsDeps {
  /** いまの状態を読む。答えには、すべての並びが付く。 */
  read: () => Promise<SentOutcome>;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** 読んだ答え。並びは、すべて付いている。 */
  filled: (view: View) => void;
}

export function createHeldSongs({ read, after, filled }: HeldSongsDeps): HeldSongs {
  let held = new Map<TrackId, Held>();
  /** いちばん新しい表示。並びを持つのは、その文書のものだけ。 */
  let newest: SentView | null = null;
  /** `newest` に、無い並びがあるか。 */
  let isShort = false;
  /** 読んでいるか、読み直すのを待っている。1 度に 1 つだけ。 */
  let asking = false;

  const keep = ({ project }: SentView) => {
    for (const { id, song } of project.tracks) {
      // 順番が入れ替わって届いた、古い並びに戻さない。
      if (song?.placements && (held.get(id)?.at ?? -1) < song.at)
        held.set(id, { at: song.at, placements: song.placements });
    }
  };
  const drawn = ({ on_disk: disk, ...sent }: SentView, own: ReadonlyMap<TrackId, Held>): View => {
    const tracks = sent.project.tracks.map(({ song, ...track }): Track => {
      if (song === undefined) return track;
      const known = own.get(track.id);
      const placements = song.placements ?? (known?.at === song.at ? known.placements : null);
      return { ...track, song: { at: song.at, placements } };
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
    const newer = newest === null || isNewer(sent, newest);
    if (newest?.document !== sent.document) {
      // 替わる前の文書の、遅れて届いた表示。描かれないので、読みもしない。
      if (!newer) return drawn(sent, new Map());
      held = new Map();
    }
    if (newer) {
      newest = sent;
      const here = new Set(sent.project.tracks.map(({ id }) => id));
      for (const id of held.keys()) if (!here.has(id)) held.delete(id);
    }
    keep(sent);
    const view = drawn(sent, held);
    // 遅れて届いた古い表示の並びで、そろうこともある (画面へは、viewOrder.ts の `completed` が入れる)。
    isShort = lacksSongs(newer || newest === null ? view : drawn(newest, held));
    if (isShort && !asking) ask(0);
    return view;
  };
  return { seen };
}
