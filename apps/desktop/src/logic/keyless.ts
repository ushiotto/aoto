// キーボードの操作の登録簿 (src/logic/keymap.ts) のうち、キーの無い行: 画面のボタン・つまみ・ノート。
// ショートカットの一覧に、キーボードでの行き方と、同じことをする CLI が出る。
import { button, pointer, request, screenOnly, TAB_THEN_ENTER, type Operation } from "./keyPress";
import { addGroup, addReturn } from "./routing";
import { PRESETS } from "./keylessPresets";
import { RACKS } from "./keylessRacks";
import { RECORDING } from "./keylessRecording";
import { SOUNDS } from "./keylessSounds";
import { NOTE_POINTERS } from "./keymapNotes";
import { PARTS } from "./keymapParts";
import { addAudioTrack, addScene, addTrack, stepTempo } from "./trackCommands";
import { START, stepNumerator, STOP, toggleClick, toggleLoop } from "./transport";

/** メトロノームの設定の欄にあるボタンへの行き方。 */
const IN_CLICK_PANEL = `「メトロノームの設定」を開き、${TAB_THEN_ENTER}`;
/** フォローアクションの欄にある部品への行き方。 */
const IN_SCENE_FOLLOW = `シーンの行の「»」を開き、${TAB_THEN_ENTER}`;
const IN_FOLLOW_PANEL = `ピアノロールの「Follow…」を開き、${TAB_THEN_ENTER}`;

/** トラックの行き先の面にあるボタンへの行き方。 */
const IN_ROUTING = `トラックの行き先 (I/O) を開き、${TAB_THEN_ENTER}`;

/** MIDI の割り当ての一覧にある部品への行き方。 */
const IN_MAPPINGS = `音声の設定の「Map」を開き、${TAB_THEN_ENTER}`;

