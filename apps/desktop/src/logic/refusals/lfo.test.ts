import { expect, test } from "vitest";
import { CUTOFF, NAMES } from "../../test/refusals";
import { lfoText } from "./lfo";

const missing = (device: number) => lfoText({ name: "no_such_target", of: { target: { ...CUTOFF, device } } }, NAMES);

test("the controls have the names of the panel, and shares are in percent", () => {
  expect(lfoText({ name: "rate", of: { rate: { hz: 40 } } }, NAMES)).toBe(
    "LFO の速さは、1 周 0.0625〜256 拍か、0.01〜20 Hz です。40 Hz にはできません",
  );
  expect(lfoText({ name: "phase", of: { found: -0.5 } }, NAMES)).toBe(
    "LFO の始まりは 0 から 100 % です。-50 % にはできません",
  );
});

test("a target that is gone is only that", () => {
  expect(missing(104)).toBe("LFO の先の「Bass 4 Filter」の「Cutoff」が、このトラックにありません");
  expect(missing(999)).toBe("そのデバイスは、もうありません");
});
