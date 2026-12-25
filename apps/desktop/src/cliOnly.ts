// 画面 (GUI) にまだ操作がなく、CLI からしか実行できない Command の一覧。
// ここに無い variant は必ず画面のどこかから dispatch されていなければならない (src/test/parity.test.ts が検査する)。
// 画面に操作を足したら、その行をここから消す。
import type { Command, Request } from "./types";

/** 音声ファイルの操作と、サンプラーの音を選ぶ操作。画面の欄 (波形・取り込み・読み込みの状態) ができるまでは、CLI だけ。 */
const ASSET_UI = "sample UI arrives with the second part of #45 (サンプラーの欄。鳴らす側だけを先に入れた)";
/** 録音がまだないので、パンチの範囲を使う場面が画面にない。 */
const PUNCH_UI = "punch UI arrives with recording (#51: 範囲を使うのは録音。それまでは、値を置けるだけ)";

export const cliOnly: Partial<Record<Command["type"], string>> = {
  punch_set: PUNCH_UI,
  punch_set_enabled: PUNCH_UI,
  transport_seek:
    "seeking from the screen arrives with the timeline ruler (#49: 位置を指す場所が、まだ画面にない。帯の位置は、読むだけ)",
  follow_set_seed:
    "決まった演奏をもう一度聞くための、確かめと書き出しの道具。画面からの演奏では、値を選ぶ場面がない (書き出しの種は aoto render --seed)",
  mapping_add:
    "画面では、部品を選んでつまみを動かす (midi_learn)。出どころの番号を手で書くのは、つまみが手元にないとき (台本や、AI からの操作)",
  mapping_set_source:
    "画面では、同じ部品にもう 1 度覚えさせて、前のものを消す。番号で替えるのは、つまみが手元にないとき",
  asset_add: ASSET_UI,
  asset_remove: ASSET_UI,
  asset_replace: ASSET_UI,
  track_set_sample: ASSET_UI,
  track_clear_sample: ASSET_UI,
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
  midi_send:
    "鍵盤の代わりに、同じ道へ流すもの。画面からの送り手は、つないだ機器そのもの (届いたものは、音声の設定の欄に出る)",
  meters:
    "画面には、同じ値が、アプリからひとりでに届く (src/api.ts の onMeters)。依頼の答えは、いつもプロジェクト全体を運ぶので、くり返し読むのには使わない",
};