export const KEYLESS = [
  ...SOUNDS,
  ...RECORDING,
  ...PRESETS,
  ...RACKS,
  ...PARTS,
  // ---- キーの無い操作 (ボタン)。値が決まっているので、あとからキーを付けられる ----
  button("tempo_up", "テンポを 1 上げる", ["tempo_set"], stepTempo(1)),
  button("tempo_down", "テンポを 1 下げる", ["tempo_set"], stepTempo(-1)),
  button("transport_start", "再生する (再生中は、いまの位置から鳴らし直す)", ["transport_start"], START),
  button("transport_stop", "止める (止まっているときは、頭に戻す)", ["transport_stop"], STOP),
  button("loop_toggle", "ループを入れる・切る", ["loop_set_enabled"], toggleLoop),
  button("metronome_toggle", "メトロノームを入れる・切る", ["metronome_set_enabled"], toggleClick),
  button("signature_up", "拍子の分子を 1 上げる", ["time_signature_set"], stepNumerator(1)),
  button("signature_down", "拍子の分子を 1 下げる", ["time_signature_set"], stepNumerator(-1)),
  button("track_add", "トラックを足す", ["track_add"], addTrack),
  button(
    "audio_track_add",
    "オーディオトラックを足す (音声ファイルをクリップとして鳴らす)",
    ["audio_track_add"],
    addAudioTrack,
  ),
  button("return_add", "リターンを足す (センドを受けるトラック)", ["return_add"], addReturn),
  button("group_add", "グループを足す (ほかのトラックを集めるトラック)", ["group_add"], addGroup),
  button("scene_add", "シーンを足す", ["scene_add"], addScene),
  // ---- キーが値を決められない操作 (対象や値は、押したボタン・ポインターの位置で決まる) ----
  pointer(
    "slot_click",
    "クリップを起動して開く / 空のスロットで止める (もう一度で、いますぐ)",
    ["clip_launch", "track_stop", "track_stop_now"],
    TAB_THEN_ENTER,
  ),
  pointer("scene_launch", "シーンを鳴らす", ["scene_launch"], TAB_THEN_ENTER),
  pointer("track_rename", "トラックの名前を変える", ["track_rename"], "トラック名へ Tab で移り、Enter か F2"),
  pointer("device_param", "音作りの値を変える (音源、歪み、フィルター、音量)", ["device_set_param"], TAB_THEN_ENTER),
  pointer(
    "device_move",
    "デバイスを並べ替える (つまみをドラッグ)",
    ["device_move"],
    "デバイスの中へ Tab で移り、⌘↑ / ⌘↓ (ラックの境を越えるなら ⇧⌘↑ / ⇧⌘↓)",
  ),
  pointer("device_remove", "デバイスをチェーンから消す", ["device_remove"], TAB_THEN_ENTER),
  pointer("device_bypass", "デバイスをバイパスする・戻す", ["device_set_bypass"], TAB_THEN_ENTER),
  pointer(
    "device_insert",
    "デバイスをチェーンか、ラックの開いているチェーンのうしろに足す",
    ["device_insert"],
    "「デバイスを足す」へ Tab で移り、選ぶ",
  ),
  pointer(
    "device_key",
    "コンプレッサーの鍵 (大きさを測る音) を選ぶ",
    ["device_set_key"],
    "コンプレッサーを開き、「鍵」へ Tab で移り、矢印で選ぶ",
  ),
  pointer(
    "launch_settings",
    "起動が待つ境界と、シーンの空きスロットの扱いを選ぶ",
    ["launch_set_quantize", "launch_set_empty_slots"],
    "帯の選択欄へ Tab で移り、矢印で選ぶ",
  ),
  pointer(
    "clip_launch_settings",
    "クリップごとの境界と、鳴っているときの起動の動きを選ぶ",
    ["clip_set_launch_quantize", "clip_set_launch_mode"],
    "ピアノロールの選択欄へ Tab で移り、矢印で選ぶ",
  ),
  pointer(
    "follow_settings",
    "クリップが決めた長さだけ鳴ったあとにすること (フォローアクション) を選ぶ",
    ["clip_set_follow", "clip_clear_follow"],
    "ピアノロールの「Follow…」を開き、選択欄へ Tab で移り、矢印で選ぶ",
  ),
  pointer("follow_chance", "フォローアクション A になる割合を変える", ["clip_set_follow"], IN_FOLLOW_PANEL),
  pointer("follow_count", "フォローアクションの間隔を変える", ["clip_set_follow"], IN_FOLLOW_PANEL),
  pointer(
    "scene_follow_settings",
    "起動した行が決めた長さだけ鳴ったあとにすること (行のフォローアクション) を選ぶ",
    ["scene_set_follow", "scene_clear_follow"],
    "シーンの行の「»」を開き、選択欄へ Tab で移り、矢印で選ぶ",
  ),
  pointer("scene_follow_chance", "行のフォローアクション A になる割合を変える", ["scene_set_follow"], IN_SCENE_FOLLOW),
  pointer("scene_follow_count", "行のフォローアクションの間隔を変える", ["scene_set_follow"], IN_SCENE_FOLLOW),
  pointer("loop_range", "ループの範囲を変える", ["loop_set"], "範囲の入力欄へ Tab で移り、書いて Enter"),
  pointer("track_mix", "トラックの音量とパンを変える", ["track_set_mix"], TAB_THEN_ENTER),
  pointer("track_mute", "トラックをミュートする・戻す", ["track_set_mute"], TAB_THEN_ENTER),
  pointer("track_solo", "トラックをソロにする・戻す", ["track_set_solo"], TAB_THEN_ENTER),
  pointer("track_arm", "トラックを、MIDI の入力と録音の対象にする・外す", ["track_set_arm"], TAB_THEN_ENTER),
  pointer(
    "track_output",
    "出力の先 (マスターかグループ) を選ぶ",
    ["track_set_output"],
    "トラックの行き先 (I/O) を開き、「出力」へ Tab で移り、矢印で選ぶ",
  ),
  pointer(
    "send_add",
    "リターンへのセンドを足す",
    ["send_set"],
    "トラックの行き先 (I/O) を開き、「センドを足す」へ Tab で移り、選ぶ",
  ),
  pointer("send_pre", "センドを、ストリップの前から送る・あとから送る", ["send_set_pre"], IN_ROUTING),
  pointer("send_remove", "センドを消す", ["send_remove"], IN_ROUTING),
  pointer("metronome_level", "メトロノームの音量を変える", ["metronome_set_level"], IN_CLICK_PANEL),
  pointer("count_in", "カウントインの小節数を変える (0 で切)", ["count_in_set"], IN_CLICK_PANEL),
  pointer("master_volume", "マスターの音量を変える", ["master_set_volume"], TAB_THEN_ENTER),
  pointer("clip_length", "クリップの長さを半分・倍にする", ["clip_set_length"], TAB_THEN_ENTER),
  pointer("notes_clear", "クリップのノートをすべて消す", ["notes_clear"], TAB_THEN_ENTER),
  pointer("clip_clear", "クリップを消す", ["clip_clear"], TAB_THEN_ENTER),
  pointer(
    "clip_drag",
    "クリップを空のスロットへドラッグして移す (⌥ を押したまま離すと、写す)",
    ["clip_move", "clip_copy"],
    "クリップを矢印で選んで ⌘X か ⌘C、行き先を矢印で選んで ⌘V",
  ),
  ...NOTE_POINTERS,
  // ---- Command ではない依頼を送るボタン ----
  request("audio_follow", "システムの既定の出力についていく", ["audio_set"], "aoto --live audio-set --device default"),
  request("audio_restart", "音声の流れを開き直す", ["audio_restart"], "aoto --live audio-restart"),
  request("midi_open", "MIDI の入力の設定を見せる", ["midi_status"], "aoto --live midi-status"),
  request("midi_all", "つながっている MIDI の入力を、すべて使う", ["midi_set"], "aoto --live midi-set all"),
  request("midi_port", "MIDI の入力を使う・使わない", ["midi_set"], "aoto --live midi-set <ID>..."),
  request("mapping_open", "MIDI の割り当ての一覧を見せる", ["midi_status"], "aoto --live midi-status / aoto show"),
  request(
    "mapping_learn",
    "MIDI の割り当てを始める・終える (部品を選び、つまみかパッドを動かす)",
    ["midi_learn"],
    "aoto --live midi-learn <TARGET> / aoto --live midi-learn off",
  ),
  pointer("mapping_range", "MIDI の割り当ての、値の範囲と向きを変える", ["mapping_set_range"], IN_MAPPINGS),
  pointer("mapping_remove", "MIDI の割り当てを消す", ["mapping_remove"], IN_MAPPINGS),
  request("close_save", "保存してから、窓を閉じる", ["save", "quit"], "aoto --live save / aoto --live quit"),
  request("close_discard", "保存しないで、窓を閉じる", ["quit"], "aoto --live quit --discard"),
  request("close_proceed", "通らなかった操作があっても、窓を閉じる", ["quit"], "aoto --live quit"),
  // ---- 保存の競合と、前の起動が残した作業 (src/logic/conflict.ts、src/logic/recovery.ts) ----
  request(
    "conflict_overwrite",
    "保存の競合で、見せられた版を置き換えて保存する",
    ["save"],
    "aoto --live save --overwrite sha256:<HEX>:<BYTES> <PATH>",
  ),
  request("conflict_elsewhere", "保存の競合で、別の場所に保存する", ["save"], "aoto --live save <PATH>"),
  request("conflict_reopen", "保存の競合で、ディスクの版を開き直す", ["open"], "aoto --live open <PATH>"),
  request(
    "recovery_recover",
    "前の起動の、保存していない作業を取り戻す",
    ["recover"],
    "aoto --live recover [--force] <JOURNAL>",
  ),
  request(
    "recovery_discard",
    "前の起動の、保存していない作業を捨てる",
    ["recovery_discard"],
    "aoto --live recovery-discard <JOURNAL>",
  ),
  request(
    "job_cancel",
    "進んでいる仕事 (音声ファイルの取り込みなど) をやめる",
    ["job_cancel"],
    "aoto --live job-cancel",
  ),
  // ---- 音声ファイル (src/logic/assets.ts)。どれも仕事になる ----
  // ---- 画面だけのボタン ----
  screenOnly(
    "recovery_open",
    "前の起動の、保存していない作業の一覧を出す",
    "一覧を出すだけで、何も送らない (CLI では show の recovery)",
  ),
  screenOnly("audio_open", "音声の出力の設定を見せる", "見せる面を選ぶだけで、設定は変えない"),
  screenOnly("click_open", "メトロノームの設定の欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  screenOnly("scene_follow_open", "行のフォローアクションの欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  screenOnly("follow_open", "フォローアクションの欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  screenOnly(
    "chain_open",
    "トラックかマスターの欄 (デバイスチェーンか、最後に見ていた面) を開く・閉じる",
    "欄を開け閉めするだけで、中身は変えない",
  ),
  screenOnly(
    "strip_fold",
    "トラックの音作りのつまみをたたむ・出す",
    "見せるかどうかを選ぶだけで、値は変えない (つまみは、デバイスチェーンの欄にもある)",
  ),
  screenOnly(
    "routing_open",
    "トラックの行き先 (出力とセンド) の欄を開く・閉じる",
    "欄を開け閉めするだけで、中身は変えない",
  ),
  screenOnly(
    "chain_close",
    "トラックかマスターの欄 (デバイスチェーンか行き先) を閉じる",
    "欄を開け閉めするだけで、中身は変えない",
  ),
  screenOnly("device_open", "デバイスのつまみを開く", "どのデバイスのつまみを見せるかを選ぶだけで、中身は変えない"),
  screenOnly("close_wait", "閉じる前に、操作が終わるのをもう一度待つ", "待つだけで、アプリには何も送らない"),
  screenOnly("roll_octave", "ピアノロールの表示を 1 オクターブ動かす", "見えている範囲を動かすだけで、中身は変えない"),
] as const satisfies readonly Operation[];
