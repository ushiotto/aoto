// このファイルは crates/aoto-harness/tests/window_rules.rs が作る。手で書き換えない。
// 作り直すには: AOTO_UPDATE_WINDOW_RULES=1 cargo test -p aoto-harness --test window_rules
/** センドの量を `level_db` にするとどうなるか。`refused` は、断られた理由の名前。 */
export const SEND_LEVELS: readonly { level_db: number; refused: string | null }[] = [
  {"level_db":-200.0,"refused":"InvalidMix.MixError"},
  {"level_db":-70.0999984741211,"refused":"InvalidMix.MixError"},
  {"level_db":-70.0,"refused":null},
  {"level_db":-12.5,"refused":null},
  {"level_db":0.0,"refused":null},
  {"level_db":6.0,"refused":null},
  {"level_db":6.099999904632568,"refused":"InvalidMix.MixError"},
  {"level_db":24.0,"refused":"InvalidMix.MixError"},
];
