// 曲の画面: 途中のもの (unfinished.test.tsx) と、押して回る画面 (operationPresses.ts)。
import { act, fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import { external } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { project, track, transport, view } from "./fixtures";
import { press } from "./screenSteps";
import { placement } from "./songRoll";
import {
  change,
  changingSong,
  flag,
  openFlag,
  openTempo,
  paced,
  showChanging,
  showPaced,
  tempoFlag,
} from "./songSignature";
import { songProject } from "./songTracks";
import type { Unfinished } from "./unfinishedCases";

export const SONG_SCREENS: Record<string, () => Promise<unknown>> = {
  "the song, with a track away from it": async () => {
    const sources = [{ track: 10, source: "stopped" as const, next: null, target: null }];
    act(() => {
      external({ playhead: { ...view().playhead, sources } }, { op: "show" });
    });
    await press("Song");
    await screen.findByRole("main", { name: "曲" });
  },
  "a change of the signature in the song, opened": showChanging,
  "a change of the tempo in the song, opened": showPaced,
};

/** 曲の目盛り。全体 (8 小節 = 32 拍) が 800 px: 線は小節ごとで、100 px。 */
export function ruler(): HTMLElement {
  const found = screen.getByTitle(/^押すと、再生位置を移す/u);
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 800, 28));
  return found;
}
const LOOPED = (start: number, end: number) =>
  project({ tracks: [track()], transport: transport({ loop: { enabled: true, start, end } }) });

/** 曲の画面へ戻って、`key`。 */
const onSong = (key: object) => () => {
  const song = screen.getByRole("main", { name: "曲" });
  act(() => {
    song.focus();
  });
  fireEvent.keyDown(song, key);
};
const copyByKey = onSong({ key: "d", metaKey: true });

export const SONG_CASES: Unfinished[] = [
  {
    what: "a change of the signature being pulled",
    owner: "hooks/useLineDrag.ts",
    begin: async () => {
      await press("Song");
      await settled();
      ruler();
      const own = flag();
      down(own, 200);
      move(own, 300);
      return () => {
        move(own, 300);
        up(own, 300);
      };
    },
    trace: ".song-ruler.pulling",
    from: changingSong(change(8, 3)),
    gone: changingSong(),
  },
  {
    what: "a change of the signature opened in its panel",
    owner: "hooks/useFlagHand.ts",
    begin: async () => {
      await openFlag();
      const remove = screen.getByRole("button", { name: "消す" });
      return () => {
        fireEvent.click(remove);
      };
    },
    trace: ".song-signature-panel",
    from: changingSong(change(8, 3)),
    gone: changingSong(),
  },
  {
    what: "a change of the tempo being pulled",
    owner: "hooks/useLineDrag.ts",
    begin: async () => {
      await press("Song");
      await settled();
      ruler();
      const own = tempoFlag();
      down(own, 200);
      move(own, 300);
      return () => {
        move(own, 300);
        up(own, 300);
      };
    },
    trace: ".song-ruler.pulling",
    from: paced([8, 90]),
    gone: paced(),
  },
  {
    what: "a change of the tempo opened in its panel",
    owner: "hooks/useFlagHand.ts",
    begin: async () => {
      await openTempo();
      const remove = screen.getByRole("button", { name: "消す" });
      return () => {
        fireEvent.click(remove);
      };
    },
    trace: ".song-signature-panel",
    from: paced([8, 90]),
    gone: paced(),
  },
  {
    what: "the loop of the song being pulled",
    owner: "hooks/useLineDrag.ts",
    begin: async () => {
      await press("Song");
      await settled();
      down(ruler(), 510);
      move(ruler(), 690);
      return () => {
        move(ruler(), 690);
        up(ruler(), 690);
      };
    },
    trace: ".song-ruler.pulling",
    from: LOOPED(0, 8),
    gone: LOOPED(0, 12),
  },
  {
    what: "a placement of the song being moved",
    owner: "hooks/useLineDrag.ts",
    begin: async () => {
      await press("Song");
      await settled();
      const row = screen.getByRole("list", { name: /^T1 の曲/u });
      down(row, 110);
      move(row, 510);
      return () => {
        const [now = row] = screen.queryAllByRole("list", { name: /^T1 の曲/u });
        move(now, 510);
        up(now, 510);
      };
    },
    trace: ".song-landing",
    from: songProject([placement(1, 0, 8)]),
    gone: songProject([]),
  },
  {
    what: "a key on a placement that waits for its second press",
    owner: "hooks/useTwice.ts",
    begin: async () => {
      await press("Song");
      await settled();
      const row = screen.getByRole("list", { name: /^T1 の曲/u });
      down(row, 110);
      up(row, 110);
      copyByKey();
      return copyByKey;
    },
    trace: ".song-landing",
    from: songProject([placement(1, 0, 8), placement(2, 8, 16)]),
    gone: songProject([placement(2, 8, 16)]),
  },
  {
    what: "several placements chosen",
    owner: "hooks/useSongChoice.ts",
    begin: async () => {
      await press("Song");
      await settled();
      onSong({ key: "a", metaKey: true })();
      // いくつも選んでいなければ、この端は動かない (曲の頭)。
      return onSong({ key: "ArrowLeft", altKey: true });
    },
    trace: ".song-count",
    from: songProject([placement(1, 0, 8), placement(2, 8, 16)]),
    gone: songProject([placement(2, 8, 16)]),
  },
];
