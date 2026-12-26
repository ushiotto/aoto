// オーディオクリップの値を掴んでいる・待っているあいだに、クリップや音が替わったとき (src/logic/hand.ts)。
import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { project, view } from "../test/fixtures";
import { passed, refused, stage } from "../test/handStage";
import type { Asset, AudioClip, View } from "../types";
import { CLIP_KNOBS } from "./chain";
import { commandsNow, withHand } from "./hand";
import { soundClipIn } from "./clips";
import { clipKey } from "./owner";

const COPY: Asset = { ...BREAK, id: 71 };
const OTHER: Asset = { ...BREAK, source: { ...BREAK.source, content: { bytes: 1, sha256: "other" } } };
const OWNER = clipKey(51);

const at = (revision: number, change: Partial<AudioClip> = {}, more: Partial<View> = {}, assets = [BREAK, COPY]) =>
  view({
    revision,
    sequence: String(revision),
    project: project({
      tracks: [loops([{ ...audioClip({ id: 51 }), audio: { ...audioClip({ id: 51 }).audio, ...change } }])],
      assets,
    }),
    ...more,
  });
const LOOPED = { looping: true, loop_span: { start: 12_000, end: 36_000 } };

function open(first = at(2)) {
  const on = stage();
  on.on({ kind: "foreign", view: first });
  const audio = () => {
    const { hand } = on.state;
    return hand.seen && soundClipIn(withHand(hand, hand.seen.project), 51)?.clip.audio;
  };
  return { ...on, audio };
}

const CHANGES = [
  ["another file with the same content", at(3, { asset: 71 })],
  ["new content under the same file", at(3, {}, {}, [OTHER, COPY])],
  ["no clip in the slot", { ...at(3), project: project({ tracks: [loops([null])], assets: [BREAK] }) }],
  [
    "another clip in the slot",
    { ...at(3), project: project({ tracks: [loops([audioClip({ id: 52 })])], assets: [BREAK] }) },
  ],
  ["another document with the same clip", at(2, {}, { document: "00000000000000a1.1", sequence: "3" })],
] as const;

test.each(CHANGES.flatMap(([what, after]) => CLIP_KNOBS.map((param) => [param, what, after] as const)))(
  "%s is let go as soon as there is %s, even if no value moved",
  (param, _what, after) => {
    const { on, press, move, values, state } = open();
    press("a", { owner: OWNER, params: [param] });
    expect(state.hand.drag).not.toBeNull();
    on({ kind: "foreign", view: after });
    expect(state.hand.drag).toBeNull();
    move("a", 0.5);
    expect(values()).toEqual([]);
  },
);

test("an own operation that replaces the sound drops the value still waiting", () => {
  const { on, press, move, state, audio } = open();
  press("a", { owner: OWNER, params: ["clip_start"] });
  move("a", 0.5);
  expect(audio()?.start).toBe(24_000);
  on({ kind: "delivered", edit: null, delivery: passed(at(3, {}, {}, [OTHER, COPY])) });
  expect(state.hand.edits).toEqual([]);
  expect(state.hand.drag).toBeNull();
  expect(audio()?.start).toBe(0);
});

test("both edges moved one after the other are shown together, and the refused one takes the other with it", () => {
  const { press, move, release, answer, audio } = open(at(2, LOOPED));
  press("a", { owner: OWNER, params: ["clip_loop_start"] });
  move("a", 0.1);
  release("a");
  press("b", { owner: OWNER, params: ["clip_loop_end"] });
  move("b", -0.1);
  release("b");
  expect(audio()?.loop_span).toEqual({ start: 16_800, end: 31_200 });
  answer(0, refused("rejected"));
  expect(audio()?.loop_span).toEqual(LOOPED.loop_span);
});

test("a value of the same clip that another edit left alone stays held", () => {
  const { on, press, state } = open();
  press("a", { owner: OWNER, params: ["clip_gain_db"] });
  on({ kind: "foreign", view: at(3, { transpose: 3 }) });
  expect(state.hand.drag?.grip).toBe("a");
});

const STICKING = { region: { start: 6000, end: 60_000 }, loop_span: { start: 6000, end: 60_000 }, start: 50_000 };
const PLACES = ["clip_region_start", "clip_region_end", "clip_loop_start", "clip_loop_end", "clip_start"] as const;

test.each(PLACES)("%s of a sound that got shorter is only shown until it is let go, then sent once", (param) => {
  const { press, move, release, audio, state } = open(at(2, STICKING));
  press("a", { owner: OWNER, params: [param] });
  move("a", -0.3);
  const shown = audio();
  expect(shown).not.toMatchObject(STICKING);
  expect(state.sent).toEqual([]);
  release("a");
  expect(state.sent).toHaveLength(1);
  expect(audio()).toEqual(shown);
});

test.each(PLACES.flatMap((param) => (["cancel", "gone"] as const).map((kind) => [param, kind] as const)))(
  "%s of a sound that got shorter is as it was after a drag that ends with %s",
  (param, kind) => {
    const { on, press, move, audio, state } = open(at(2, STICKING));
    press("a", { owner: OWNER, params: [param] });
    move("a", -0.3);
    on({ kind, grip: "a" });
    expect(state.sent).toEqual([]);
    expect(audio()).toMatchObject(STICKING);
  },
);

test("a press that was made on another sound holds nothing", () => {
  const { on, state } = open();
  const held = { owner: OWNER, sound: "another" };
  on({ kind: "press", grip: "a", held, params: ["clip_start"], pointer: [0] });
  expect(state.hand.drag).toBeNull();
});

test("a handle that goes away leaves the value that was already sent", () => {
  const { on, press, move, audio, state } = open(at(2, LOOPED));
  press("a", { owner: OWNER, params: ["clip_loop_start"] });
  move("a", 0.1);
  on({ kind: "gone", grip: "a" });
  expect(state.sent).toHaveLength(1);
  expect(audio()?.loop_span.start).toBe(16_800);
});

test("a waiting value is made into a command only for the sound it was made on", () => {
  const { press, move, state } = open();
  press("a", { owner: OWNER, params: ["clip_start"] });
  move("a", 0.5);
  const commands = state.sent.flatMap(({ edit }) =>
    [at(3), at(3, { asset: 71 })].map((later) => commandsNow(state.hand, edit, later.project)),
  );
  expect(commands).toMatchObject([[{ type: "clip_set_start", frame: 24_000 }], null]);
});
