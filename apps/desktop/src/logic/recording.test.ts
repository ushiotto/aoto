import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { recording, TAKE, takeResult } from "../test/recordingScene";
import { requestToCli } from "./cli";
import { hearRecording, stopRequest, withRecording, type Heard } from "./recording";
import { INITIAL_SESSION, sessionReducer } from "./session";

const DOC = "00000000000000a1.0";
const at = (sequence: string, rest: Partial<Heard> = {}): Heard => ({ document: DOC, sequence, ...rest });
const live = (state: "opening" | "recording" | "finishing", frames = 0) => recording({ state, frames });

test("the newer number wins, whichever way the answers and the notices cross", () => {
  const started = at("5", { recording: live("opening") });
  const ended = at("7", { take: takeResult() });
  expect(hearRecording(null, started)).toEqual(started);
  expect(hearRecording(started, ended)).toEqual(ended);
  // 遅れて届いた、前のもの。終わった録音は、また始まったように見えない。
  expect(hearRecording(ended, started)).toBe(ended);
  expect(hearRecording(ended, view({ sequence: "6", recording: live("recording") }))).toBe(ended);
  // 捨てたテイクの結果は、新しい番号で消える。
  expect(hearRecording(ended, at("8"))).toEqual(at("8"));
});

test("within one number only the progress of the same take moves, and never backwards", () => {
  const now = at("5", { recording: live("recording", 48_000) });
  expect(hearRecording(now, at("5", { recording: live("recording", 96_000) })).recording?.frames).toBe(96_000);
  expect(hearRecording(now, at("5", { recording: live("finishing", 48_000) })).recording?.state).toBe("finishing");
  for (const older of [live("recording", 47_999), live("recording", 48_000), live("opening", 99_000)])
    expect(hearRecording(now, at("5", { recording: older }))).toBe(now);
  const other = recording({ take: "00000000000000d1.9", frames: 99_000 });
  expect(hearRecording(now, at("5", { recording: other }))).toBe(now);
  expect(hearRecording(now, at("5"))).toBe(now);
});

test("a take that could not become a clip ends on screen, whichever of its notices comes first", () => {
  const publishing = at("7", { recording: recording({ state: "publishing" }) });
  const kept = at("8", { take: takeResult({ fate: { state: "kept", why: "the slot is taken" } }) });
  expect(hearRecording(publishing, kept)).toEqual(kept);
  expect(hearRecording(kept, publishing)).toBe(kept);
});

test("a number that cannot be read is not taken, another run of the app is", () => {
  const now = at("5", { recording: live("recording") });
  expect(hearRecording(now, at("x"))).toBe(now);
  const restarted = { document: "00000000000000a2.0", sequence: "0" };
  expect(hearRecording(now, restarted)).toEqual(restarted);
});

test("the view on screen carries the newest recording, and stays the same object when nothing moved", () => {
  const shown = view({ sequence: "5" });
  expect(withRecording(shown, null)).toBe(shown);
  expect(withRecording(null, at("5"))).toBeNull();
  expect(withRecording(shown, at("5"))).toBe(shown);
  const heard = at("6", { recording: live("recording") });
  const drawn = withRecording(shown, heard);
  expect(drawn?.recording).toBe(heard.recording);
  expect(withRecording(drawn, heard)).toBe(drawn);
  expect(withRecording(drawn, at("7", { take: takeResult() }))).toEqual({ ...shown, take: takeResult() });
});

test("every event that carries a view or a notice moves the recording on screen", () => {
  const shown = view({ sequence: "5", recording: live("opening") });
  const first = sessionReducer(INITIAL_SESSION, { kind: "loaded", view: shown });
  const change = at("5", { recording: live("recording", 10) });
  const told = sessionReducer(first, { kind: "recording", change });
  expect(told.view?.recording?.frames).toBe(10);
  // 前の答えが遅れて届いても、読み直しが同じ番号でも、戻らない。
  expect(sessionReducer(told, { kind: "loaded", view: shown }).view?.recording?.frames).toBe(10);
  // 新しい表示が、録音の終わりより前のものでも (知らせのほうが先に着いた)、終わったまま。
  const ended = sessionReducer(told, { kind: "recording", change: at("9", { take: takeResult() }) });
  const late = sessionReducer(ended, { kind: "loaded", view: view({ sequence: "8", recording: live("recording") }) });
  expect(late.view?.sequence).toBe("8");
  expect([late.view?.recording, late.view?.take]).toEqual([undefined, takeResult()]);
  // 録音の知らせは、下の帯も、選んであるものも変えない。
  expect({ ...told, view: null, heard: null }).toEqual({ ...first, view: null, heard: null });
});

test("the recording is asked to end by its take and document, so edits in between do not stop the stop", () => {
  expect(stopRequest(recording())).toEqual({ op: "record_stop", take: TAKE, expected_document: DOC });
  expect(requestToCli(stopRequest(recording()))).toBe(`aoto --live record-stop ${TAKE} --expected-document ${DOC}`);
});
