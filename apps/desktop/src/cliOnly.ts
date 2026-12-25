// 画面 (GUI) にまだ操作がなく、CLI からしか実行できない Command の一覧。
// ここに無い variant は必ず画面のどこかから dispatch されていなければならない (src/test/parity.test.ts が検査する)。
// 画面に操作を足したら、その行をここから消す。
import type { Command, Request } from "./types";

/** デバイスの並びを変える操作。画面のトラックの帯は、いまあるデバイスの値を動かすだけ (src/components/TrackStrip.tsx)。 */
const DEVICE_UI = "device UI arrives with #36 (デバイスの専用パネル。チェーンの並びを見せる場所が、まだ画面にない)";

export const cliOnly: Partial<Record<Command["type"], string>> = {
  device_insert: DEVICE_UI,
  device_remove: DEVICE_UI,
  device_move: DEVICE_UI,
  device_set_bypass: DEVICE_UI,
};

/**
 * 画面にまだ操作がなく、CLI からしか送れない依頼 (Request の op: 新規・開く・保存など、Command ではない操作)。
 * 決まりは上と同じ: ここに無い op は、画面のどこかから送られていなければならない。
 */
/** 前の起動が残した、保存していない作業 (View.recovery) を選ぶ画面が、まだない。 */
const RECOVERY_UI =
  "recovery UI arrives with #87 (前の起動が残した作業を取り戻す・捨てるダイアログと、保存の競合のダイアログ)";

export const cliOnlyRequests: Partial<Record<Request["op"], string>> = {
  recover: RECOVERY_UI,
  recovery_discard: RECOVERY_UI,
  meters:
    "画面には、同じ値が、アプリからひとりでに届く (src/api.ts の onMeters)。依頼の答えは、いつもプロジェクト全体を運ぶので、くり返し読むのには使わない",
  batch:
    "画面の操作は、どれも Command 1 つで足りている (ドラッグは離したときに 1 つ送り、つまみの連打は gesture でまとまる)。スクリプトから編集をまとめて送るためのもの",
};
