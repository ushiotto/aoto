// 曲の全体の帯: 途中のもの (src/test/unfinishedCases.ts) と、帯のテストの土台。
import { vi } from "vitest";
import { down, move, settled, up } from "./chainHarness";
import { project, track, transport } from "./fixtures";
import { press } from "./screenSteps";
import { FIRST } from "./songEditor";
import { placement } from "./songRoll";
import { songProject } from "./songTracks";
import type { Unfinished } from "./unfinishedCases";

// 64 拍 (16 小節) が 800 px: 1 拍 12.5 px。
export const SONG = songProject([...FIRST, placement(5, 56, 64)], [placement(4, 0, 16)]);
/** 同じ長さで、配置が違う曲。 */
export const LONGER = songProject(FIRST, [placement(5, 56, 64)]);

/** 曲の全体の帯。曲の全体が 800 px。 */
export function overview(): HTMLElement {
  const found = document.querySelector<HTMLElement>(".overview-strip");
  if (found === null) throw new Error("曲の全体の帯がありません");
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 800, 28));
  return found;
}
/** 帯の枠の、左の端と幅。 */
export const frame = () => {
  const found = document.querySelector<HTMLElement>(".overview-frame");
  return [found?.style.left, found?.style.width];
};
export const isWhole = () => document.querySelector(".overview-frame.whole") !== null;
export const headLeft = () => document.querySelector<HTMLElement>(".overview-head")?.style.left;
/** 見ている小節の読み上げ。 */
export const sightSaid = () =>
  Array.from(document.querySelectorAll("main.song > output"), (own) => own.textContent).join("");

const LOOPED = (start: number, end: number) =>
  project({ tracks: [track()], transport: transport({ loop: { enabled: true, start, end } }) });

export const OVERVIEW_CASES: Unfinished[] = [
  {
    what: "the sight of the song being pulled",
    owner: "hooks/useOverview.ts",
    begin: async () => {
      await press("Song");
      await settled();
      const strip = overview();
      down(strip, 400);
      move(strip, 500);
      return () => {
        move(strip, 600);
        up(strip, 600);
      };
    },
    trace: ".overview-strip.pulling",
    // 曲の長さが替わった。
    from: LOOPED(0, 64),
    gone: LOOPED(0, 128),
  },
];
