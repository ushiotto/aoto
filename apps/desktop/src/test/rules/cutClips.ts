// このファイルは crates/aoto-harness/tests/window_rules.rs が作る。手で書き換えない。
// 作り直すには: AOTO_UPDATE_WINDOW_RULES=1 cargo test -p aoto-harness --test window_rules
import type { AssetSource, AudioClip } from "../../types";

export const AUDIO: AudioClip = {"asset":3,"fade_in_ms":0.0,"fade_out_ms":0.0,"fine":0.0,"gain_db":0.0,"loop_fade_ms":10.0,"loop_span":{"end":48000,"start":0},"looping":false,"region":{"end":48000,"start":0},"start":0,"transpose":0.0};
export const SOURCE: AssetSource = {"channels":1,"content":{"bytes":1048576,"sha256":"0101010101010101010101010101010101010101010101010101010101010101"},"frames":48000,"name":"1.wav","sample_rate":48000};

/** 曲のテンポが `tempo` で、クリップの長さが `length` 拍なら、音が途中で切れるか。 */
export const CUT_CLIPS: readonly { tempo: number; length: number; cut: boolean }[] = [
  {"cut":false,"length":3.0,"tempo":120.0},
  {"cut":false,"length":2.000002,"tempo":120.0},
  {"cut":false,"length":2.0,"tempo":120.0},
  {"cut":false,"length":1.9999995,"tempo":120.0},
  {"cut":true,"length":1.999998,"tempo":120.0},
  {"cut":true,"length":1.999,"tempo":120.0},
  {"cut":true,"length":1.0,"tempo":120.0},
  {"cut":false,"length":3.216666666666667,"tempo":133.0},
  {"cut":false,"length":2.2166686666666666,"tempo":133.0},
  {"cut":false,"length":2.216666666666667,"tempo":133.0},
  {"cut":false,"length":2.2166661666666667,"tempo":133.0},
  {"cut":true,"length":2.216664666666667,"tempo":133.0},
  {"cut":true,"length":2.215666666666667,"tempo":133.0},
  {"cut":true,"length":1.2166666666666668,"tempo":133.0},
  {"cut":false,"length":3.9,"tempo":174.0},
  {"cut":false,"length":2.9000019999999997,"tempo":174.0},
  {"cut":false,"length":2.9,"tempo":174.0},
  {"cut":false,"length":2.8999995,"tempo":174.0},
  {"cut":true,"length":2.899998,"tempo":174.0},
  {"cut":true,"length":2.899,"tempo":174.0},
  {"cut":true,"length":1.9,"tempo":174.0},
];
