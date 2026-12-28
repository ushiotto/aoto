import { forWindow } from "../test/appRole";
import { expect, test } from "vitest";
import { audioDevice, audioReport, audioStatus, view } from "../test/fixtures";
import {
  chosenDevice,
  followChange,
  listingOf,
  newsSince,
  NO_AUDIO,
  seeListing,
  seeStatus,
  seeStatusFailure,
  type AudioSeen,
} from "./audio";
import { listErrorText, stateText } from "./audioText";

const report = audioReport();
const seen: AudioSeen = { ...NO_AUDIO, status: report.status, devices: report.devices ?? [], listed: 1 };

// レビュー (#90): 一覧も状態の番号で採っていたので、あとから届いた古い一覧が、設定する先を変えていた
// (既定が B の一覧 (状態 2) のあとに、既定が A の一覧 (状態 1) が届くと、状態は B のまま、選ぶ先が A になった)。
test("a device list is taken in the order the reads were started, whatever the status serial says", () => {
  const a = audioDevice({ id: "mock:a", is_default: true });
  const b = audioDevice({ id: "mock:b", is_default: true });
  const onB = audioStatus({ serial: 2, stream: null });
  const first = seeListing(seeStatus(NO_AUDIO, onB), { ticket: 2, devices: [b], inputs: [] });
  expect(chosenDevice(first)?.id).toBe("mock:b");
  // 先に始めた読み (1) の答えが、あとから届いた。採らない。
  const late = seeListing(first, { ticket: 1, devices: [a], inputs: [] });
  expect(late).toBe(first);
  expect(followChange(late)).toMatchObject({ device: { id: "mock:b" } });
  // 状態の番号が同じでも、古くても、あとに始めた読みの一覧は採る。
  const next = seeListing(first, { ticket: 3, devices: [a], inputs: [] });
  expect(chosenDevice(next)?.id).toBe("mock:a");
  expect(next.status).toBe(onB);
});

test("a list that could not be read is said so, and the last list stays", () => {
  const failed = seeListing(seen, { ticket: 2, error: "cannot list the output devices: busy" });
  expect(failed.devices).toBe(seen.devices);
  expect(listErrorText(failed)).toBe("デバイスの一覧を読めません: cannot list the output devices: busy");
  // 先に始めた読みの失敗は、あとの読みの一覧を消さない。
  expect(seeListing(failed, { ticket: 1, devices: [], inputs: [] })).toBe(failed);
  // 次に読めたら、消える。
  const again = seeListing(failed, { ticket: 3, devices: [], inputs: [] });
  expect(listErrorText(again)).toBeNull();
  expect(again.devices).toEqual([]);
  expect(listErrorText(NO_AUDIO)).toBeNull();
});

test("an answer to a list read becomes a listing with its ticket", () => {
  expect(listingOf(4, { ok: true, view: forWindow({ ...view(), audio: report }) })).toEqual({
    ticket: 4,
    devices: report.devices,
    inputs: report.inputs,
  });
  expect(listingOf(5, { ok: false, refusal: { kind: "audio", message: "no" } })).toEqual({ ticket: 5, error: "no" });
  // 一覧の付いていない答えは、読めなかったのと同じ。
  expect(listingOf(6, { ok: true, view: forWindow(view()) })).toEqual({
    ticket: 6,
    error: "the answer has no device list",
  });
});

test("a status that could not be read the first time is said so until one arrives", () => {
  expect(stateText(null)).toBe("読み込み中…");
  const unread = seeStatusFailure(NO_AUDIO, "no answer");
  expect(stateText(unread.status, unread.statusError)).toBe("音声の状態を読めません: no answer");
  const heard = seeStatus(unread, report.status);
  expect(heard.statusError).toBeNull();
  // もう状態を知っていれば、読めなかったことは、表示を変えない。
  expect(seeStatusFailure(seen, "no answer")).toBe(seen);
});

// レビュー (#90): 欄を開いているあいだ、知らせのたびにデバイスを調べ直していた。間に合わなかった回数 (xruns) や
// 開き直しの予定は、出来事を増やさずに知らせだけが届く: そのたびに調べ直すことはない。
test("the list is read again only for an event newer than the one it was last read for", () => {
  const started = audioStatus({ serial: 1, events: [{ serial: 1, kind: "started" }] });
  expect(newsSince(0, started)).toBe(1);
  expect(newsSince(1, started)).toBeNull();
  // 間に合わなかった回数だけが進んだ知らせ (状態の番号は進むが、出来事は増えない)。
  expect(newsSince(1, { ...started, serial: 9, xruns: 4 })).toBeNull();
  // 新しい出来事 (デバイスがいなくなった)。
  const lost = audioStatus({ serial: 10, events: [...started.events, { serial: 10, kind: "device_lost" }] });
  expect(newsSince(1, lost)).toBe(10);
  expect(newsSince(10, lost)).toBeNull();
  // 遅れて届いた古い知らせでは、読み直さない。出来事が 1 つも無い状態でも。
  expect(newsSince(10, started)).toBeNull();
  expect(newsSince(0, audioStatus({ events: [] }))).toBeNull();
  expect(newsSince(0, null)).toBeNull();
});
