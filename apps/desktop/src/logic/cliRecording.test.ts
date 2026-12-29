import { expect, test } from "vitest";
import { isRecordingRequest, recordingLine } from "./cliRecording";

test("recording a performance is asked with the words of the CLI", () => {
  expect(recordingLine({ op: "song_record_start" })).toBe("aoto --live song-record-start");
  expect(recordingLine({ op: "song_record_stop", turn: 2, expected_revision: 3 })).toBe(
    "aoto --live song-record-stop 2 --expected-revision 3",
  );
  expect(recordingLine({ op: "song_record_cancel" })).toBe("aoto --live song-record-cancel");
});

test("only the requests about recordings are its lines", () => {
  expect(isRecordingRequest({ op: "take_list" })).toBe(true);
  expect(isRecordingRequest({ op: "monitor_listen", listening: true })).toBe(true);
  expect(isRecordingRequest({ op: "recover", journal: "a" })).toBe(false);
});
