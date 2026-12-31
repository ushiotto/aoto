import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { AssetState, SamplesChange, SampleState } from "../types";
import { newestSamples, withSamples } from "./samplesChange";

const sample = (asset: number, state: SampleState["state"]): SampleState => ({
  asset,
  state,
  bytes: 1,
  form: "sound" as const,
  broken_samples: 0,
});
const file = (asset: number, state: AssetState["state"]): AssetState => ({
  asset,
  file: `${asset}.wav`,
  state,
  checked: "length",
});
/** 番号 `sequence` の表示。1 つめの音を、まだ読んでいる。 */
const at = (sequence: string) =>
  view({ sequence, samples: [sample(1, "loading")], asset_files: [file(1, "ok"), file(2, "ok")] });
const { document } = view();
/** 5 番の編集のあとで、読み込みが 2 つ進んだ。 */
const CHANGE: SamplesChange = {
  document,
  since: "5",
  sequence: "7",
  samples: [sample(1, "missing")],
  files: [file(1, "missing")],
};

test("the news fits every view since the last change of the project, also when the news before it was lost", () => {
  for (const sequence of ["5", "6"]) {
    expect(withSamples(at(sequence), CHANGE)).toEqual({
      ...at("7"),
      samples: CHANGE.samples,
      asset_files: [file(1, "missing"), file(2, "ok")],
    });
  }
  expect(withSamples(at("5"), null)).toEqual(at("5"));
});

test("a view of an older or newer project, or of another one, is left alone", () => {
  // 自分の編集 (5 番) の答えがまだ届いていない。もっと新しい表示が、もう届いている。番号が読めない。
  for (const shown of [at("4"), at("7"), at("8"), at("x"), { ...at("5"), document: "00000000000000a1.1" }])
    expect(withSamples(shown, CHANGE)).toBe(shown);
  const long = { ...CHANGE, since: "9007199254740993", sequence: "9007199254740994" };
  const before = at("9007199254740992");
  expect(withSamples(before, long)).toBe(before);
});

test("a file the view does not list yet is added", () => {
  const shown = view({ sequence: "6" });
  expect(withSamples(shown, CHANGE).asset_files).toEqual(CHANGE.files);
});

test("the newest news is kept, whatever order they arrive in, and that of an app that was started again", () => {
  const older = { ...CHANGE, sequence: "6" };
  expect(newestSamples(older, null)).toBe(older);
  expect(newestSamples(CHANGE, older)).toBe(CHANGE);
  expect(newestSamples(older, CHANGE)).toBe(CHANGE);
  const again = { ...CHANGE, document: "00000000000000b2.0", since: "0", sequence: "1" };
  expect(newestSamples(again, CHANGE)).toBe(again);
});
