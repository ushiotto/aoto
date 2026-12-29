// キーの無い操作のうち、トラックのバウンス (src/logic/keylessRecording.ts の続き)。
import { request, screenOnly } from "./keyPress";

const CHOICE = "何をどう書くかを選ぶだけで、まだ何も送らない (CLI では、aoto bounce の引数)";

export const BOUNCES = [
  screenOnly(
    "bounce_open",
    "トラックをバウンスするダイアログを開く (トラックの欄の I/O の面)",
    "開くだけで、まだ何も送らない",
  ),
  request(
    "bounce_start",
    "選んだとおりに、トラックの音を書いて、新しいオーディオトラックにする",
    ["bounce"],
    "aoto --live bounce <TRACK> <SCENE> --turns <N>",
  ),
  screenOnly("bounce_settled", "前の周の余韻が重なった、最後の 1 周だけを書く・書かない", CHOICE),
  screenOnly("bounce_replace", "もとのトラックを、消す・ミュートして残す", CHOICE),
  screenOnly("bounce_show", "バウンスでできたクリップか配置を選んで見せる", "選んで見せるだけで、中身は変えない"),
  screenOnly("bounce_news_close", "バウンスの結果を片づける", "読んだ結果を画面から消すだけで、できたものは変えない"),
] as const;
