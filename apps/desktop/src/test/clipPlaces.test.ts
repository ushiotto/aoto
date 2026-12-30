// クリップを置けるところの、答え合わせ。答え (src/test/rules/) は、本物の Command を実行したもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it, test } from "vitest";
import { carryOf, type Carry } from "../logic/clipMoves";
import { CLIP_PLACES, PROJECT as CLIPS } from "./rules/clipPlaces";

type Place = (typeof CLIP_PLACES)[number];

/** クリップを運んで、そのスロットの上に来たときに、画面が見せること。 */
function landingOf({ way, clip, to }: Place): Carry["landing"] {
  const from = { track: 0, scene: 0 };
  return carryOf(CLIPS, { way, clip, from, over: to }, null, null)?.landing ?? null;
}
/** アプリの理由 1 つに、画面の言葉 1 つ。 */
const CLIP_WORDS: Readonly<Record<string, string>> = {
  NeedsAudioTrack: "オーディオトラックにだけ",
  NeedsInstrumentTrack: "オーディオトラックに置けません",
  SlotTaken: "もうクリップがあります",
};

const refused = CLIP_PLACES.filter((place) => String(place.refused) in CLIP_WORDS);
const others = CLIP_PLACES.filter((place) => !refused.includes(place));

it.each(refused)("clip $clip cannot $way to $to: $refused", (place) => {
  expect(landingOf(place)?.refusal).toContain(CLIP_WORDS[String(place.refused)]);
});

const shownAt = (place: Place): string => {
  const landing = landingOf(place);
  return landing === null ? "no place" : (landing.refusal ?? "lands");
};

test("a clip lands wherever the app takes it, and a bus shows no place at all", () => {
  const shown = others.map((place) => `${String(place.refused)}: ${shownAt(place)}`);
  expect(new Set(shown)).toEqual(new Set(["null: lands", "NoClips: no place"]));
});
