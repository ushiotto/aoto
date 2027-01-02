// スロットの分からないトラックがあるあいだに、画面が言うこと: 「無い」「消した」とは言わない。
import { expect, test } from "vitest";
import { bounceUnready } from "../logic/bounceOrder";
import { deedChoices, followWords, setFollowAction } from "../logic/follow";
import { noBlank } from "../logic/midiAim";
import { performedName } from "../logic/performed";
import { slotTaken } from "../logic/premiseInto";
import { spotsAt } from "../logic/spread";
import type { Project } from "../types";
import { clip, FOLLOW, project, track, view } from "./fixtures";
import { HALF, SONG, unread } from "./unreadSlots";

test("nothing says that a clip is gone, or that there is none, when it is only not read", () => {
  expect([performedName(SONG, 11, 99), performedName(HALF, 11, 52)]).toEqual(["消したクリップ", "読んでいるクリップ"]);
  const choices = { what: "clip", scene: null, turns: 1, settled: false, replace: false, rate: "output" } as const;
  const why = ({ tracks }: Project) => tracks.slice(1, 2).flatMap((own) => bounceUnready(choices, own, null));
  expect([...why(SONG), ...why(HALF)]).toEqual([
    "このトラックに、クリップがありません",
    "このトラックのクリップを、まだ読んでいます",
  ]);
  expect(noBlank(SONG)).toContain("空のスロットがありません");
  expect(noBlank(HALF)).toContain("まだ読んでいます");
  const slot = { track: { id: 11 }, scene: { id: 1 } };
  const taken = (own: Project) => slotTaken(slot, view({ project: own }));
  expect(taken(SONG)).toContain("もう空ではない");
  expect(taken(HALF)).toContain("まだ読んでいます");
  const over = { over: { track: 90, scene: 2 }, pad: null };
  expect(spotsAt(SONG, 1, over)).toMatchObject({ scenes: [2] });
  expect(spotsAt(unread(SONG, 90), 1, over)).toContain("まだ読んでいます");
});

test("the clip that a follow action names stays among the choices, but no other clip can be chosen", () => {
  const follow = { ...FOLLOW, a: { type: "clip", clip: 53 } } as const;
  const named = clip({ id: 52, name: "Hook", launch: { mode: "trigger", quantize: null, follow } });
  const own = track({ id: 11, clips: [named, clip({ id: 53, name: "End" })] });
  const short = { ...own, clips: { at: 9, list: null } };
  expect(deedChoices(own, follow).labels["clip:53"]).toBe("→ 2 End");
  expect(deedChoices(short, follow).options).toContain("clip:53");
  expect(deedChoices(short, follow).labels["clip:53"]).toBe("→ 読んでいるクリップ");
  expect(followWords(short, named)).toContain("読んでいるクリップ");
  expect(setFollowAction({ track: 11, clip: 52 }, "clip:53")(project({ tracks: [short] }))).toBeNull();
});
