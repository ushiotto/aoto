// キーの無い操作のうち、録音と、音の書き出し (src/logic/keyless.ts の続き)。
import { button, pointer, request, screenOnly, TAB_THEN_ENTER } from "./keyPress";
import { BOUNCES } from "./keylessBounces";
import { EXPORTS } from "./keylessExports";
import { MIDI_FILES } from "./keylessMidi";
import { togglePunch } from "./transport";

const IN_PUNCH_PANEL = `「パンチの範囲」を開き、${TAB_THEN_ENTER}`;

const TAB_THEN_CHOOSE = "Tab で欄へ移り、上下の矢印";

export const RECORDING = [
  ...EXPORTS,
  ...BOUNCES,
  ...MIDI_FILES,
  request(
    "record_start",
    "選んだスロットに録音を始める (録音の対象にしたトラックだけ)。オーディオトラックなら入力の音、音源のトラックなら弾いた音。ノートのクリップには重ねる",
    ["record_start"],
    "aoto --live record-start <TRACK> <SCENE> [--quantize <GRID>]",
  ),
  request("record_stop", "録音を、次の境界で終える", ["record_stop"], "aoto --live record-stop"),
  request(
    "song_record_start",
    "起動と停止の演奏を、曲に録り始める (曲が止まっていれば、動き出すのを待つ。パンチを入れていれば、その範囲だけ)",
    ["song_record_start"],
    "aoto --live song-record-start",
  ),
  request(
    "song_record_stop",
    "演奏を録り終えて、曲に並べる (まだ動き出していなければ、何も並べない)",
    ["song_record_stop"],
    "aoto --live song-record-stop",
  ),
  request(
    "song_record_cancel",
    "録っている演奏を捨てる (曲は変わらない)",
    ["song_record_cancel"],
    "aoto --live song-record-cancel",
  ),
  pointer("track_monitor", "録る前の入力の音を、トラックで聞くかを選ぶ", ["track_set_monitor"], TAB_THEN_CHOOSE),
  request(
    "monitor_listen",
    "入力の音を、スピーカーで聞き始める・やめる",
    ["monitor_listen"],
    "aoto --live monitor-listen <true|false> [--turn N]",
  ),
  request("takes_open", "録ったテイクの一覧を読む", ["take_list"], "aoto --live take-list"),
  request(
    "take_recover",
    "テイクを、選んだ空のスロットに入れる",
    ["take_recover"],
    "aoto --live take-recover <TAKE> <TRACK> <SCENE> [--lap N]",
  ),
  screenOnly(
    "laps_open",
    "テイクの周の一覧を開く・閉じる",
    "行を開け閉めするだけで、クリップにする周は「入れる」で選ぶ",
  ),
  request("take_discard", "テイクを捨てる (尋ねてから)", ["take_discard"], "aoto --live take-discard <TAKE>"),
  screenOnly(
    "result_close",
    "録音か演奏の結果を片づける",
    "読んだ結果を画面から消すだけで、テイクもクリップも曲も変えない",
  ),
  screenOnly("input_open", "録音に使う入力の設定を見せる", "見せる面を選ぶだけで、設定は変えず、入力も開かない"),
  screenOnly("punch_open", "パンチの範囲の欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  button("punch_toggle", "パンチ (範囲の中だけを録る) を入れる・切る", ["punch_set_enabled"], togglePunch),
  pointer("punch_range", "パンチの範囲を変える", ["punch_set"], IN_PUNCH_PANEL),
] as const;
