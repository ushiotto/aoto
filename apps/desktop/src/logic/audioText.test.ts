import { expect, test } from "vitest";
import { audioLost, audioReport, audioStatus } from "../test/fixtures";
import type { AudioEventKind, AudioFailure, AudioStatus } from "../types";
import {
  indicatorText,
  isSilent,
  lastEventText,
  longSoundTexts,
  needsNotice,
  stateText,
  warningTexts,
} from "./audioText";

const report = audioReport();

test("the indicator and the state line say whether sound comes out", () => {
  expect(indicatorText(null)).toBe("audio …");
  expect(indicatorText(report.status)).toBe("audio 48k");
  expect(
    indicatorText(
      audioStatus({
        stream: {
          device: "x",
          name: "x",
          follows_default: false,
          sample_rate: 44_100,
          channels: 2,
          pair: "1/2",
          buffer_frames: null,
        },
      }),
    ),
  ).toBe("audio 44.1k");
  expect(indicatorText(audioLost())).toBe("audio ✕");
  expect(indicatorText({ ...audioLost(), state: "stopped" })).toBe("audio —");
  expect([null, report.status, audioLost()].map((status) => isSilent(status))).toEqual([false, false, true]);
  expect(stateText(null)).toBe("読み込み中…");
  expect(stateText(report.status)).toBe("動作中 · Speakers · 48000 Hz · 2 ch · 出力 1/2 · 512 フレーム");
  expect(stateText(audioStatus({ stream: null }))).toBe("動作中");
  expect(stateText(audioLost())).toBe("失敗: デバイスが見つかりません · 開き直し 2/6");
  expect(stateText({ ...audioLost(), retry: null })).toBe("失敗: デバイスが見つかりません");
  expect(stateText({ ...audioLost(), state: "stopped" })).toBe("停止");
});

test("every failure and every event has its own words", () => {
  const failures: AudioFailure[] = [
    "device_lost",
    "no_device",
    "unsupported",
    "open_failed",
    "invalidated",
    "permission_denied",
    "not_stopped",
  ];
  const told = failures.map((reason) => stateText({ ...audioLost(), state: "failed", reason, retry: null }));
  expect(new Set(told).size).toBe(failures.length);
  const kinds: AudioEventKind[] = [
    "started",
    "reconfigured",
    "restarted",
    "device_lost",
    "default_changed",
    "rate_changed",
    "channels_changed",
    "recovered",
    "setting_unavailable",
    "open_failed",
    "gave_up",
    "preferences_reset",
    "preferences_not_saved",
    "reverted",
    "permission_denied",
  ];
  const texts = kinds.map((kind) => lastEventText(audioStatus({ events: [{ serial: 1, kind }] })));
  expect(new Set(texts).size).toBe(kinds.length);
  expect(lastEventText(report.status)).toBe("開きました");
  expect(lastEventText(audioLost())).toBe("デバイスがいなくなりました");
  expect(lastEventText(audioStatus({ events: [] }))).toBeNull();
  expect(lastEventText(null)).toBeNull();
});

test("a denied permission says where to allow it, and a setting that did not open says nothing was changed", () => {
  const denied = stateText({ ...audioLost(), state: "failed", reason: "permission_denied", retry: null });
  expect(denied).toBe("失敗: 音声デバイスを使う許可がありません (システム設定のプライバシーで許可してください)");
  expect(lastEventText(audioStatus({ events: [{ serial: 2, kind: "reverted" }] }))).toBe(
    "その設定ではデバイスが開かなかったので、設定は変えていません (前の設定で開き直しました)",
  );
});

test("a warning about the preferences file is told for as long as the status carries it, whatever happened last", () => {
  expect(warningTexts(null)).toEqual([]);
  expect(warningTexts(report.status)).toEqual([]);
  // 最後に起きたことは「開きました」でも、注意は出る。
  const warned = audioStatus({ warnings: ["preferences_reset", "preferences_not_saved"] });
  expect(lastEventText(warned)).toBe("開きました");
  expect(warningTexts(warned)).toEqual([
    "設定ファイルを読めないので、既定の設定で始めました",
    "設定ファイルに書けません (設定は、アプリを終えるまで効きます)",
  ]);
});

const long = (long_sounds: Partial<AudioStatus["long_sounds"]>) =>
  audioStatus({ long_sounds: { drive: "answers", troubles: [], ...long_sounds } });

test("what a long sound could not play is told, and only what cannot be read now stands out below", () => {
  const trouble = { name: "long.wav", content: { bytes: 1, sha256: "a" }, late_ms: 30, unread: null };
  const late = long({ troubles: [trouble] });
  expect(longSoundTexts(null)).toEqual([]);
  expect(longSoundTexts(long({}))).toEqual([]);
  expect(longSoundTexts(late)).toEqual(["long.wav: 読むのが間に合わず、合わせて 30 ms 鳴りませんでした"]);
  expect(needsNotice(late)).toBe(false);
  expect(indicatorText(late)).toBe("audio 48k");
  const unread = (["missing", "damaged", "unreadable", "no_memory"] as const).map((why) =>
    long({ troubles: [{ ...trouble, unread: why }] }),
  );
  expect(new Set(unread.flatMap((status) => longSoundTexts(status))).size).toBe(4);
  const stuck = [long({ drive: "not_answering" }), long({ drive: "gave_up" })];
  expect(new Set(stuck.flatMap((status) => longSoundTexts(status))).size).toBe(2);
  const many = (count: number) =>
    longSoundTexts(
      long({
        drive: "gave_up",
        troubles: Array.from({ length: count }, (_, at) => ({ ...trouble, name: `${at + 1}.wav` })),
      }),
    );
  expect(many(2)).toHaveLength(3);
  expect(many(6)).toEqual([...many(2), "ほか 4 件"]);
  for (const status of [...unread, ...stuck]) {
    expect(needsNotice(status)).toBe(true);
    expect(indicatorText(status)).toBe("audio 48k !");
  }
});
