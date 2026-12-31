import { LIMITS, WARP_TEMPOS } from "../../parameters";
import type { WarpError } from "../../types";
import { foundText, midText } from "./values";

/** ワープのマーカーが断られた理由。 */
export function warpText(why: WarpError): string {
  switch (why.name) {
    case "no_tempo":
      return "もとのテンポが決まっていません。先に、もとのテンポか小節の数を入れてください";
    case "too_few_markers":
      return "ワープには、マーカーが 2 つは要ります";
    case "too_many_markers":
      return `ワープのマーカーは ${LIMITS.markers} 個までです (この操作のあとは ${why.of.found} 個)`;
    case "no_such_marker":
      return `マーカー ${why.of.marker} はありません。このクリップのマーカーは ${why.of.count} 個です`;
    case "out_of_sound":
      return "マーカーが、音の終わりより後ろにあります";
    case "out_of_time":
      return `マーカーを置けるのは -${LIMITS.warp_beats} 拍から ${LIMITS.warp_beats} 拍までです。${foundText(why.of.found, "拍")}には置けません`;
    case "out_of_order":
      return "マーカーが、隣のマーカーを追い越しています。音の中でも拍でも、順に並べてください";
    case "tempo_out_of_range": {
      // 表の端は、丸めのぶんだけ外にある。
      const [low, high] = WARP_TEMPOS;
      return `マーカーのあいだの、もとのテンポが${midText(why.of.found, "BPM")}になります。${Math.round(low)} から ${Math.round(high)} BPM に収まるように置いてください`;
    }
    case "slope_out_of_range":
      return "マーカーの間隔が、狭すぎるか広すぎます。離すか、近づけてください";
    case "no_bars":
      return "小節の数は 0 より大きくしてください";
    default:
      return why satisfies never;
  }
}
