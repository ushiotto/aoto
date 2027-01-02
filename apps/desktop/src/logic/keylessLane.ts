// エンベロープの欄の、キーの無い操作 (src/logic/keyless.ts の表の一部)。
import { RESUME_ALL } from "./laneCommands";
import { armWriting } from "./writing";
import type { Operation } from "./keyPress";
import { button, pointer, screenOnly, TAB_THEN_ENTER } from "./keyRow";

/** エンベロープの欄にあるボタンへの行き方。 */
const IN_LANE = `クリップの「エンベロープ」で先を選び、${TAB_THEN_ENTER}`;

export const LANES = [
  screenOnly(
    "envelope_open",
    "エンベロープの欄を開く・閉じる・先を選ぶ",
    "どの線を見せるかを選ぶだけで、中身は変えない",
  ),
  pointer(
    "envelope_draw",
    "エンベロープの点を足す・動かす (⇧ で細かく)",
    ["envelope_set_point", "envelope_move_point", "envelope_set"],
    "エンベロープの欄へ Tab で移り、{envelope_previous} / {envelope_next} で点を選んで、{envelope_step_left} {envelope_step_right} {envelope_step_up} {envelope_step_down} で動かす",
  ),
  pointer(
    "envelope_bend_draw",
    "点のあいだの線を曲げる (⌥ を押しながら、線のあるところを上・下へ引く。2 度押すと、まっすぐに戻す)",
    ["envelope_set_point", "envelope_set"],
    "エンベロープの欄で点を選び、{envelope_bend_up} / {envelope_bend_down} (細かくは {envelope_bend_fine_up} / {envelope_bend_fine_down})",
  ),
  pointer(
    "envelope_bend_value",
    "選んだ点から次の点までの曲がりを打ち込む (%。正は上へ)",
    ["envelope_set_point"],
    IN_LANE,
  ),
  pointer("envelope_add", "エンベロープの点を、選んだ点のうしろに足す", ["envelope_set_point"], IN_LANE),
  pointer(
    "envelope_value",
    "選んだ点の値を打ち込む",
    ["envelope_move_point"],
    "エンベロープの欄で点を選び、Enter か {rename}",
  ),
  pointer("envelope_shape", "選んだ点から次の点までを、線か段にする", ["envelope_set_point", "envelope_set"], IN_LANE),
  pointer("envelope_clear", "エンベロープを消す (つまみの値に戻る)", ["envelope_clear"], IN_LANE),
  button(
    "envelope_arm",
    "つまみの動きを、鳴っているクリップのエンベロープに書く・書かない",
    ["envelope_arm"],
    armWriting(true),
  ),
  button("envelope_resume_all", "手で上書きした値を、すべてエンベロープに戻す", ["envelope_resume"], RESUME_ALL),
  pointer("envelope_resume", "手で上書きした値を、エンベロープに戻す", ["envelope_resume"], IN_LANE),
] as const satisfies readonly Operation[];
