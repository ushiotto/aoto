import { expect, test } from "vitest";
import { audioLost, audioStatus } from "../test/fixtures";
import { recording } from "../test/recordingScene";
import type { Preview, PreviewSound, PreviewState } from "../types";
import {
  askedFor,
  choosingToggle,
  followToggle,
  hearingOf,
  leaving,
  levelStep,
  levelText,
  peakText,
  playRequest,
  SOUND_STOP,
  TWICE_MS,
  whySilent,
} from "./preview";

const KICK = { path: "/s/kick.wav", seen: "k" };
const heard = (change: Partial<Omit<PreviewSound, "state">> & PreviewState): Preview => ({
  settings: { level_db: -12, on_choosing: false },
  sound: { turn: 4, path: KICK.path, peak_db: 6, samples_over_0db: 0, gaps: 0, ...change },
});
const ENDED = heard({ state: "ended" });
const WAITING = { state: "waiting", at: { bar: 5, beat: 1, tick: 0 } } as const;
const at = (level: number) =>
  audioStatus({ preview: { settings: { level_db: level, on_choosing: false }, sound: null } });

test("a press asks for the sound it was chosen as", () => {
  expect(playRequest(KICK, false)).toEqual({ op: "sound_play", ...KICK, over: false });
});

const status = (preview: Preview) => audioStatus({ preview });

test("leaving a sound ends it only while it is heard", () => {
  expect(leaving(status(heard({ state: "reading" })), KICK.path)).toEqual(SOUND_STOP);
  expect(leaving(status(heard({ state: "playing" })), KICK.path)).toEqual(SOUND_STOP);
  expect(leaving(status(heard(WAITING)), KICK.path)).toEqual(SOUND_STOP);
  expect(leaving(status(heard({ state: "ended" })), KICK.path)).toBeNull();
  expect(leaving(status(heard({ state: "playing" })), "/s/other.wav")).toBeNull();
});

test("the level moves by 3 dB and stops at its ends", () => {
  expect(levelStep(at(-12), 1)).toEqual({ op: "sound_play_set", level_db: -9 });
  expect(levelStep(at(-1), 1)).toEqual({ op: "sound_play_set", level_db: 0 });
  expect(levelStep(at(0), 1)).toBeNull();
  expect(levelStep(at(-69), -1)).toEqual({ op: "sound_play_set", level_db: -70 });
  expect(levelStep(at(-70), -1)).toBeNull();
  expect(levelText(ENDED)).toBe("-12 dB");
  expect(followToggle(at(0))).toEqual({ op: "sound_play_set", follow_tempo: true });
  expect(choosingToggle(at(0))).toEqual({ op: "sound_play_set", on_choosing: true });
});

test("nothing can be heard without an output, or while a take is recorded", () => {
  expect(whySilent(audioStatus(), {})).toBeNull();
  expect(whySilent(null, {})).toContain("出力が動いていない");
  expect(whySilent(audioLost(), {})).toContain("出力が動いていない");
  expect(whySilent(audioStatus(), { recording: recording() })).toContain("録音しているあいだ");
});

test("a sound goes over 0 dB only when it is asked for again after it was too loud", () => {
  const first = askedFor(heard({ turn: 3, state: "too_loud" }), KICK, null, 1000);
  expect(first).toEqual({ ...KICK, over: false, after: 3, at: 1000, why: null });
  const loud = heard({ turn: 4, state: "too_loud" });
  const later = 1000 + TWICE_MS;
  expect(askedFor(loud, KICK, first, later).over).toBe(true);
  expect(askedFor(loud, KICK, first, later - 1).over, "続けて 2 度押しただけ").toBe(false);
  expect(askedFor(heard({ turn: 3, state: "too_loud" }), KICK, first, later).over, "前の頼みの答え").toBe(false);
  expect(askedFor(loud, { ...KICK, seen: "new" }, first, later).over, "書き換えられた").toBe(false);
  expect(askedFor(heard({ state: "ended" }), KICK, first, later).over).toBe(false);
  const why = { text: "断られた", full: "断られた", lost: false };
  expect(askedFor(loud, KICK, { ...first, why }, later).over).toBe(false);
  expect(askedFor(heard({ state: "ended" }), KICK, { ...first, over: true }, 1001).over, "許しは続く").toBe(true);
});

test("the panel says what became of the chosen sound", () => {
  const asked = askedFor(heard({ turn: 3, state: "ended" }), KICK, null, 0);
  expect(hearingOf(heard({ state: "playing" }), KICK, asked)).toEqual({ going: true, said: null });
  expect(hearingOf(ENDED, KICK, asked)).toEqual({ going: false, said: null });
  const loud = heard({ state: "too_loud", peak_db: 40 });
  expect(hearingOf(loud, KICK, asked).said?.text).toBe(
    "0 dB を超えるので止めました。もう 1 度押すと、このまま鳴らします",
  );
  expect(hearingOf(loud, KICK, null).said?.text).toBe("0 dB を超えるので止めました");
  expect(hearingOf(loud, { ...KICK, path: "/s/other.wav" }, null).said).toBeNull();
  const refusal = { kind: "sound_changed", message: "changed" } as const;
  expect(hearingOf(heard({ state: "failed", refusal }), KICK, asked).said).toMatchObject({ lost: true });
  const why = { text: "断られた", full: "すべて", lost: false };
  expect(hearingOf(ENDED, KICK, { ...asked, why }).said).toEqual(why);
});

test("the peak, the values over 0 dB and the gaps come from the meters of the same press", () => {
  expect(peakText(ENDED, KICK.path, null)).toBe("ピーク +6.0 dB");
  const live = { turn: 4, seconds: 1, peak_db: 7.25, samples_over_0db: 1200, gaps: 1 };
  expect(peakText(ENDED, KICK.path, live)).toBe("ピーク +7.3 dB、0 dB 超え 1,200、途切れ 1 回");
  expect(peakText(ENDED, KICK.path, { ...live, turn: 5 })).toBe("ピーク +6.0 dB");
  expect(peakText(ENDED, "/s/other.wav", null)).toBeNull();
  expect(peakText(heard({ peak_db: null, state: "ended" }), KICK.path, null)).toBe("無音");
  expect(peakText(heard({ peak_db: null, state: "reading" }), KICK.path, null)).toBeNull();
});

test("a sound that waits says the place it starts from, and can be stopped", () => {
  expect(peakText(heard({ ...WAITING, peak_db: null }), KICK.path, null)).toBe("5:1:000 から鳴ります");
  expect(peakText(heard(WAITING), KICK.path, null)).toBe("5:1:000 から鳴ります、ピーク +6.0 dB");
  expect(peakText(heard(WAITING), "/s/other.wav", null)).toBeNull();
  expect(hearingOf(heard(WAITING), { ...KICK }, null)).toEqual({ going: true, said: null });
});
