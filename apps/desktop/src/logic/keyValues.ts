// キーの登録簿のうち、値の決まっているボタン: キーを付けると、ボタンと同じ値を送る。
import { button } from "./keyRow";
import { addGroup, addReturn } from "./routing";
import { addAudioTrack, addScene, addTrack, stepTempo } from "./trackCommands";
import { START, stepNumerator, STOP, toggleClick, toggleLoop } from "./transport";

export const VALUES = [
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
] as const;
