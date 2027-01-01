// つまみの動きを書くところの文: 書いているか、なぜ書かなかったか。
import { expect, test } from "vitest";
import { playhead, project, track } from "../test/fixtures";
import { armed, ARMED } from "../test/touchDesk";
import type { WriteRefusal } from "../types";
import { armWriting, refusalNote, writingTitle } from "./writing";

test("why nothing was written is told with the name of the knob", () => {
  const target = { type: "track_mix", param: "pan" } as const;
  const { id, name } = track({ id: 1007, name: "Lead" });
  const view = { ...armed(1), project: project({ tracks: [track({ id, name })] }) };
  const refusing = (...refused: WriteRefusal[]) => ({
    ...view,
    playhead: playhead({ writing: { ...ARMED, refused } }),
  });
  const told = refusing({ reason: "no_clip", track: id, target });
  expect(refusalNote(told)).toBe("線に書いていません (Lead pan): このトラックでは、起動したクリップが鳴っていません");
  expect(writingTitle(told)).toBe(refusalNote(told));
  expect(refusalNote(view)).toBeNull();
  expect(refusalNote(refusing({ reason: "master", track: null, target: null }))).toMatch(
    /^線に書いていません: マスター/u,
  );
  // クリップがなくなったのではなく、文書がいっぱい。
  expect(refusalNote(refusing({ reason: "document_full", track: id, target }))).toMatch(/曲全体.*上限/u);
  const late: WriteRefusal = { reason: "late", track: id, target };
  const two = refusing(
    { reason: "too_many_envelopes", track: id, target: { type: "track_mix", param: "volume_db" } },
    late,
  );
  expect(refusalNote(two)).toMatch(/^線に書いていません \(Lead pan\): .*もう終わっていました \(ほかに 1 つ\)$/u);
  const hands = [{ track: 1, clip: 1, target }];
  expect(writingTitle(armed(1, { ...ARMED, hands }))).toMatch(/^1 つのつまみ/u);
  const live = { turn: 1, clips: 0, knobs: 0 };
  expect(writingTitle({ ...armed(1), song_recording: live })).toMatch(/クリップに、ほかは曲の線に.*いまは入/u);
  expect(writingTitle({ ...armed(1), playhead: playhead(), song_recording: live })).toMatch(
    /どれも曲の線に.*いまは切/u,
  );
  // マクロは、マクロの名前で断り、書けたら、どの線になったかを言う。
  const macro = { type: "macro", macro: 14 } as const;
  expect(refusalNote(refusing({ reason: "too_many_envelopes", track: id, target: macro }))).toMatch(/\(Lead マクロ\)/u);
  const macros = [{ track: id, macro: 14, line: true, beside: [target] }];
  expect(writingTitle(armed(1, { ...ARMED, macros }))).toMatch(/マクロの線 1 本と、「パン」の自分の線 1 本/u);
  expect(armWriting(true)).toEqual({ type: "envelope_arm", armed: true });
});
