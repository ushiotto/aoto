// 画面 (GUI) にまだ操作がなく、CLI からしか実行できない Command の一覧。
// ここに無い variant は必ず画面のどこかから dispatch されていなければならない (src/test/parity.test.ts が検査する)。
// 画面に操作を足したら、その行をここから消す。
import type { Command, Request } from "./types";

/** 音声ファイルの操作。置く場所 (サンプラー) が画面にできるまでは、CLI だけ。 */
const ASSET_UI = "sample UI arrives with #45 (サンプラー。音声ファイルを使うものが、まだ画面にない)";
/** 録音がまだないので、パンチの範囲を使う場面が画面にない。 */
const PUNCH_UI = "punch UI arrives with recording (#51: 範囲を使うのは録音。それまでは、値を置けるだけ)";
/** トランスポートの帯は、入・切と範囲だけ。細かい設定の置き場が、まだ画面にない。 */
const CLICK_UI = "metronome settings arrive with #96 (帯にあるのは、入・切だけ)";

/** リターン・グループ・センドは、帯として見えるだけ。作る・つなぐ操作は、まだ画面にない。 */
const ROUTING_UI = "R20-B (#35: リターン・グループ・センドの操作は、次のプルリクエストで画面に入る)";

export const cliOnly: Partial<Record<Command["type"], string>> = {
  return_add: ROUTING_UI,
  group_add: ROUTING_UI,
  track_set_output: ROUTING_UI,
  send_set: ROUTING_UI,
  send_set_pre: ROUTING_UI,
  send_remove: ROUTING_UI,
  punch_set: PUNCH_UI,
  punch_set_enabled: PUNCH_UI,
  metronome_set_level: CLICK_UI,
  count_in_set: CLICK_UI,
  transport_seek:
    "seeking from the screen arrives with the timeline ruler (#49: 位置を指す場所が、まだ画面にない。帯の位置は、読むだけ)",
  asset_add: ASSET_UI,
  asset_remove: ASSET_UI,
  asset_replace: ASSET_UI,
};

/**
 * 画面にまだ操作がなく、CLI からしか送れない依頼 (Request の op: 新規・開く・保存など、Command ではない操作)。
 * 決まりは上と同じ: ここに無い op は、画面のどこかから送られていなければならない。
 */
export const cliOnlyRequests: Partial<Record<Request["op"], string>> = {
  asset_import: ASSET_UI,
  asset_locate: ASSET_UI,
  asset_verify: ASSET_UI,
  asset_unused: ASSET_UI,
  asset_purge: ASSET_UI,
  asset_restore: ASSET_UI,
  asset_collect: ASSET_UI,
  meters:
    "画面には、同じ値が、アプリからひとりでに届く (src/api.ts の onMeters)。依頼の答えは、いつもプロジェクト全体を運ぶので、くり返し読むのには使わない",
};
