// LFO の段を開いた画面: 途中のもの (unfinished.test.tsx) と、押して回る画面 (operationPresses.ts)。
import { act, fireEvent, screen } from "@testing-library/react";
import { external } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { HOLD, lfo, lfoSong, PAN } from "./lfoFixtures";
import { press } from "./screenSteps";
import type { Unfinished } from "./unfinishedCases";

export const openStrip = () => press("Bass のデバイスチェーン");
const pan = () => screen.getByRole("slider", { name: "LFO 1 が パン を動かす量" });
const enter = () => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
};
const fill = (name: string, value: string) => {
  const field = screen.getByRole("textbox", { name });
  field.focus();
  fireEvent.change(field, { target: { value } });
};
export async function openLfos() {
  act(() => {
    external({ project: lfoSong() }, { op: "show" });
  });
  await openStrip();
}
/** パンの先だけが、なくなった。 */
const UNMAPPED = lfoSong([lfo({ targets: lfo().targets.filter(({ target }) => target.type !== PAN.type) }), HOLD]);

export const LFO_CASES: Unfinished[] = [
  {
    what: "a depth being dragged",
    owner: "hooks/useLfoDial.ts",
    begin: async () => {
      await openStrip();
      down(pan(), 10);
      move(pan(), 60);
      return () => {
        move(pan(), 60);
        up(pan(), 60);
      };
    },
    trace: ".lfo-target .dial.dragging",
    from: lfoSong(),
    gone: UNMAPPED,
  },
  {
    what: "a depth being typed",
    owner: "hooks/useLfoDial.ts",
    begin: async () => {
      await openStrip();
      fireEvent.doubleClick(pan());
      fill("LFO 1 が パン を動かす量 の新しい値 (%)", "40");
      return enter;
    },
    trace: ".lfo-target .dial.typing",
    from: lfoSong(),
    gone: lfoSong([lfo({ targets: [{ target: PAN, depth: 0.2 }] }), HOLD]),
  },
  {
    what: "a rate being typed",
    owner: "components/LfoRate.tsx",
    begin: async () => {
      await openStrip();
      fireEvent.change(screen.getByRole("combobox", { name: "LFO 1 の速さ" }), { target: { value: "hz" } });
      fill("LFO 1 の速さ (Hz)", "3");
      return enter;
    },
    trace: "input.lfo-rate-input",
    from: lfoSong(),
    gone: lfoSong([lfo({ rate: { beats: 2 } }), HOLD]),
  },
  {
    what: "the targets being chosen for an LFO",
    owner: "hooks/useLfoMap.ts",
    begin: async () => {
      await openStrip();
      await press("LFO 1 の先を、つまみを押して選ぶ");
      return () => {
        // 数字のところ: 選んでいるのでなければ、押しても何も起きない。
        for (const part of document.querySelectorAll('[data-map="track_mix/id:10/volume_db"]')) fireEvent.click(part);
      };
    },
    trace: ".mixer .pickable",
    from: lfoSong(),
    gone: lfoSong([HOLD]),
  },
];

export const LFO_SCREENS: Record<string, () => Promise<unknown>> = {
  "two LFOs of a track": async () => {
    await openLfos();
    await settled();
  },
};
