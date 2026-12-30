// キーの無い操作のうち、音の書き出し (src/logic/keylessRecording.ts の続き)。
import { request, screenOnly } from "./keyPress";

const CHOICE = "何をどう書き出すかを選ぶだけで、まだ何も送らない (CLI では、aoto render の引数)";

export const EXPORTS = [
  request(
    "export_start",
    "選んだとおりに、音を書き出す (保存先を選んでから)",
    ["export"],
    "aoto --live render <out.wav> --scene <SCENE>",
  ),
  screenOnly("export_place", "書き出す先を選び直す", CHOICE),
  screenOnly("export_loop", "曲の範囲を、ループの範囲にする", CHOICE),
  screenOnly("export_whole", "曲の範囲を、全体に戻す", CHOICE),
  screenOnly("export_click", "書き出す音に、メトロノームを入れる・入れない", CHOICE),
  screenOnly("export_normalize", "書き出す音のピークを、決めた大きさにそろえる・そろえない", CHOICE),
  screenOnly("export_true_peak", "書き出す音の True Peak を、決めた大きさにそろえる・そろえない", CHOICE),
  screenOnly("export_lufs", "書き出す音の聞こえる大きさ (LUFS) を、決めた大きさにそろえる・そろえない", CHOICE),
  screenOnly("export_dither", "24・16 bit への丸めに、ディザーを掛ける・掛けない", CHOICE),
  screenOnly("export_stems", "トラックごとのファイル (ステム) にも分ける・分けない", CHOICE),
  screenOnly(
    "export_news_close",
    "書き出しの結果を片づける",
    "読んだ結果を画面から消すだけで、書き出したファイルは変えない",
  ),
] as const;
