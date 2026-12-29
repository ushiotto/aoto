// 押すことと、始める・終える・断られる・答えが遅れる・CLI が始めるを、でたらめに混ぜる: 1 度の押しが送るのは、多くて 1 つ。押し下げたときに
// 何かを選んでいたら、部品は変わらない。どの部品も、1 度しか押さないので、送ったものから、どの押しのものかが分かる。
import { expect, test, vi } from "vitest";
import { renderApp } from "./appHarness";
import { settled } from "./chainHarness";
import { openStrip } from "./lfoScreens";
import { serveLfos } from "./pressHarness";
import { PARTS, play, sentOf, SONG, wrong } from "./pressRandom";
import { press as open } from "./screenSteps";

vi.mock(import("../api"));

// 1 件が、ひと続きの手なので、分けられない。マシンが忙しいと 5 秒を超えるので、待つ時間を長くする。
test.each(Array.from({ length: 24 }, (_, seed) => seed))(
  "each press sends at most one thing, to whom it belonged when it went down (seed %i)",
  { timeout: 20_000 },
  async (seed) => {
    serveLfos(SONG);
    await renderApp();
    await openStrip();
    await open("音声の設定");
    await open("Map");
    await settled();
    const pressed = await play(seed);
    expect(wrong(pressed, sentOf())).toEqual([]);
    expect(pressed).toHaveLength(PARTS.length);
  },
);
