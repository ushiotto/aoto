// 画面 (GUI) にまだ操作がなく、CLI からしか実行できない Command の一覧。
// ここに無い variant は必ず画面のどこかから dispatch されていなければならない (src/test/parity.test.ts が検査する)。
// 画面に操作を足したら、その行をここから消す。
import type { Command, Request } from "./types";

/** 指紋を書いて参照だけを足す・替える。画面では、同じことを、ファイルを選んで頼む。 */
const BY_FILE = "画面からは、ファイルを選んで asset_import / asset_locate で足す・替える (指紋を書く場面がない)";
/** 曲の途中のテンポ。 */
const TEMPO_CHANGES =
  "画面で置く・動かす口は、次に足す (issue 306)。いまは、置いたものを鳴らし、再生位置を合わせるだけ";

export const cliOnly: Partial<Record<Command["type"], string>> = {
  asset_add: BY_FILE,
  asset_replace: BY_FILE,
  follow_set_seed:
    "決まった演奏をもう一度聞くための、確かめと書き出しの道具。画面からの演奏では、値を選ぶ場面がない (書き出しの種は aoto render --seed)",
  mapping_add:
    "画面では、部品を選んでつまみを動かす (midi_learn)。出どころの番号を手で書くのは、つまみが手元にないとき (台本や、AI からの操作)",
  mapping_set_source:
    "画面では、同じ部品にもう 1 度覚えさせて、前のものを消す。番号で替えるのは、つまみが手元にないとき",
  tempo_change_move: TEMPO_CHANGES,
  tempo_change_remove: TEMPO_CHANGES,
  tempo_change_set: TEMPO_CHANGES,
};

const KEYS_SOON = "キーを替える欄は、次の変更で、ショートカットの一覧に入れる (#95)";

/**
 * 画面にまだ操作がなく、CLI からしか送れない依頼 (Request の op: 新規・開く・保存など、Command ではない操作)。
 * 決まりは上と同じ: ここに無い op は、画面のどこかから送られていなければならない。
 */
export const cliOnlyRequests: Partial<Record<Request["op"], string>> = {
  clip_tempo: "推定したテンポは、クリップのワープの欄に出す (続きの作業)。それまでは CLI だけ",
  keys: KEYS_SOON,
  keys_reset: KEYS_SOON,
  keys_set: KEYS_SOON,
  meters:
    "画面には、同じ値が、アプリからひとりでに届く (src/api.ts の onMeters)。依頼の答えは、いつもプロジェクト全体を運ぶので、くり返し読むのには使わない",
  midi_send:
    "鍵盤の代わりに、同じ道へ流すもの。画面からの送り手は、つないだ機器そのもの (届いたものは、音声の設定の欄に出る)",
  sound_folders:
    "フォルダと索引の状態は、sound_search の答えにも入っている。画面は、欄を開いたときに 1 度探して、どちらも読む",
  sound_tempo: "推定したテンポは、音を探す欄に、選んだ音の波形のあとで出す。それまでは CLI だけ",
  take_status:
    "録音の終わりを名前で待つためのもの。画面には、進みと結果が、アプリからひとりでに届く (src/api.ts の onRecordingChanged)",
};
