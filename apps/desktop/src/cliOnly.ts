// 画面 (GUI) にまだ操作がなく、CLI からしか実行できない Command の一覧。
// ここに無い variant は必ず画面のどこかから dispatch されていなければならない (src/test/parity.test.ts が検査する)。
// 画面に操作を足したら、その行をここから消す。
import type { Command, Request } from "./types";

/** 音声ファイルの片づけ。 */
const HOUSEKEEPING = "音声ファイルの片づけ (外す・隔離・復元・収集) の画面は、GitHub の issue 129";
/** 指紋を書いて参照だけを足す・替える。画面では、同じことを、ファイルを選んで頼む。 */
const BY_FILE = "画面からは、ファイルを選んで asset_import / asset_locate で足す・替える (指紋を書く場面がない)";
/** ライブラリ (プリセットと、そのフォルダ)。画面のブラウザから使う。 */
const LIBRARY_UI =
  "the browser on the screen arrives with R27-B of #42 (いまは CLI から: プリセットの保存・一覧・読み込み)";

/** エンベロープを描く・録る画面は、GitHub の issue 50 の 3 つめ (R35-C)。 */
const LANE_EDITOR = "クリップのオートメーションを描く画面 (レーン) は、GitHub の issue 50 の R35-C";

export const cliOnly: Partial<Record<Command["type"], string>> = {
  transport_seek:
    "seeking from the screen arrives with the timeline ruler (#49: 位置を指す場所が、まだ画面にない。帯の位置は、読むだけ)",
  follow_set_seed:
    "決まった演奏をもう一度聞くための、確かめと書き出しの道具。画面からの演奏では、値を選ぶ場面がない (書き出しの種は aoto render --seed)",
  envelope_set: LANE_EDITOR,
  envelope_clear: LANE_EDITOR,
  envelope_set_point: LANE_EDITOR,
  envelope_move_point: LANE_EDITOR,
  envelope_remove_point: LANE_EDITOR,
  mapping_add:
    "画面では、部品を選んでつまみを動かす (midi_learn)。出どころの番号を手で書くのは、つまみが手元にないとき (台本や、AI からの操作)",
  mapping_set_source:
    "画面では、同じ部品にもう 1 度覚えさせて、前のものを消す。番号で替えるのは、つまみが手元にないとき",
  asset_add: BY_FILE,
  asset_remove: HOUSEKEEPING,
  asset_replace: BY_FILE,
};

/**
 * 画面にまだ操作がなく、CLI からしか送れない依頼 (Request の op: 新規・開く・保存など、Command ではない操作)。
 * 決まりは上と同じ: ここに無い op は、画面のどこかから送られていなければならない。
 */
export const cliOnlyRequests: Partial<Record<Request["op"], string>> = {
  asset_unused: HOUSEKEEPING,
  asset_purge: HOUSEKEEPING,
  asset_restore: HOUSEKEEPING,
  asset_collect: HOUSEKEEPING,
  take_status:
    "録音の終わりを名前で待つためのもの。画面には、進みと結果が、アプリからひとりでに届く (src/api.ts の onRecordingChanged)",
  preset_save: LIBRARY_UI,
  preset_list: LIBRARY_UI,
  preset_load: LIBRARY_UI,
  preset_rename: LIBRARY_UI,
  preset_delete: LIBRARY_UI,
  library_set: LIBRARY_UI,
  midi_send:
    "鍵盤の代わりに、同じ道へ流すもの。画面からの送り手は、つないだ機器そのもの (届いたものは、音声の設定の欄に出る)",
  meters:
    "画面には、同じ値が、アプリからひとりでに届く (src/api.ts の onMeters)。依頼の答えは、いつもプロジェクト全体を運ぶので、くり返し読むのには使わない",
};
