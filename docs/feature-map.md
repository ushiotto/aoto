# 機能地図

<!-- 生成物。手で書き換えない。scripts/update-visual.sh が、動いている画面 (apps/desktop/visual/featureMap.spec.ts) から作り直す。 -->

## 領域

| 領域 | コンポーネント |
| --- | --- |
| `header.bar` | Workspace › TopBar |
| `section.transport` | Workspace › Transport |
| `section.click-panel` | Workspace › Transport › PunchControls › ClickControls › ClickPanel |
| `main.session` | Workspace › Desk › DrivenBy › Board › SessionGrid |
| `section.column` | Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn |
| `section.column.scenes` | Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn |
| `section.roll` | Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor |
| `section.follow-panel.launch` | Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel |
| `section.lane` | Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane |
| `section.chain` | Workspace › Desk › DrivenBy › SidePanel › TrackPanel |
| `section.prefs` | Workspace › PrefsPane › Preferences |
| `footer.status` | Workspace › Footer › StatusBar |

## 操作

| コンポーネント | 役割 | アクセシブルな名前 | 操作 | 送るもの (`Command` の type / ファイル操作) |
| --- | --- | --- | --- | --- |
| Workspace › TopBar › PageButtons | button | `Session` | クリック | — (画面の中だけ) |
| Workspace › TopBar › PageButtons | button | `Song` | クリック | — (画面の中だけ) |
| Workspace › TopBar › Tempo | button | `テンポを下げる` | クリック | `tempo_set` |
| Workspace › TopBar › Tempo | button | `テンポを上げる` | クリック | `tempo_set` |
| Workspace › TopBar › BarButton | button | `New` | クリック | `new` |
| Workspace › TopBar › BarButton | button | `Open` | クリック | `open` |
| Workspace › TopBar › BarButton | button | `Save` | クリック | `save` |
| Workspace › TopBar › BarButton | button | `Save As` | クリック | `save` |
| Workspace › TopBar › BarButton | button | `Undo` | クリック | `undo` |
| Workspace › TopBar › BarButton | button | `Redo` | クリック | `redo` |
| Workspace › TopBar › AddButton | button | `+ Track` | クリック | `track_add` |
| Workspace › TopBar › AddButton | button | `+ Audio` | クリック | `audio_track_add` |
| Workspace › TopBar › BarButton | button | `+ Scene` | クリック | `scene_add` |
| Workspace › Transport › PlayButtons | button | `再生` | クリック | `transport_start` |
| Workspace › Transport › PlayButtons | button | `停止` | クリック | `transport_stop` |
| Workspace › Transport › PlayButtons › PerformControls › WhyButton | button | `曲に録る` | クリック | `song_record_start` `song_record_stop` |
| Workspace › Transport › StartSignature › Signature | button | `拍子の分子を下げる` | クリック | `time_signature_set` |
| Workspace › Transport › StartSignature › Signature | button | `拍子の分子を上げる` | クリック | `time_signature_set` |
| Workspace › Transport › StartSignature › Signature › Choice | combobox | `拍子の分母` | 選択 | `time_signature_set` |
| Workspace › Transport › LoopControls | button | `ループ` | クリック | `loop_set_enabled` |
| Workspace › Transport › LoopControls › RangeInputs | textbox | `ループの始まり` | 入力して Enter | `loop_set` |
| Workspace › Transport › LoopControls › RangeInputs | textbox | `ループの終わり` | 入力して Enter | `loop_set` |
| Workspace › Transport › PunchControls | button | `パンチの範囲` | クリック | — (画面の中だけ) |
| Workspace › Transport › PunchControls › ClickControls | button | `メトロノーム` | クリック | `metronome_set_enabled` |
| Workspace › Transport › PunchControls › ClickControls | button | `メトロノームの設定` | クリック | — (画面の中だけ) |
| Workspace › Transport › PunchControls › ClickControls › LaunchChoices › Choice | combobox | `起動が待つ境界` | 選択 | `launch_set_quantize` |
| Workspace › Transport › PunchControls › ClickControls › LaunchChoices › Choice | combobox | `シーンの空きスロット` | 選択 | `launch_set_empty_slots` |
| Workspace › Transport › PunchControls › ClickControls › HandControls › WriteButton | button | `つまみの動きを書く` | クリック | `envelope_arm` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackHead › TrackFace | button | `<track> の名前を変える` | ダブルクリックして入力、Enter | `track_rename` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackHead › TrackFace | button | `<track> の名前を変える` | Enter か F2 を押して入力、Enter | `track_rename` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackHead › TrackFace | button | `<track> の名前を変える` | ダブルクリックして入力、Escape | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackHead › TrackFace | button | `<track> を消す` | クリックして Yes | `track_remove` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackHead › TrackFace | button | `<track> を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › Slots › SlotButton | button | `<track> シーン1 <clip>` | クリック | `clip_launch` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › Slots › SlotButton | button | `<track> シーン1 <clip>` | 空のスロットへドラッグ | `clip_move` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › Slots › SlotButton | button | `<track> シーン1 <clip>` | ⌥ を押して、空のスロットへドラッグ | `clip_copy` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › Slots › SlotButton | button | `<track> シーン2 空` | クリック | `track_stop` `track_stop_now` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › Slots › SlotButton | button | `<track> シーン2 空` | ダブルクリック | `clip_set` `track_stop` `track_stop_now` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › StripTop › Choice | combobox | `<track> の音源` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › StripTop | button | `<track> のデバイスチェーン` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › HeardStepper › Stepper | button | `<track> のGainを下げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › HeardStepper › Stepper | button | `<track> のGainを上げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › HeardStepper › Stepper › Choice | combobox | `<track> の歪みの種類` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › HeardStepper › Stepper | button | `<track> のDriveを下げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › HeardStepper › Stepper | button | `<track> のDriveを上げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › CrushSteppers › HeardStepper › Stepper | button | `<track> のビット数を下げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › CrushSteppers › HeardStepper › Stepper | button | `<track> のビット数を上げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › CrushSteppers › HeardStepper › Stepper | button | `<track> のクラッシャーのレートを下げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › CrushSteppers › HeardStepper › Stepper | button | `<track> のクラッシャーのレートを上げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › FilterSteppers › HeardStepper › Stepper › Choice | combobox | `<track> のフィルター` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › FilterSteppers › HeardStepper › Stepper | button | `<track> のカットオフを下げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › FilterSteppers › HeardStepper › Stepper | button | `<track> のカットオフを上げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › FilterSteppers › HeardStepper › Stepper | button | `<track> のレゾナンスを下げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › DeviceSteppers › FilterSteppers › HeardStepper › Stepper | button | `<track> のレゾナンスを上げる` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer › HeardStepper › Stepper | button | `<track> の音量を下げる` | クリック | `track_set_mix` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer › HeardStepper › Stepper | button | `<track> の音量を上げる` | クリック | `track_set_mix` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer › HeardStepper › Stepper | button | `<track> のパンを下げる` | クリック | `track_set_mix` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer › HeardStepper › Stepper | button | `<track> のパンを上げる` | クリック | `track_set_mix` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer | button | `<track> のミュート` | クリック | `track_set_mute` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer | button | `<track> のソロ` | クリック | `track_set_solo` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer | button | `<track> の録音と MIDI の対象` | クリック | `track_set_arm` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer | button | `<track> のオフ` | クリック | `track_set_off` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 1 <scene> の名前を変える・動かす` | ダブルクリックして入力、Enter | `scene_rename` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 1 <scene> の名前を変える・動かす` | Enter か F2 を押して入力、Enter | `scene_rename` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 1 <scene> の名前を変える・動かす` | ダブルクリックして入力、Escape | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 1 <scene> の名前を変える・動かす` | 上下にドラッグ | `scene_move` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace › SceneButtons | button | `<scene>` | クリック | `scene_launch` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace › SceneButtons | button | `<scene> のフォローアクション` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace › SceneButtons › WhyButton | button | `曲の終わりに <scene> を置く` | クリック | `arrange_scene` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace › SceneButtons | button | `シーン <scene> を消す` | クリックして Yes | `scene_remove` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace › SceneButtons | button | `シーン <scene> を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 2 <scene> の名前を変える・動かす` | ダブルクリックして入力、Enter | `scene_rename` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 2 <scene> の名前を変える・動かす` | Enter か F2 を押して入力、Enter | `scene_rename` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 2 <scene> の名前を変える・動かす` | ダブルクリックして入力、Escape | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace | button | `シーン 2 <scene> の名前を変える・動かす` | 上下にドラッグ | `scene_move` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › SceneRow › SceneFace › SceneButtons › WhyButton | button | `曲の終わりに <scene> を置く` | クリック (いまは押せない) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › MasterStrip › Busses › FoldButton | button | `トラックの音作りのつまみ` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › MasterStrip › Busses › AddButton | button | `+ Return` | クリック | `return_add` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › MasterStrip › Busses › AddButton | button | `+ Group` | クリック | `group_add` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › MasterStrip › HeardStepper › Stepper | button | `マスターの音量を下げる` | クリック | `master_set_volume` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › MasterStrip › HeardStepper › Stepper | button | `マスターの音量を上げる` | クリック | `master_set_volume` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › MasterStrip | button | `Master のデバイスチェーン` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls | button | `フォローアクション` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls | button | `ノートをそろえる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › ClipLaunch › Choice | combobox | `このクリップの起動が待つ境界` | 選択 | `clip_set_launch_quantize` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › ClipLaunch › Choice | combobox | `鳴っているときの起動` | 選択 | `clip_set_launch_mode` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › EnvelopePick | combobox | `エンベロープ` | 選択 | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls | button | `表示を 1 オクターブ下げる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls | button | `表示を 1 オクターブ上げる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls | button | `長さ ÷2` | クリック | `clip_set_length` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls | button | `長さ ×2` | クリック | `clip_set_length` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls | button | `全消去` | クリック | `notes_clear` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › ClipPlace › WhyButton | button | `クリップを曲の終わりに置く` | クリック | `arrange_add` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › ClipPlace | button | `クリップ削除` | クリック | `clip_clear` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid › NoteButton | button | `<pitch> 1 拍目のノート。ダブルクリックで削除、ドラッグで移動` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid › NoteButton | button | `<pitch> 1 拍目のノート。ダブルクリックで削除、ドラッグで移動` | ダブルクリック | `note_remove` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid › NoteButton | button | `<pitch> 1 拍目のノート。ダブルクリックで削除、ドラッグで移動` | ドラッグ | `note_move` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid › NoteButton | button | `<pitch> 1 拍目のノート。ダブルクリックで削除、ドラッグで移動` | 右端をドラッグ | `note_set_length` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › VelocityLane | slider | `<pitch> 1 拍目のノートの強さ` | 上下にドラッグ | `note_set_velocity` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › VelocityLane | slider | `C6 2 拍目のノートの強さ` | 上下にドラッグ | `note_set_velocity` |
| Workspace › PrefsPane › Preferences › PrefsFaces | button | `Audio` | クリック | — (画面の中だけ) |
| Workspace › PrefsPane › Preferences › PrefsFaces | button | `Input` | クリック | — (画面の中だけ) |
| Workspace › PrefsPane › Preferences › PrefsFaces | button | `MIDI` | クリック | `midi_status` |
| Workspace › PrefsPane › Preferences › PrefsFaces | button | `Map` | クリック | `midi_status` |
| Workspace › PrefsPane › Preferences › PrefsFaces | button | `Lib` | クリック | `preset_list` |
| Workspace › PrefsPane › Preferences › AudioOutput › Pick | combobox | `出力デバイス` | 選択 | `audio_set` |
| Workspace › PrefsPane › Preferences › AudioOutput | button | `既定についていく` | クリック | `audio_set` |
| Workspace › PrefsPane › Preferences › AudioOutput › Pick | combobox | `サンプルレート` | 選択 | `audio_set` |
| Workspace › PrefsPane › Preferences › AudioOutput › Pick | combobox | `バッファ` | 選択 | `audio_set` |
| Workspace › PrefsPane › Preferences › AudioOutput › Pick | combobox | `出力チャンネル` | 選択 | `audio_set` |
| Workspace › PrefsPane › Preferences › AudioOutput | button | `Restart` | クリック | `audio_restart` |
| Workspace › PrefsPane › Preferences › PrefsClose | button | `音声の設定を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Footer › StatusBar › StatusButtons | button | `音を書き出す` | クリック | — (画面の中だけ) |
| Workspace › Footer › StatusBar › StatusButtons | button | `音を探す` | クリック | `sound_search` |
| Workspace › Footer › StatusBar › StatusButtons | button | `ショートカットの一覧` | クリック | — (画面の中だけ) |
| Workspace › Footer › StatusBar › StatusButtons | button | `音声の設定` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ダブルクリック | `note_add` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ⌘A を押し、選んだノートを ← で動かす | `notes_move` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ⌘A を押し、選んだノートを ⌫ で消す | `notes_remove` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ⌘A を押し、選んだノートを ⌘X で切り取る | `notes_remove` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ⌘A を押し、選んだノートの右端をドラッグ | `notes_stretch` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ⌘A を押し、選んだノートの強さの棒をドラッグ | `notes_velocity` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | ノートを Option を押しながらドラッグ | `notes_copy` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | 格子を選び、⌘A を押し、選んだノートを ⌘U でそろえる | `notes_quantize` |
| (ウィンドウ全体) | (キー) | `⌘N` | 押す | `new` |
| (ウィンドウ全体) | (キー) | `⌘O` | 押す | `open` |
| (ウィンドウ全体) | (キー) | `⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⇧⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⌘Z` | 押す | `undo` |
| (ウィンドウ全体) | (キー) | `⇧⌘Z` | 押す | `redo` |
| (ウィンドウ全体) | (キー) | `Space` | 押す | `transport_toggle` `transport_stop` |
| (ウィンドウ全体) | (キー) | `⇧⌘M` | 空のスロットを選んで押す | `clip_set` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | セッションにフォーカスを置いて押す | `clip_clear` |
| (ウィンドウ全体) | (キー) | `⌘X` | セッションにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘C` | セッションにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘V` | ⌘C のあと、空のスロットを選んで押す | `clip_copy` |
| (ウィンドウ全体) | (キー) | `⌘D` | セッションにフォーカスを置いて押す | `clip_duplicate` |
| (ウィンドウ全体) | (キー) | `⇧⌘D` | セッションにフォーカスを置いて押す | `arrange_add` |
| (ウィンドウ全体) | (キー) | `←` | セッションにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `→` | セッションにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↑` | セッションにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↓` | セッションにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↓` | シーンの番号にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↑` | シーンの番号にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘↑` | シーンの番号にフォーカスを置いて押す | `scene_move` |
| (ウィンドウ全体) | (キー) | `⌘↓` | 上のシーンの番号にフォーカスを置いて押す | `scene_move` |
| (ウィンドウ全体) | (キー) | `⌘D` | シーンの番号にフォーカスを置いて押す | `scene_duplicate` |
| (ウィンドウ全体) | (キー) | `⇧⌘M` | シーンの番号にフォーカスを置いて押す | `scene_insert` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | シーンの番号にフォーカスを置いて押し、Yes | `scene_remove` |
| (ウィンドウ全体) | (キー) | `⌘1` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘2` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | ノートにフォーカスを置いて押す | `note_remove` |
| (ウィンドウ全体) | (キー) | `←` | ノートにフォーカスを置いて押す | `note_move` |
| (ウィンドウ全体) | (キー) | `→` | ノートにフォーカスを置いて押す | `note_move` |
| (ウィンドウ全体) | (キー) | `↑` | ノートにフォーカスを置いて押す | `note_move` |
| (ウィンドウ全体) | (キー) | `↓` | ノートにフォーカスを置いて押す | `note_move` |
| (ウィンドウ全体) | (キー) | `⇧↑` | ノートにフォーカスを置いて押す | `note_move` |
| (ウィンドウ全体) | (キー) | `⇧↓` | ノートにフォーカスを置いて押す | `note_move` |
| (ウィンドウ全体) | (キー) | `↑` | 強さの棒にフォーカスを置いて押す | `note_set_velocity` |
| (ウィンドウ全体) | (キー) | `↓` | 強さの棒にフォーカスを置いて押す | `note_set_velocity` |
| (ウィンドウ全体) | (キー) | `⇧↑` | 強さの棒にフォーカスを置いて押す | `note_set_velocity` |
| (ウィンドウ全体) | (キー) | `⇧↓` | 強さの棒にフォーカスを置いて押す | `note_set_velocity` |
| (ウィンドウ全体) | (キー) | `⌘X` | ノートにフォーカスを置いて押す | `note_remove` |
| (ウィンドウ全体) | (キー) | `⌘C` | ノートにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘V` | ⌘C のあとに押す | `notes_add` |
| (ウィンドウ全体) | (キー) | `⌘D` | ノートにフォーカスを置いて押す | `notes_copy` |
| (ウィンドウ全体) | (キー) | `⌘U` | 格子に乗っているノートにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `]` | ノートにフォーカスを置いて押す | `notes_transform` |
| (ウィンドウ全体) | (キー) | `[` | ノートにフォーカスを置いて押す | `notes_transform` |
| (ウィンドウ全体) | (キー) | `R` | ⌘A のあとに押す | `notes_transform` |
| (ウィンドウ全体) | (キー) | `I` | ⌘A のあとに押す | `notes_transform` |
| (ウィンドウ全体) | (キー) | `⌘A` | ノートにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘,` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘/` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⇧⌘E` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `Esc` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `Enter` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `F2` | 押す | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › SceneColumn › MasterStrip › LoudnessReadout | button | `マスターの大きさを測り直す` | クリック | `meter_reset` |
| Workspace › Transport › PunchControls › ClickControls › ClickPanel › Stepper | button | `カウントインの小節数を下げる` | クリック | — (画面の中だけ) |
| Workspace › Transport › PunchControls › ClickControls › ClickPanel › Stepper | button | `カウントインの小節数を上げる` | クリック | `count_in_set` |
| Workspace › Transport › PunchControls › ClickControls › ClickPanel › Stepper | button | `メトロノームの音量を下げる` | クリック | `metronome_set_level` |
| Workspace › Transport › PunchControls › ClickControls › ClickPanel › Stepper | button | `メトロノームの音量を上げる` | クリック | `metronome_set_level` |
| Workspace › PrefsPane › Preferences › MidiInputs | button | `すべて使う` | クリック | `midi_set` |
| Workspace › PrefsPane › Preferences › MidiInputs | button | `KEYS` | クリック | `midi_set` |
| Workspace › PrefsPane › Preferences › MidiInputs | button | `PADS` | クリック | `midi_set` |
| Workspace › PrefsPane › Preferences › Mappings | button | `割り当てる` | クリック | — (画面の中だけ) |
| Workspace › PrefsPane › Preferences › Mappings › Row › MappingWay | combobox | `<mapping> の送り方` | 選択 | `mapping_set_source` |
| Workspace › PrefsPane › Preferences › Mappings › Row › MappingRange › RangeInputs | textbox | `<mapping> の左端の値` | 入力して Enter | `mapping_set_range` |
| Workspace › PrefsPane › Preferences › Mappings › Row › MappingRange › RangeInputs | textbox | `<mapping> の右端の値` | 入力して Enter | `mapping_set_range` |
| Workspace › PrefsPane › Preferences › Mappings › Row › MappingRange › RangeInputs | button | `<mapping> の向きを逆にする` | クリック | `mapping_set_range` |
| Workspace › PrefsPane › Preferences › Mappings › Row | button | `<mapping> の割り当てを消す` | クリック | `mapping_remove` |
| Workspace › PrefsPane › Preferences › Mappings | combobox | `画面に部品のない操作を選ぶ` | 選択 | `midi_learn` |
| Workspace › Transport › PunchControls › PunchPanel | button | `Punch` | クリック | `punch_set_enabled` |
| Workspace › Transport › PunchControls › PunchPanel › RangeInputs | textbox | `パンチの始まり` | 入力して Enter | `punch_set` |
| Workspace › Transport › PunchControls › PunchPanel › RangeInputs | textbox | `パンチの終わり` | 入力して Enter | `punch_set` |
| Workspace › PrefsPane › Preferences › AudioInput › Pick | combobox | `入力デバイス` | 選択 | `audio_set` |
| Workspace › PrefsPane › Preferences › AudioInput › Pick | combobox | `入力チャンネル` | 選択 | `audio_set` |
| Workspace › PrefsPane › Preferences › AudioInput › ValueInput | textbox | `録音のずらし (フレーム)` | 入力して Enter | `audio_set` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Choice | combobox | `フォローアクション A` | 選択 | `clip_set_follow` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Choice | combobox | `フォローアクション A` | 「なし」を選択 | `clip_clear_follow` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Stepper | button | `フォローアクション A の割合を下げる` | クリック | `clip_set_follow` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Stepper | button | `フォローアクション A の割合を上げる` | クリック | `clip_set_follow` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Choice | combobox | `フォローアクション B` | 選択 | `clip_set_follow` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Stepper | button | `フォローアクションの間隔を下げる` | クリック | `clip_set_follow` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Stepper | button | `フォローアクションの間隔を上げる` | クリック | `clip_set_follow` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › FollowPanel › FollowFields › Choice | combobox | `フォローアクションの間隔の単位` | 選択 | `clip_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Choice | combobox | `行のフォローアクション A` | 選択 | `scene_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Choice | combobox | `行のフォローアクション A` | 「なし」を選択 | `scene_clear_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Stepper | button | `行のフォローアクション A の割合を下げる` | クリック | `scene_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Stepper | button | `行のフォローアクション A の割合を上げる` | クリック | `scene_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Choice | combobox | `行のフォローアクション B` | 選択 | `scene_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Stepper | button | `行のフォローアクションの間隔を下げる` | クリック | `scene_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Stepper | button | `行のフォローアクションの間隔を上げる` | クリック | `scene_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel › FollowFields › Choice | combobox | `行のフォローアクションの間隔の単位` | 選択 | `scene_set_follow` |
| Workspace › Desk › DrivenBy › Board › SceneFollowPanel | button | `欄を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel › Choice | combobox | `そろえる格子 (t は 3 連符)` | 選択 | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel › Stepper | button | `そろえる量を下げる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel › Stepper | button | `そろえる量を上げる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel | button | `終わりも` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel | button | `そろえる` | クリック | `notes_quantize` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel › TransformButtons | button | `ノートの時間を 2 倍にする` | クリック | `notes_transform` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel › TransformButtons | button | `ノートの時間を半分にする` | クリック | `notes_transform` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel › TransformButtons | button | `ノートの前後を逆にする` | クリック | `notes_transform` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › QuantizePanel › TransformButtons | button | `ノートを上下に返す` | クリック | `notes_transform` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LanePlot › LaneStage | listbox | `エンベロープの点` | 点のないところを押す | `envelope_set_point` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LanePlot › LaneStage | listbox | `エンベロープの点` | 点をドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LanePlot › LaneStage | listbox | `エンベロープの点` | ⇧ を押して点を選び、まとめてドラッグ | `envelope_set` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LanePlot › LaneStage | listbox | `エンベロープの点` | ⌥ を押して、線を上・下へドラッグ | `envelope_set_point` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools › LanePoint › LaneValue | button | `選んだ点の値を打ち込む` | クリックして入力、Enter | `envelope_move_point` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools › LanePoint | button | `次の点まで段にする` | クリック | `envelope_set_point` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools › LanePoint › LaneBend | button | `次の点までの曲がりを打ち込む` | クリックして入力、Enter | `envelope_set_point` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools | button | `＋ 点` | クリック | `envelope_set_point` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools | button | `× 点` | クリック | `envelope_remove_point` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools | button | `線を消す` | クリック | `envelope_clear` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools › LanePoint › LaneValue › Choice | combobox | `選んだ点の値` | 選択 | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `←` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `→` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `↑` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `↓` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `⇧←` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `⇧→` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `⇧↑` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `⇧↓` | 点を選んで押す | `envelope_move_point` |
| (ウィンドウ全体) | (キー) | `⌥↑` | 線のはじめの点を選んで押す | `envelope_set_point` |
| (ウィンドウ全体) | (キー) | `⌥↓` | 線のはじめの点を選んで押す | `envelope_set_point` |
| (ウィンドウ全体) | (キー) | `⌥⇧↑` | 線のはじめの点を選んで押す | `envelope_set_point` |
| (ウィンドウ全体) | (キー) | `⌥⇧↓` | 線のはじめの点を選んで押す | `envelope_set_point` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | 点を選んで押す | `envelope_remove_point` |
| (ウィンドウ全体) | (キー) | `⌘→` | エンベロープの点を選んで押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘←` | エンベロープの点を選んで押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⇧⌘→` | エンベロープの点を選んで押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⇧⌘←` | エンベロープの点を選んで押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘A` | エンベロープの点を選んで押す | — (画面の中だけ) |
| Workspace › Transport › PunchControls › ClickControls › HandControls › ResumeButton | button | `上書きをエンベロープに戻す` | クリック | `envelope_resume` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › EnvelopeLane › LaneTools › LaneResume | button | `線に戻す` | クリック | `envelope_resume` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar | button | `ワープ` | クリック | `clip_set_warp` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › ValueInput | textbox | `鳴らす区間の小節の数` | 入力して Enter | `clip_set_warp_bars` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WarpTempo › ValueInput | textbox | `音のもとのテンポ (BPM)` | 入力して Enter | `clip_set_warp_tempo` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WarpTempo | button | `もとのテンポを半分にする` | クリック | `clip_scale_warp` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WarpTempo | button | `もとのテンポを 2 倍にする` | クリック | `clip_scale_warp` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › MarkerTools | button | `選んだマーカーの拍を打ち込む` | クリックして入力、Enter | `warp_marker_move` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › MarkerTools | button | `＋ マーカー` | クリック | `warp_marker_add` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › MarkerTools | button | `× マーカー` | クリック | `warp_marker_remove` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WaveZoom | button | `波形を縮小` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WaveZoom | button | `波形を拡大` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WaveZoom | button | `全体` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › MarkerStrip | listbox | `ワープのマーカー` | マーカーを左右にドラッグ | `warp_marker_move` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › MarkerStrip | listbox | `ワープのマーカー` | マーカーのないところを押す | `warp_marker_add` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> フェードアウト` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveSight › WaveBeyond | button | `左の外に 5 つ: フェードアウト、フェードイン、鳴り始め、区間の始点 ほか 1 つ` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveSight › WaveBeyond | button | `右の外に 2 つ: 区間の終点、マーカー 3` | クリック | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⇧+ / + / =` | ハンドルにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `-` | ハンドルにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `0` | ハンドルにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `←` | ワープのマーカーを選んで押す | `warp_marker_move` |
| (ウィンドウ全体) | (キー) | `→` | ワープのマーカーを選んで押す | `warp_marker_move` |
| (ウィンドウ全体) | (キー) | `⇧←` | ワープのマーカーを選んで押す | `warp_marker_move` |
| (ウィンドウ全体) | (キー) | `⇧→` | ワープのマーカーを選んで押す | `warp_marker_move` |
| (ウィンドウ全体) | (キー) | `⌥←` | ワープのマーカーを選んで押す | `warp_marker_move` |
| (ウィンドウ全体) | (キー) | `⌥→` | ワープのマーカーを選んで押す | `warp_marker_move` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | ワープのマーカーを選んで押す | `warp_marker_remove` |
| (ウィンドウ全体) | (キー) | `⌘→` | ワープのマーカーの帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘←` | ワープのマーカーの帯で押す | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipBar › FollowControls | button | `スライス` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar | button | `打音` | クリック | `clip_slice` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar | combobox | `拍ごとに切る間隔` | 選択 | `clip_slice` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar › SliceTools | button | `切れ目を足す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar › SliceTools | button | `切れ目を消す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar › SliceTools | button | `切れ目から次までを聞く` | クリック | `clip_hear` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar | button | `切り分ける` | クリック | `clip_slice` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar › WaveZoom | button | `波形を縮小` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar › WaveZoom | button | `波形を拡大` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › SliceBar › WaveZoom | button | `全体` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › ClipWave › WavePlot › SliceStrip | listbox | `切れ目` | 切れ目を左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › SliceWave › ClipWave › WavePlot › SliceStrip | listbox | `切れ目` | 切れ目のないところを押す | — (画面の中だけ) |
| Workspace › Footer › MadeBars › SliceNews › JobNews | button | `もとをミュート` | クリック | `track_set_mute` |
| Workspace › Footer › MadeBars › SliceNews › JobNews | button | `切り分けの結果を片づける` | クリック | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `←` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `→` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⇧←` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⇧→` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌥←` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌥→` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘→` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘←` | 切れ目の帯で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | 切れ目の帯で押す | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › SoundPicker › SearchInput | textbox | `音声ファイルを名前で探す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › SoundPicker | button | `<sound>.wav 1 s · 48 kHz · モノラル` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › SoundPicker | button | `取り込む…` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › SoundPicker | button | `一覧…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › SoundPicker | button | `ファイルから…` | クリック | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › CutFields › Choice | combobox | `<track> 1 Source の 1 周期の決め方` | 選択 | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › CutFields › NumberField › ValueInput | textbox | `<track> 1 Source の波形の数` | 入力して Enter | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › CutFields › Choice | combobox | `<track> 1 Source のつなぎ目を混ぜる長さ` | 選択 | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › CutFields › NumberField › ValueInput | textbox | `<track> 1 Source の切り始めのフレーム` | 入力して Enter | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › CutFields › NumberField › ValueInput | textbox | `<track> 1 Source の切り終わりのフレーム` | 入力して Enter | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › CutWave › RangeGrip | slider | `<track> 1 Source の切り始め` | 左右にドラッグ | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter › CutWave › RangeGrip | slider | `<track> 1 Source の切り終わり` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › TableCutter | button | `切って鳴らす` | クリック | `table_cut` |
| (ウィンドウ全体) | (キー) | `←` | 始まりを先へ動かしてから押す | `table_cut` |
| (ウィンドウ全体) | (キー) | `→` | 切る範囲の端にフォーカスを置いて押す | `table_cut` |
| (ウィンドウ全体) | (キー) | `⇧←` | 始まりを先へ動かしてから押す | `table_cut` |
| (ウィンドウ全体) | (キー) | `⇧→` | 切る範囲の端にフォーカスを置いて押す | `table_cut` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip | button | `▾ LFO 1` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip | button | `＋ LFO` | クリック | `lfo_add` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › Choice | combobox | `LFO 1 の形` | 選択 | `lfo_set_shape` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoRate | combobox | `LFO 1 の速さ` | 選択 | `lfo_set_rate` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoRate | combobox | `LFO 1 の速さ` | 「Hz で…」を選んで入力、Enter | `lfo_set_rate` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow | button | `LFO 1 を消す` | クリック | `lfo_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoStart › LfoDial | slider | `LFO 1 の始まり` | 左右にドラッグ | `lfo_set_phase` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoStart › LfoDial | slider | `LFO 1 の始まり` | ダブルクリックか Enter で入力、Enter | `lfo_set_phase` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoStart | combobox | `LFO 1 の揺れ方` | 選択 | `lfo_set_start` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › ValueInput | textbox | `LFO 1 の種` | 入力して Enter | `lfo_set_seed` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoTargets › LfoDial | slider | `LFO 1 が <target> を動かす量` | 左右にドラッグ | `lfo_set_depth` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoTargets › LfoDial | slider | `LFO 1 が <target> を動かす量` | ダブルクリックか Enter で入力、Enter | `lfo_set_depth` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoTargets | button | `LFO 1 から <target> を外す` | クリック | `lfo_clear_target` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoTargets | button | `LFO 1 の先を、つまみを押して選ぶ` | クリックして、つまみを押す | `lfo_set_depth` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip › LfoRow › LfoTargets | combobox | `LFO 1 の先を選ぶ` | 選択 | `lfo_set_depth` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › LfoStrip | button | `終える` | クリック | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `→ / ↑` | LFO の量か始まりのつまみにフォーカスを置いて押す | `lfo_set_depth` |
| (ウィンドウ全体) | (キー) | `← / ↓` | LFO の量か始まりのつまみにフォーカスを置いて押す | `lfo_set_depth` |
| (ウィンドウ全体) | (キー) | `⇧→ / ⇧↑` | LFO の量か始まりのつまみにフォーカスを置いて押す | `lfo_set_depth` |
| (ウィンドウ全体) | (キー) | `⇧← / ⇧↓` | LFO の量か始まりのつまみにフォーカスを置いて押す | `lfo_set_depth` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | LFO の量か始まりのつまみにフォーカスを置いて押す | `lfo_clear_target` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `曲を縮小` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `曲を拡大` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `全体` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom › ToPlayhead | button | `再生位置へ動く` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `曲の線の欄` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `ループの範囲の時間を入れる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `ループの範囲の時間を抜く` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom › AddFlags | button | `再生位置の小節から拍子を変える` | クリック | `signature_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom › AddFlags | button | `再生位置の小節からテンポを変える` | クリック | `tempo_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom › ReturnAll › Return | button | `すべてのトラックを曲に戻す` | クリック | `arrange_return` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow | button | `<track> の欄 (デバイスチェーンと行き先)` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › ReturnButton › Return | button | `<track> を曲に戻す` | クリック | `arrange_return` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongRuler | (目盛り) | `曲の目盛り` | クリック | `transport_seek` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongRuler | (目盛り) | `曲の目盛り` | ドラッグ | `loop_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongOverview › Strip | (帯) | `曲の全体` | 枠の外をクリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongOverview › Strip | (帯) | `曲の全体` | 枠を下か上へドラッグ (拡大・縮小) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongOverview › Strip | (帯) | `曲の全体` | 枠か、その端を左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › SongLane | (配置) | `曲に置いたもの` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › SongLane | (配置) | `曲に置いたもの` | ドラッグ | `arrange_move` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › SongLane | (配置) | `曲に置いたもの` | ⌥ を押しながらドラッグ | `placements_copy` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › SongLane | (配置) | `曲に置いたもの` | ⌘A ですべて選んでドラッグ | `placements_move` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › SongLane | (配置) | `曲に置いたもの` | ⌘A ですべて選んで Delete | `placements_remove` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › SongLane | (配置) | `曲に置いたもの` | 端をドラッグ | `arrange_trim` |
| PlaceOffset | textbox | `中身の始まり (拍)` | 配置を選んで開き、別の拍を打って Enter | `arrange_offset` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `ループの範囲の時間を入れる` | 後ろに動かすものがあるときにクリック | `arrange_insert_time` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongZoom | button | `ループの範囲の時間を抜く` | 何かを消すなら、2 度クリック | `arrange_delete_time` |
| (ウィンドウ全体) | (キー) | `⇧+ / + / =` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `-` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `0` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `PageUp` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `PageDown` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `←` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `→` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↑` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↓` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `,` | 曲の画面にフォーカスを置いて押す | `transport_seek` |
| (ウィンドウ全体) | (キー) | `.` | 曲の画面にフォーカスを置いて押す | `transport_seek` |
| (ウィンドウ全体) | (キー) | `A` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘I` | 曲の画面にフォーカスを置いて押す | `arrange_insert_time` |
| (ウィンドウ全体) | (キー) | `⇧⌘⌫ / ⇧⌘⌦` | 何かを消すなら、2 度押す | `arrange_delete_time` |
| (ウィンドウ全体) | (キー) | `⌥Enter` | すべてを曲に戻すボタンへ Tab で移って押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘A` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | 配置を選んで押す | `arrange_remove` |
| (ウィンドウ全体) | (キー) | `⌘D` | 配置を選んで押す (何かを切るなら、2 度) | `arrange_duplicate` |
| (ウィンドウ全体) | (キー) | `⌘E` | 再生位置のある配置を選んで押す | `arrange_split` |
| (ウィンドウ全体) | (キー) | `⌥←` | 配置を選んで押す (何かを切るなら、2 度) | `arrange_move` |
| (ウィンドウ全体) | (キー) | `⌥→` | 配置を選んで押す (何かを切るなら、2 度) | `arrange_move` |
| (ウィンドウ全体) | (キー) | `⌥↑` | 配置を選んで押す (何かを切るなら、2 度) | `arrange_move` |
| (ウィンドウ全体) | (キー) | `⌥↓` | 配置を選んで押す | `arrange_move` |
| (ウィンドウ全体) | (キー) | `⌥⇧←` | 配置を選んで押す | `arrange_trim` |
| (ウィンドウ全体) | (キー) | `⌥⇧→` | 配置を選んで押す (何かを切るなら、2 度) | `arrange_trim` |
| (ウィンドウ全体) | (キー) | `⇧⌘←` | 配置を選んで押す (何かを切るなら、2 度) | `arrange_trim` |
| (ウィンドウ全体) | (キー) | `⇧⌘→` | 配置を選んで押す | `arrange_trim` |
| (ウィンドウ全体) | (キー) | `⌥⌘←` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌥⌘→` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌥⇧⌘←` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌥⇧⌘→` | 曲の画面にフォーカスを置いて押す | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongRow › SongLane | (配置) | `曲に置いた音` | 上の角 (フェードの切れ目) をドラッグ | `arrange_fade` |
| PlaceFades | textbox | `入りのフェード (拍)` | 音の配置を選んで開き、別の拍を打って Enter | `arrange_fade` |
| PlaceFades | textbox | `終わりのフェード (拍)` | 音の配置を選んで開き、別の拍を打って Enter | `arrange_fade` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongRuler › SongFlags | button | `拍子の変化` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongRuler › SongFlags | button | `拍子の変化` | ドラッグ | `signature_change_move` |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongRuler › SongTempoFlags | button | `テンポの変化` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongStage › SongTop › SongRuler › SongTempoFlags | button | `テンポの変化` | ドラッグ | `tempo_change_move` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongSignaturePanel › Fields › Signature | button | `ここからの拍子の分子を下げる` | クリック | `signature_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongSignaturePanel › Fields › Signature | button | `ここからの拍子の分子を上げる` | クリック | `signature_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongSignaturePanel › Fields › Signature › Choice | combobox | `ここからの拍子の分母` | 選択 | `signature_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongSignaturePanel › Fields › ValueInput | textbox | `拍子の変わる位置` | 入力して Enter | `signature_change_move` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongSignaturePanel › Fields | button | `消す` | クリック | `signature_change_remove` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongSignaturePanel › Fields | button | `欄を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongTempoPanel › TempoFields | button | `ここからのテンポを下げる` | クリック | `tempo_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongTempoPanel › TempoFields › ValueInput | textbox | `ここからのテンポ` | 入力して Enter | `tempo_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongTempoPanel › TempoFields | button | `ここからのテンポを上げる` | クリック | `tempo_change_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongTempoPanel › TempoFields › ValueInput | textbox | `テンポの変わる位置` | 入力して Enter | `tempo_change_move` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongTempoPanel › TempoFields | button | `消す` | クリック | `tempo_change_remove` |
| Workspace › Desk › DrivenBy › Board › SongView › SongFlagPanels › SongTempoPanel › TempoFields | button | `欄を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › SongLineHead | combobox | `線のトラック` | 選択 | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › SongLineHead | button | `線のトラックの欄` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › SongLineHead | combobox | `線の値` | 選択 | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneStage | listbox | `エンベロープの点` | 点のないところを押す | `envelope_set_point` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneStage | listbox | `エンベロープの点` | 点をドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneStage | listbox | `エンベロープの点` | ⇧ を押して点を選び、まとめてドラッグ | `envelope_set` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneStage | listbox | `エンベロープの点` | ⌥ を押して、線を上・下へドラッグ | `envelope_set_point` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneTools › LanePoint › LaneValue | button | `選んだ点の値を打ち込む` | クリックして入力、Enter | `envelope_move_point` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneTools › LanePoint | button | `次の点まで段にする` | クリック | `envelope_set_point` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneTools › LanePoint › LaneBend | button | `次の点までの曲がりを打ち込む` | クリックして入力、Enter | `envelope_set_point` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneTools | button | `＋ 点` | クリック | `envelope_set_point` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneTools | button | `× 点` | クリック | `envelope_remove_point` |
| Workspace › Desk › DrivenBy › Board › SongView › SongLinePanel › SongLinePlot › LaneTools | button | `線を消す` | クリック | `envelope_clear` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › BrowserHead | button | `プロジェクトの音声ファイル…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › BrowserHead › MidiButton | button | `MIDI ファイル…` | クリック | `midi_read` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › BrowserHead | button | `音を探す欄を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundFolders | button | `<folder> を、探すフォルダから外す` | クリック | `sound_folder_remove` `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundFolders | button | `フォルダを足す…` | クリック | `sound_folder_add` `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundFolders | button | `調べ直す` | クリック | `sound_scan` `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundSearch › SearchInput | textbox | `音を名前とフォルダで探す` | 入力 | `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundSearch › SoundFilters | combobox | `長さで絞る` | 選択 | `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundSearch › SoundFilters | combobox | `サンプリングレートで絞る` | 選択 | `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundSearch › SoundFilters | combobox | `チャンネル数で絞る` | 選択 | `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundResults › SoundRows | listbox | `見つけた音` | 行をクリック | `sound_outline` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundResults › SoundRows | listbox | `見つけた音` | 行を、オーディオの空のスロットへドラッグ | `sound_outline` `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundResults › SoundRows | listbox | `見つけた音` | 行を、並んだデバイスチェーンのサンプラーかウェーブテーブルへドラッグ | `sound_outline` `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › ImportButtons | button | `新しいトラック › シーン 1` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › ImportButtons | button | `切り分ける › シーン 1` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › ImportButtons | button | `取り込むだけ` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › FoundPlay | button | `Amen.wav を鳴らす` | クリック | `sound_play` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › FoundWave | button | `もう 1 度` | クリック | `sound_outline` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › FoundSettings › Stepper | button | `取り込む前の音を鳴らす大きさを下げる` | クリック | `sound_play_set` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › FoundSettings › Stepper | button | `取り込む前の音を鳴らす大きさを上げる` | クリック | `sound_play_set` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › FoundSettings | button | `曲に合わせる` | クリック | `sound_play_set` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › FoundSettings | button | `選んだら鳴らす` | クリック | `sound_play_set` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundSound › FoundPlay | button | `Amen.wav を止める` | クリック | `sound_stop` |
| (ウィンドウ全体) | (キー) | `↓` | 見つけた音の一覧で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↑` | 見つけた音の一覧で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `PageDown` | 見つけた音の一覧で押す | `sound_outline` |
| (ウィンドウ全体) | (キー) | `PageUp` | 見つけた音の一覧で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `→` | 見つけた音の一覧で押す | `sound_play` |
| (ウィンドウ全体) | (キー) | `←` | 見つけた音の一覧で押す | `sound_stop` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundFolders | button | `いま調べる` | クリック | `sound_scan` `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundResults | button | `もう 1 度探す` | クリック | `sound_search` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadGrid | listbox | `<track> 1 Source のパッド` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadGrid | button | `低いほうの 16 個を見せる (パッド 0 枚)` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadGrid | button | `高いほうの 16 個を見せる (パッド 1 枚)` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadBar | button | `▶ 聞く` | クリック | `pad_play` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadBar | button | `消す` | クリック | `pad_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadBar | button | `すべて消す` | クリック | `pads_clear` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadBar | button | `強さ 1–90` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadBar | button | `強さ 91–127` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › PadKeys › ValueInput | textbox | `<track> 1 Source <pad> の名前` | 入力して Enter | `pad_rename` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › PadKeys › ValueInput | textbox | `<track> 1 Source <pad> のノート` | 入力して Enter | `pad_set_keys` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › PadKeys › ValueInput | textbox | `<track> 1 Source <pad> の強さの下限` | 入力して Enter | `pad_set_keys` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › PadKeys › ValueInput | textbox | `<track> 1 Source <pad> の強さの上限` | 入力して Enter | `pad_set_keys` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › PadExit | combobox | `<track> 1 Source <pad> の出口` | 選択 | `pad_set_chain` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace | button | `音を選ぶ…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace › Waveform › WavePlot › WaveGrip | slider | `<track> 1 Source <pad> 始点` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace › Waveform › WavePlot › WaveGrip | slider | `<track> 1 Source <pad> 終点` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Start` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Start` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Start` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> End` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> End` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> End` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Root` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Root` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Root` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Fine` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Fine` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Fine` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 1 Source <pad> Mode` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › Selector › Switch | button | `<track> 1 Source <pad> Reverse` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › Selector › Switch | button | `<track> 1 Source <pad> Loop` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop start` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop start` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop start` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop end` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop end` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop end` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop fade` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop fade` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Loop fade` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Attack` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Attack` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Attack` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Decay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Decay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Decay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Sustain` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Sustain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Sustain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Release` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Release` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Release` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Pan` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Pan` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Pan` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › Selector › Switch | button | `<track> 1 Source <pad> Mute` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Choke` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Choke` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source <pad> Choke` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads | button | `＋ <pad> にパッドを足す` | クリック | `pad_add` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace › SamplePicker › SoundPicker › SearchInput | textbox | `音声ファイルを名前で探す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace › SamplePicker › SoundPicker | button | `<asset>.wav 2 s · 48 kHz · ステレオ` | クリック | `pad_set_sample` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace › SamplePicker › SoundPicker | button | `取り込む…` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace › SamplePicker › SoundPicker | button | `一覧…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › PadKit › KnownPads › PadFace › SamplerFace › SamplePicker › SoundPicker | button | `外す` | クリック | `pad_set_sample` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundPads › Known › Kit › PadGrid | listbox | `<track> のパッド` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › FoundPads › Known › Kit › PadGrid | button | `<track> › <pad>` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › BrowserPanel › SoundResults › SoundRows | listbox | `見つけた音` | 行を、ドラムのパッドのマスへドラッグ | `sound_outline` `asset_import` |
| (ウィンドウ全体) | (キー) | `→` | パッドのマス目で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `←` | パッドのマス目で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↑` | パッドのマス目で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `↓` | パッドのマス目で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `PageUp` | パッドのマス目で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `PageDown` | パッドのマス目で押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | パッドのマス目で押す | `pad_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 1 Scale を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 1 Scale` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 1 Scale をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 1 Scale を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 1 Scale を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 2 Chord を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 2 Chord` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 2 Chord をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 2 Chord を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 2 Chord を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 3 Arpeggiator を並べ替える` | 上下にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 3 Arpeggiator` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 3 Arpeggiator をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 3 Arpeggiator を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 3 Arpeggiator を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 4 Source` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 5 Drive を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 5 Drive` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 5 Drive をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 5 Drive を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 5 Drive を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 6 Crush を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 6 Crush` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 6 Crush をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 6 Crush を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 6 Crush を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 7 Filter を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 7 Filter` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 7 Filter をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 7 Filter を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 7 Filter を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 8 Gain を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 8 Gain` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 8 Gain をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 8 Gain を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 8 Gain を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 9 EQ を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 9 EQ` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 9 EQ をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 9 EQ を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 9 EQ を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 10 Saturator を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 10 Saturator` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 10 Saturator をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 10 Saturator を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 10 Saturator を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 11 Delay を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 11 Delay` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 11 Delay をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 11 Delay を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 11 Delay を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 12 Reverb を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 12 Reverb` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 12 Reverb をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 12 Reverb を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 12 Reverb を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 13 Compressor を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 13 Compressor` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 13 Compressor をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 13 Compressor を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 13 Compressor を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 14 Limiter を並べ替える` | 上下にドラッグ | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 14 Limiter` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 14 Limiter をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 14 Limiter を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 14 Limiter を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 15 Chorus を並べ替える` | 上下にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 15 Chorus` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 15 Chorus をバイパスする` | クリック | `device_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 15 Chorus を消す` | クリックして Yes | `device_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 15 Chorus を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace | combobox | `デバイスを足す` | 選択 | `device_insert` |
| (ウィンドウ全体) | (キー) | `←` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `→` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `↑` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `↓` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `⇧←` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `⇧→` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `⇧↑` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `⇧↓` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | つまみにフォーカスを置いて押す | `device_set_param` |
| (ウィンドウ全体) | (キー) | `⌘↑` | つまみにフォーカスを置いて押す | `device_move` |
| (ウィンドウ全体) | (キー) | `⌘↓` | つまみにフォーカスを置いて押す | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel | button | `デバイスチェーンの面` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel | button | `行き先の面` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel | button | `トラックの欄を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel | button | `マスターの欄を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Scale Transpose` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Scale Transpose` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Scale Transpose` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 1 Scale Root` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 1 Scale Scale` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 1 Scale Outside` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 1` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 1` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 1` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 1 velocity` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 1 velocity` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 1 velocity` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 2` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 2` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 2` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 2 velocity` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 2 velocity` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 2 velocity` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 3` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 3` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 3` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 3 velocity` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 3 velocity` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 3 velocity` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 4` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 4` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 4` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 4 velocity` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 4 velocity` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 4 velocity` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 5` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 5` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 5` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 5 velocity` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 5 velocity` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 5 velocity` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 6` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 6` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 6` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 6 velocity` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 6 velocity` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 2 Chord Note 6 velocity` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 3 Arpeggiator Rate` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 3 Arpeggiator Style` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Gate` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Gate` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Gate` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Octaves` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Octaves` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Octaves` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 3 Arpeggiator Hold` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 3 Arpeggiator Retrigger` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Seed` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Seed` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 3 Arpeggiator Seed` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 4 Source Instrument` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 5 Drive をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 5 Drive Drive` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 5 Drive Drive` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 5 Drive Drive` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 5 Drive Distortion` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 6 Crush をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 6 Crush Bits` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 6 Crush Bits` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 6 Crush Bits` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 6 Crush Rate` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 6 Crush Rate` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 6 Crush Rate` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 7 Filter をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 7 Filter Filter` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 7 Filter Cutoff` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 7 Filter Cutoff` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 7 Filter Cutoff` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 7 Filter Resonance` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 7 Filter Resonance` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 7 Filter Resonance` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 8 Gain をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 8 Gain Gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 8 Gain Gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 8 Gain Gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 9 EQ をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Low cut` | ドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Low cut` | ⌥ を押してドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Low cut` | ホイール | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Low shelf` | ドラッグ | `batch` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Low shelf` | ⌥ を押してドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Low shelf` | ホイール | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Bell 1` | ドラッグ | `batch` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Bell 1` | ⌥ を押してドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Bell 1` | ホイール | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Bell 2` | ドラッグ | `batch` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Bell 2` | ⌥ を押してドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ Bell 2` | ホイール | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ High shelf` | ドラッグ | `batch` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ High shelf` | ⌥ を押してドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ High shelf` | ホイール | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ High cut` | ドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ High cut` | ⌥ を押してドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › EqGraph › Handle | slider | `<track> 9 EQ High cut` | ホイール | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 9 EQ Low cut` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low cut freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low cut freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low cut freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low cut Q` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low cut Q` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low cut Q` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 9 EQ Low shelf` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf Q` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf Q` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Low shelf Q` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 9 EQ Bell 1` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 Q` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 Q` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 1 Q` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 9 EQ Bell 2` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 Q` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 Q` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ Bell 2 Q` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 9 EQ High shelf` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf Q` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf Q` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High shelf Q` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 9 EQ High cut` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High cut freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High cut freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High cut freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High cut Q` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High cut Q` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 9 EQ High cut Q` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 10 Saturator をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 10 Saturator Shape` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Drive` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Drive` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Drive` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Output` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Output` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Output` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Mix` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Mix` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 10 Saturator Mix` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 11 Delay をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 11 Delay Sync` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Time` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Time` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Time` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Offset` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Offset` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Offset` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 11 Delay Mode` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Feedback` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Feedback` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Feedback` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Low cut` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Low cut` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Low cut` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay High cut` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay High cut` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay High cut` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Mix` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Mix` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 11 Delay Mix` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 12 Reverb をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Size` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Size` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Size` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Decay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Decay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Decay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Damping` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Damping` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Damping` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Pre-delay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Pre-delay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Pre-delay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Width` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Width` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Width` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Mix` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Mix` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 12 Reverb Mix` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 13 Compressor をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › KeyRow › RouteSelect | combobox | `<track> 13 Compressor の鍵` | 選択 | `device_set_key` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Threshold` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Threshold` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Threshold` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Ratio` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Ratio` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Ratio` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Knee` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Knee` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Knee` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Attack` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Attack` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Attack` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Release` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Release` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Release` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Lookahead` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Lookahead` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Lookahead` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 13 Compressor Detector` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Link` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Link` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Link` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 13 Compressor Key lo cut` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Key lo cut freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Key lo cut freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Key lo cut freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 13 Compressor Key hi cut` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Key hi cut freq` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Key hi cut freq` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Key hi cut freq` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Makeup` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Makeup` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Makeup` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Mix` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Mix` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 13 Compressor Mix` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 14 Limiter をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Input` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Input` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Input` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Ceiling` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Ceiling` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Ceiling` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Release` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Release` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 14 Limiter Release` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead › GroupButton › WhyButton | button | `<track> 15 Chorus をラックにする` | クリック | `rack_group` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Rate` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Rate` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Rate` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Depth` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Depth` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Depth` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Voices` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Voices` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Voices` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Spread` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Spread` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Spread` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Dry below` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Dry below` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Dry below` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Mix` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Mix` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 15 Chorus Mix` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace | button | `<track> のチェーンのプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 1 Scale のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 2 Chord のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 3 Arpeggiator のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 4 Source のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 5 Drive のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 6 Crush のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 7 Filter のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 8 Gain のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 9 EQ のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 10 Saturator のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 11 Delay のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 12 Reverb のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 13 Compressor のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 14 Limiter のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceHead | button | `<track> 15 Chorus のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker | button | `プリセットの欄を閉じる` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetTop › SearchInput | textbox | `プリセットを名前で探す` | 入力して Enter | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetTop | button | `保存…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › Load | button | `aoto の <preset> を当てる` | クリック | `preset_load` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › Load | button | `<preset> を当てる` | クリック | `preset_load` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › Edit | button | `<preset> の名前を変える` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › Edit | button | `<preset> を消す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › Load | button | `aoto の <preset> はここでは使えません: <reason>` | 押せない (理由が出ている) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › Load | button | `<preset> はここでは使えません: <reason>` | 押せない (理由が出ている) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › Load | button | `<preset> は当てられません: <reason>` | 押せない (理由が出ている) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetTop › EditInput | textbox | `保存するプリセットの名前` | 入力して Enter | `preset_save` `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › PresetRows › PresetLine › EditInput | textbox | `<preset> の新しい名前` | 入力して Enter | `preset_rename` `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetTop › PresetAsk | button | `戻る` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetTop › PresetAsk | button | `置き換える` | クリック | `preset_save` `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetTop › PresetAsk | button | `消す` | クリック | `preset_delete` `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetTop | button | `保存…` | 押せない (理由が出ている) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › PresetPicker › PresetList › LibraryUnread | button | `読み直す` | クリック | `preset_list` |
| Workspace › PrefsPane › Preferences › LibraryFolder | button | `フォルダを選ぶ…` | クリック | `library_set` `preset_list` |
| Workspace › PrefsPane › Preferences › LibraryFolder | button | `既定に戻す` | クリック | `library_set` `preset_list` |
| (ウィンドウ全体) | (キー) | `⇧⌘↑` | ラックの隣のデバイスにフォーカスを置いて押す | `device_move` |
| (ウィンドウ全体) | (キー) | `⇧⌘↓` | 次のチェーンのあるデバイスにフォーカスを置いて押す | `device_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › RackGrip | button | `<track> ラック 1 を並べ替える` | 上下にドラッグ | `rack_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 1 のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › WhyButton | button | `<track> ラック 1 にマクロを足す` | クリック | `macro_add` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › WhyButton | button | `<track> ラック 1 にチェーンを足す` | クリック | `rack_chain_add` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › WhyButton | button | `<track> ラック 1 をほどく` | クリック | `rack_ungroup` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 1 をバイパスする` | クリック | `rack_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 1 を消す` | クリックして Yes | `rack_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 1 を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob › ParamDial › Knob | slider | `<track> ラック 1 マクロ 1` | 左右にドラッグ | `macro_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob › ParamDial › Knob | slider | `<track> ラック 1 マクロ 1` | ダブルクリックか Enter で入力、Enter | `macro_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob › ParamDial › Knob | slider | `<track> ラック 1 マクロ 1` | ⌥ クリック | `macro_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob | button | `<track> ラック 1 マクロ 1 の設定` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainRowHead | button | `<track> ラック 1 チェーン 1 <chain>` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainRowHead | button | `<track> ラック 1 チェーン 1 <chain> をミュートする` | クリック | `rack_chain_set_mute` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › ParamDial › Knob | slider | `<track> ラック 1 チェーン 1 <chain> の音量` | 左右にドラッグ | `rack_chain_set_gain` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › ParamDial › Knob | slider | `<track> ラック 1 チェーン 1 <chain> の音量` | ダブルクリックか Enter で入力、Enter | `rack_chain_set_gain` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › ParamDial › Knob | slider | `<track> ラック 1 チェーン 1 <chain> の音量` | ⌥ クリック | `rack_chain_set_gain` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools | button | `<track> ラック 1 チェーン 1 <chain> の名前を変える` | クリックして入力、Enter | `rack_chain_rename` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › WhyButton | button | `<track> ラック 1 チェーン 1 <chain> を複製する` | クリック | `rack_chain_duplicate` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › EffectAdd | combobox | `<track> ラック 1 チェーン 1 <chain> にエフェクトを足す` | 選択 | `device_insert` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › WhyButton | button | `<track> ラック 1 チェーン 1 <chain> を消す` | クリック (いまは押せない) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › RackGrip | button | `<track> ラック 2 を並べ替える` | 上下にドラッグ | `rack_move` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 2 のプリセット` | クリック | `preset_list` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › WhyButton | button | `<track> ラック 2 にマクロを足す` | クリック | `macro_add` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › WhyButton | button | `<track> ラック 2 にチェーンを足す` | クリック | `rack_chain_add` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › WhyButton | button | `<track> ラック 2 をほどく` | クリック (いまは押せない) | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 2 をバイパスする` | クリック | `rack_set_bypass` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 2 を消す` | クリックして Yes | `rack_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead | button | `<track> ラック 2 を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob › ParamDial › Knob | slider | `<track> ラック 2 マクロ 1 <macro>` | 左右にドラッグ | `macro_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob › ParamDial › Knob | slider | `<track> ラック 2 マクロ 1 <macro>` | ダブルクリックか Enter で入力、Enter | `macro_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob › ParamDial › Knob | slider | `<track> ラック 2 マクロ 1 <macro>` | ⌥ クリック | `macro_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroKnob | button | `<track> ラック 2 マクロ 1 <macro> の設定` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainRowHead | button | `<track> ラック 2 チェーン 1 (名前なし)` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainRowHead | button | `<track> ラック 2 チェーン 1 (名前なし) をミュートする` | クリック | `rack_chain_set_mute` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › ParamDial › Knob | slider | `<track> ラック 2 チェーン 1 (名前なし) の音量` | 左右にドラッグ | `rack_chain_set_gain` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › ParamDial › Knob | slider | `<track> ラック 2 チェーン 1 (名前なし) の音量` | ダブルクリックか Enter で入力、Enter | `rack_chain_set_gain` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › ParamDial › Knob | slider | `<track> ラック 2 チェーン 1 (名前なし) の音量` | ⌥ クリック | `rack_chain_set_gain` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools | button | `<track> ラック 2 チェーン 1 (名前なし) の名前を変える` | クリックして入力、Enter | `rack_chain_rename` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › WhyButton | button | `<track> ラック 2 チェーン 1 (名前なし) を複製する` | クリック | `rack_chain_duplicate` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › EffectAdd | combobox | `<track> ラック 2 チェーン 1 (名前なし) にエフェクトを足す` | 選択 | `device_insert` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › WhyButton | button | `<track> ラック 2 チェーン 1 (名前なし) を消す` | クリックして Yes | `rack_chain_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainTools › WhyButton | button | `<track> ラック 2 チェーン 1 (名前なし) を消す` | クリックして No | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainRowHead | button | `<track> ラック 2 チェーン 2 (名前なし)` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackLane › ChainRowHead | button | `<track> ラック 2 チェーン 2 (名前なし) をミュートする` | クリック | `rack_chain_set_mute` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer | button | `<track> ラック 2 マクロ 1 <macro> の名前を変える` | クリックして入力、Enter | `macro_rename` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer | button | `<track> ラック 2 マクロ 1 <macro> を消す` | クリック | `macro_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer › MacroPicker | button | `<track> ラック 2 マクロ 1 <macro> の先を、つまみを押して選ぶ` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer › MacroPicker | combobox | `<track> ラック 2 マクロ 1 <macro> の先を選ぶ` | 選択 | `macro_map` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer › MacroTargets › RangeInputs | textbox | `<track> ラック 2 マクロ 1 <macro> が 0 % のときの <target>` | 入力して Enter | `macro_map` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer › MacroTargets › RangeInputs | textbox | `<track> ラック 2 マクロ 1 <macro> が 100 % のときの <target>` | 入力して Enter | `macro_map` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer › MacroTargets | button | `<track> ラック 2 マクロ 1 <macro> の <target> の向きを逆にする` | クリック | `macro_map` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackMacros › MacroDrawer › MacroTargets | button | `<track> ラック 2 マクロ 1 <macro> から <target> を外す` | クリック | `macro_unmap` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › HeadConfirm | button | `Yes` | クリック | `rack_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › RackCard › RackHead › HeadConfirm | button | `No` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace | button | `音を選ぶ…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › Waveform › WavePlot › WaveGrip | slider | `<track> 1 Source 始点` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › Waveform › WavePlot › WaveGrip | slider | `<track> 1 Source 終点` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › Waveform › WavePlot › WaveGrip | slider | `<track> 1 Source ループの始点` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › Waveform › WavePlot › WaveGrip | slider | `<track> 1 Source ループの終点` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › Waveform › WavePlot › WaveGrip | slider | `<track> 1 Source ループのクロスフェード` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 1 Source Instrument` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Start` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Start` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Start` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source End` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source End` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source End` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Root` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Root` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Root` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Fine` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Fine` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Fine` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 1 Source Mode` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 1 Source Reverse` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Switch | button | `<track> 1 Source Loop` | クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop start` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop start` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop start` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop end` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop end` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop end` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop fade` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop fade` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Loop fade` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Attack` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Attack` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Attack` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Decay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Decay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Decay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Sustain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Sustain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Sustain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Release` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Release` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Release` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 1 Source Gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SamplePicker › SoundPicker › SearchInput | textbox | `音声ファイルを名前で探す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SamplePicker › SoundPicker | button | `<asset>.wav 2 s · 48 kHz · ステレオ` | クリック | `track_set_sample` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SamplePicker › SoundPicker | button | `取り込む…` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SamplePicker › SoundPicker | button | `一覧…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SamplePicker › SoundPicker | button | `外す` | クリック | `track_clear_sample` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SoundState | button | `探す…` | クリック | `asset_locate` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SoundState | button | `足りないファイル…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SoundState | button | `確かめ直す` | クリック | `asset_verify` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › SamplerFace › SoundState | button | `別の音を選ぶ…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable | button | `表を選ぶ…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable | button | `音から切る…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SamplePicker › SoundPicker › SearchInput | textbox | `音声ファイルを名前で探す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SamplePicker › SoundPicker | button | `<table>.wav 341.3 ms · 48 kHz · モノラル` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SamplePicker › SoundPicker | button | `<asset>.wav 2 s · 48 kHz · ステレオ` | クリック | `track_set_table` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SamplePicker › SoundPicker | button | `取り込む…` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SamplePicker › SoundPicker | button | `一覧…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SamplePicker › SoundPicker | button | `外す` | クリック | `track_clear_table` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SoundState | button | `探す…` | クリック | `asset_locate` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › SourceFace › SourcePlace › OwnTable › SoundState | button | `足りないファイル…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Attack` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Attack` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Attack` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Decay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Decay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Decay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Sustain` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Sustain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Sustain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Release` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Release` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Release` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Gain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Gain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Gain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Ratio` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Ratio` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Ratio` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Mod fine` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Mod fine` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Mod fine` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index attack` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index attack` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index attack` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index decay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index decay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index decay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index sustain` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index sustain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Index sustain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 4 Source Mod shape` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 4 Source Table` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position sweep` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position sweep` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position sweep` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position attack` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position attack` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position attack` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position decay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position decay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position decay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position sustain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position sustain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Position sustain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Warp` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Warp` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Warp` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 4 Source Wave 1` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 4 Source Wave 2` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Level 2` | 左右にドラッグ | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Level 2` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Level 2` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Pitch 2` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Pitch 2` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Pitch 2` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Fine 2` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Fine 2` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Fine 2` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Pulse width` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Pulse width` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Pulse width` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Sub` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Sub` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Sub` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Noise` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Noise` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Noise` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › Selector › Choice | combobox | `<track> 4 Source Filter` | 選択 | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff sweep` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff sweep` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff sweep` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff attack` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff attack` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff attack` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff decay` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff decay` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff decay` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff sustain` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff sustain` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Cutoff sustain` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Resonance` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Resonance` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Resonance` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Drive` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Drive` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Drive` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Key track` | 左右にドラッグ | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Key track` | ダブルクリックか Enter で入力、Enter | `device_set_param` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › DevicesFace › ChainFace › ChainList › DeviceCard › DeviceBody › ParamRows › Row$1 › DeviceDial › ParamDial › Knob | slider | `<track> 4 Source Key track` | ⌥ クリック | `device_set_param` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> 区間の始点` | 左右にドラッグ | `clip_set_region` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> 区間の終点` | 左右にドラッグ | `clip_set_region` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> 鳴り始め` | 左右にドラッグ | `clip_set_start` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> ループの始点` | 左右にドラッグ | `clip_set_loop` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> ループの終点` | 左右にドラッグ | `clip_set_loop` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> フェードイン` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › ClipWave › WavePlot › WaveGrip | slider | `<track> <clip> ループのクロスフェード` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Gain` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Gain` | ダブルクリックか Enter で入力、Enter | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Gain` | ⌥ クリック | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Transp` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Transp` | ダブルクリックか Enter で入力、Enter | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Transp` | ⌥ クリック | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fine` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fine` | ダブルクリックか Enter で入力、Enter | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fine` | ⌥ クリック | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fade In` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fade In` | ダブルクリックか Enter で入力、Enter | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fade In` | ⌥ クリック | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fade Out` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fade Out` | ダブルクリックか Enter で入力、Enter | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Fade Out` | ⌥ クリック | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Loop Fade` | 左右にドラッグ | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Loop Fade` | ダブルクリックか Enter で入力、Enter | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipDials › ParamDial › Knob | slider | `<track> <clip> Loop Fade` | ⌥ クリック | `clip_set_sound` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipBar › FollowControls | button | `ループ` | クリック | `clip_set_loop_enabled` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WarpTempo › UnsetTempo › HeardTempo | button | `137.1 BPM を使う` | クリック | `batch` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › ClipPicture › ClipWarp › WarpBar › WarpTempo › UnsetTempo › LongTempo | button | `テンポを聞く` | クリック | `clip_tempo` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › EmptySlot › SoundPicker › SearchInput | textbox | `音声ファイルを名前で探す` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › EmptySlot › SoundPicker | button | `<asset>.wav 2 s · 48 kHz · ステレオ` | クリック | `clip_set_audio` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › EmptySlot › SoundPicker | button | `取り込む…` | クリック | `asset_import` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › EmptySlot › SoundPicker | button | `一覧…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › EmptySlot › RecordHere › RecordButton | button | `録音の対象にする` | クリック | `track_set_arm` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › EmptySlot › RecordHere | button | `テイク…` | クリック | `take_list` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › SoundState | button | `探す…` | クリック | `asset_locate` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › SoundState | button | `足りないファイル…` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › AudioClipFace › ClipSound › SoundState | button | `確かめ直す` | クリック | `asset_verify` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › EmptySlot › RecordHere › RecordButton | button | `録音` | クリック | `record_start` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › StripTop › Choice | combobox | `<track> で入力の音を聞く` | 選択 | `track_set_monitor` |
| Workspace › Footer › MonitorBar | button | `入力を聞く` | クリック | `monitor_listen` |
| Workspace › Footer › MonitorBar | button | `聞くのをやめる` | クリック | `monitor_listen` |
| Workspace › Footer › LearnBar › Bar | button | `やめる` | クリック | `midi_learn` `midi_status` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › Slots › SlotButton | button | `<track> シーン7 録音中` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackStrip › TrackMixer | button | `<track> の録音の対象` | クリック | `track_set_arm` |
| Workspace › Footer › RecordingBars › RecordingBar › Live | button | `録音を終える` | クリック | `record_stop` |
| Workspace › Footer › RecordingBars › RecordingBar › Result | button | `録ったテイクの一覧` | クリック | `take_list` |
| Workspace › Footer › RecordingBars › RecordingBar › Result | button | `録音の結果を片づける` | クリック | — (画面の中だけ) |
| Workspace › Footer › RecordingBars › PerformanceBar › Progress | button | `捨てる` | クリック | `song_record_cancel` |
| Workspace › Footer › RecordingBars › PerformanceBar › Ended | button | `取り消す` | クリック | `undo` |
| Workspace › Footer › RecordingBars › PerformanceBar › Ended | button | `曲を聞く` | クリック | `arrange_return` |
| Workspace › Footer › RecordingBars › PerformanceBar › Ended | button | `演奏の結果を片づける` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › BlankSlot › RecordNotes › RecordButton | button | `弾いて録る` | クリック | `record_start` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › BlankSlot › RecordNotes › Choice | combobox | `録りながら、始まりを寄せる格子` | 選択 | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › RecordOver › RecordNotes › RecordButton | button | `重ねて録る` | クリック | `record_start` |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › ClipEditor › RollToolbar › ClipBar › FollowControls › QuantizeControls › RecordOver › RecordNotes › Choice | combobox | `録りながら、始まりを寄せる格子` | 選択 | — (画面の中だけ) |
| Workspace › Footer › RecordingBars › NotingBar | button | `ノートの録音を終える` | クリック | `record_stop` |
| Workspace › Footer › RecordingBars › NotingBar | button | `ノートの録音の結果を片づける` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog › BounceWhatFields › Choice | combobox | `書くもの` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog › BounceWhatFields › Pick | combobox | `クリップ` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog › BounceWhatFields › NumberField › ValueInput | textbox | `鳴らす周の数` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog › BounceWhatFields | button | `最後の 1 周だけ` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog › BounceMore | button | `もとのトラックを消す` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog › BounceMore › Choice | combobox | `バウンスのサンプルレート` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog | button | `閉じる (Esc)` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › BounceDialog › Dialog | button | `バウンス` | クリック | `bounce` |
| Workspace › Footer › MadeBars › BounceBar › JobNews | button | `見る` | クリック | — (画面の中だけ) |
| Workspace › Footer › MadeBars › BounceBar › JobNews | button | `バウンスの結果を片づける` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportWhatFields › Choice | combobox | `書き出すもの` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportWhatFields › Pick | combobox | `シーン` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportWhatFields › NumberField › ValueInput | textbox | `書き出す長さ` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportTailFields › Choice | combobox | `余韻` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportShape › Choice | combobox | `形式` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportShape › Choice | combobox | `書き出すサンプルレート` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportShape | button | `メトロノームも入れる` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportLevel | button | `ピーク` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportLevel | button | `True Peak` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportLevel | button | `LUFS` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportStems | button | `トラックごとにも分ける` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportMidi | button | `曲のノート…` | クリック | `midi_export` |
| Workspace › Overlays › Lists › ExportDialog › Dialog | button | `閉じる (Esc)` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog | button | `書き出す…` | クリック | `export` |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportShape | button | `ディザー` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportLevel › NumberField › ValueInput | textbox | `そろえるピーク` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportLevel › NumberField › ValueInput | textbox | `そろえる True Peak` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportLevel › NumberField › ValueInput | textbox | `そろえる LUFS` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportWhatFields › SongRange › EndField › ValueInput | textbox | `書き出す範囲の始まり` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportWhatFields › SongRange › EndField › ValueInput | textbox | `書き出す範囲の終わり` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportWhatFields › SongRange | button | `ループの範囲` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportWhatFields › SongRange | button | `全体` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportTailFields › NumberField › ValueInput | textbox | `余韻の上限` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportTailFields › NumberField › ValueInput | textbox | `余韻の長さ` | 入力して Enter | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog | button | `保存先を選び直す…` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog | button | `書き出す` | クリック | `export` |
| Workspace › Footer › ExportBar › JobNews | button | `書き出しの結果を片づける` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › LowerPanel › PianoRoll › SlotToFill › BlankSlot | button | `MIDI ファイル…` | クリック | `midi_read` |
| Workspace › Overlays › Lists › MidiDialog › Dialog › MidiTracks | button | `2 Break 4 ノート · 4 拍 · C1–F#1 · ch 1, 10` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › MidiDialog › Dialog › MidiTracks | button | `3 Reese 2 ノート · 4 拍 · A0–C1 · ch 1` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › MidiDialog › Dialog › MidiTracks › Pick | combobox | `チャンネル` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › MidiDialog › Dialog › MidiTracks › MidiTempos › Pick | combobox | `途中のテンポの変化` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › MidiDialog › Dialog › MidiAim › Pick | combobox | `置くトラック` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › MidiDialog › Dialog › MidiAim › Pick | combobox | `シーン` | 選択 | — (画面の中だけ) |
| Workspace › Overlays › Lists › MidiDialog › Dialog | button | `閉じる (Esc)` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › MidiDialog › Dialog | button | `置く` | クリック | `midi_import` |
| Workspace › Footer › MadeBars › MidiBar › JobNews | button | `MIDI ファイルの結果を片づける` | クリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › ExportDialog › Dialog › ExportMidi | button | `開いているクリップのノート…` | クリック | `midi_export` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › RouteRow | button | `<track> の行き先: 04 <group> → Master、センド 1` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › RouteRow | button | `<return> の行き先: Master、センド 0` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › RouteRow | button | `<group> の行き先: Master、センド 0` | クリック | — (画面の中だけ) |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › RoutingFace › RouteOutput › RouteSelect | combobox | `<track> の出力` | 選択 | `track_set_output` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › RoutingFace › SendRow › ParamDial › Knob | slider | `<track> から 02 <return> へのセンド` | 左右にドラッグ | `send_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › RoutingFace › SendRow › ParamDial › Knob | slider | `<track> から 02 <return> へのセンド` | ダブルクリックか Enter で入力、Enter | `send_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › RoutingFace › SendRow › ParamDial › Knob | slider | `<track> から 02 <return> へのセンド` | ⌥ クリック | `send_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › RoutingFace › SendRow | button | `<track> から 02 <return> へのセンドを、ストリップの前から送る` | クリック | `send_set_pre` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › RoutingFace › SendRow | button | `<track> から 02 <return> へのセンドを消す` | クリック | `send_remove` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › RoutingFace › AddSend › RouteSelect | combobox | `センドを足す` | 選択 | `send_set` |
| Workspace › Desk › DrivenBy › SidePanel › TrackPanel › BounceButton | button | `<track> をバウンスする` | クリック | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `→` | トラックの名前にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `←` | トラックの名前にフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘←` | トラックの名前にフォーカスを置いて押す | `track_move` |
| (ウィンドウ全体) | (キー) | `⌘→` | トラックの名前にフォーカスを置いて押す | `track_move` |
| (ウィンドウ全体) | (キー) | `⌘D` | トラックの名前にフォーカスを置いて押す | `track_duplicate` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | トラックの名前にフォーカスを置いて押し、Yes | `track_remove` |
| Workspace › Desk › DrivenBy › Board › SessionGrid › GridColumns › TrackColumns › TrackColumn › TrackHead › TrackFace | button | `<track> の名前を変える` | 左右にドラッグ | `track_move` |
| Workspace › Overlays › Shortcuts › Dialog › KeyFinder › SearchInput | textbox | `操作を、名前・キー・CLI で探す` | ⌘/ で開いて入力 | — (画面の中だけ) |
| Workspace › Overlays › Shortcuts › Dialog › KeyFinder | combobox | `キーの付き方で絞る` | ⌘/ で開いて選択 | — (画面の中だけ) |
| Workspace › Overlays › Shortcuts › Dialog › KeyCell | button | `「新規プロジェクト」のキーを替える (いま ⌘N)` | ⌘/ で開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › Shortcuts › Dialog | button | `閉じる (Esc)` | ⌘/ で開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › Shortcuts › Dialog › KeyPanel | button | `足す` | ショートカットの一覧で「保存」のキーを替え、ほかの操作のキーを押してクリック | — (画面の中だけ) |
| Workspace › Overlays › Shortcuts › Dialog › KeyPanel | button | `キーなしにする` | ショートカットの一覧で「保存」のキーを替え、ほかの操作のキーを押してクリック | `keys_set` |
| Workspace › Overlays › Shortcuts › Dialog › KeyPanel | button | `既定 (⌘S) に戻す` | ショートカットの一覧で「保存」のキーを替え、ほかの操作のキーを押してクリック | `keys_reset` |
| Workspace › Overlays › Shortcuts › Dialog › KeyPanel | button | `やめる` | ショートカットの一覧で「保存」のキーを替え、ほかの操作のキーを押してクリック | — (画面の中だけ) |
| Workspace › Overlays › Shortcuts › Dialog › KeyPanel › Refused | button | `「プロジェクトを開く」から外して、ここに付ける` | ショートカットの一覧で「保存」のキーを替え、ほかの操作のキーを押してクリック | `keys_set` |
| Workspace › Overlays › Shortcuts › Dialog › KeyResetAll | button | `すべて戻す` | ショートカットの一覧で、すべてを既定に戻すときクリック | `keys_reset` |
| Workspace › Overlays › Shortcuts › Dialog › KeyResetAll | button | `やめる` | ショートカットの一覧で、すべてを既定に戻すときクリック | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘W` | 保存していない変更が無いとき押す | `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存` | 保存していない変更があるとき ⌘W で開いてクリック | `save` `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存しない` | 保存していない変更があるとき ⌘W で開いてクリック | `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `キャンセル` | 保存していない変更があるとき ⌘W で開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存先を選んで保存` | まだ保存していないプロジェクトで ⌘W で開いてクリック | `save` `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存しない` | まだ保存していないプロジェクトで ⌘W で開いてクリック | `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `キャンセル` | まだ保存していないプロジェクトで ⌘W で開いてクリック | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘Q` | 保存していない変更が無いとき押す | `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存` | 保存していない変更があるとき ⌘Q で開いてクリック | `save` `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存しない` | 保存していない変更があるとき ⌘Q で開いてクリック | `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `キャンセル` | 保存していない変更があるとき ⌘Q で開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存先を選んで保存` | まだ保存していないプロジェクトで ⌘Q で開いてクリック | `save` `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `保存しない` | まだ保存していないプロジェクトで ⌘Q で開いてクリック | `quit` |
| Workspace › Overlays › CloseDialog › Ask › Dialog | button | `キャンセル` | まだ保存していないプロジェクトで ⌘Q で開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `別の場所に保存…` | 保存の競合でクリック | `save` |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `ディスクの版を開き直す` | 保存の競合でクリック | — (画面の中だけ) |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `この版を置き換える` | 保存の競合でクリック | `save` |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `キャンセル` | 保存の競合でクリック | — (画面の中だけ) |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `戻る` | 保存の競合で開き直すときクリック | — (画面の中だけ) |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `編集を捨てて開き直す` | 保存の競合で開き直すときクリック | `open` |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `別の場所に保存…` | ファイルがまた変わったときクリック | `save` |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `ディスクの版を開き直す` | ファイルがまた変わったときクリック | — (画面の中だけ) |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `この版を置き換える…` | ファイルがまた変わったときクリック | — (画面の中だけ) |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `キャンセル` | ファイルがまた変わったときクリック | — (画面の中だけ) |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `新しい版を置き換える` | 新しい版を置き換えるときクリック | `save` |
| Workspace › Overlays › ConflictDialog › Ask › Dialog | button | `戻る` | 新しい版を置き換えるときクリック | — (画面の中だけ) |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog › Entry | button | `night drive.aoto の作業を取り戻す` | 前の起動の作業が残っているときクリック | `recover` |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog › Entry | button | `night drive.aoto の作業を捨てる` | 前の起動の作業が残っているときクリック | — (画面の中だけ) |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog › Entry | button | `保存していなかったプロジェクト の作業を取り戻す` | 前の起動の作業が残っているときクリック | `recover` |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog › Entry | button | `保存していなかったプロジェクト の作業を捨てる` | 前の起動の作業が残っているときクリック | — (画面の中だけ) |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog › Entry | button | `読めない記録 の作業を捨てる` | 前の起動の作業が残っているときクリック | — (画面の中だけ) |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog | button | `あとで` | 前の起動の作業が残っているときクリック | — (画面の中だけ) |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog | button | `戻る` | 残った作業を捨てるときクリック | — (画面の中だけ) |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog | button | `捨てる` | 残った作業を捨てるときクリック | `recovery_discard` |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog | button | `戻る` | 残った作業とファイルが合わないときクリック | — (画面の中だけ) |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog | button | `それでも取り戻す` | 残った作業とファイルが合わないときクリック | `recover` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry | button | `<asset>.wav を探す` | 音声ファイルの一覧でクリック | `asset_locate` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry | button | `<asset>.wav を差し替える` | 音声ファイルの一覧でクリック | `asset_locate` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry › WhyButton | button | `<asset>.wav を外す` | 音声ファイルの一覧でクリック | `asset_remove` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets | button | `使われていないファイルを調べる` | 音声ファイルの一覧でクリック | `asset_unused` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog | button | `中身を確かめる` | 音声ファイルの一覧でクリック | `asset_verify` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog | button | `閉じる (Esc)` | 音声ファイルの一覧でクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry | button | `kick 909.wav を差し替える` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | `asset_locate` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry › WhyButton | button | `kick 909.wav を外す` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | `asset_remove` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry | button | `Break 174 bpm (resampled, long take).wav を差し替える` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | `asset_locate` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry › WhyButton | button | `Break 174 bpm (resampled, long take).wav を外す` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets | button | `使われていないファイルを調べる` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | `asset_unused` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets › Findings | button | `隔離する` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets › Findings › Quarantine | button | `2026-10-01 21:30、nothing used it、1 ファイル、750.0 KiB を戻す` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | `asset_restore` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog | button | `中身を確かめる` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | `asset_verify` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog | button | `閉じる (Esc)` | 音声ファイルの一覧で、使われていないファイルを調べてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry | button | `kick 909.wav を差し替える` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | `asset_locate` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry › WhyButton | button | `kick 909.wav を外す` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | `asset_remove` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry | button | `Break 174 bpm (resampled, long take).wav を差し替える` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | `asset_locate` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › AssetEntry › WhyButton | button | `Break 174 bpm (resampled, long take).wav を外す` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets | button | `使われていないファイルを調べる` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | `asset_unused` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets › Findings › PurgeConfirm | button | `隔離して、消す` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | `asset_purge` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets › Findings › PurgeConfirm | button | `やめる` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › AssetsDialog › Dialog › TidyAssets › Findings › Quarantine | button | `2026-10-01 21:30、nothing used it、1 ファイル、750.0 KiB を戻す` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | `asset_restore` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog | button | `中身を確かめる` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | `asset_verify` |
| Workspace › Overlays › Lists › AssetsDialog › Dialog | button | `閉じる (Esc)` | 音声ファイルの一覧で、使われていないファイルを調べ、期限の来た隔離があるのに隔離しようとしてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › Recover | button | `2026-12-24 22:30:00 · <track> › <scene> をスロットに入れる` | 録ったテイクの一覧でクリック | `take_recover` `take_list` |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › DiscardTake | button | `2026-12-24 22:30:00 · <track> › <scene> を捨てる` | 録ったテイクの一覧でクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › Recover | button | `2026-12-24 21:30:00 · <track> › <scene> をスロットに入れる` | 録ったテイクの一覧でクリック | `take_recover` `take_list` |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › DiscardTake | button | `2026-12-24 21:30:00 · <track> › <scene> を捨てる` | 録ったテイクの一覧でクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › DiscardTake | button | `00000000000000d0.4 を捨てる` | 録ったテイクの一覧でクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Dialog | button | `閉じる (Esc)` | 録ったテイクの一覧でクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry | button | `2026-12-24 21:30:00 · <track> › <scene> の周` | ループしながら録ったテイクの周を開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › Recover | button | `2026-12-24 21:30:00 · <track> › <scene> をスロットに入れる` | ループしながら録ったテイクの周を開いてクリック | `take_recover` `take_list` |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › DiscardTake | button | `2026-12-24 21:30:00 · <track> › <scene> を捨てる` | ループしながら録ったテイクの周を開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › Lap › Recover | button | `2026-12-24 21:30:00 · <track> › <scene> の 1 周め をスロットに入れる` | ループしながら録ったテイクの周を開いてクリック | `take_recover` `take_list` |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › Lap › Recover | button | `2026-12-24 21:30:00 · <track> › <scene> の 2 周め をスロットに入れる` | ループしながら録ったテイクの周を開いてクリック | `take_recover` `take_list` |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › Lap › Recover | button | `2026-12-24 21:30:00 · <track> › <scene> の 3 周め をスロットに入れる` | ループしながら録ったテイクの周を開いてクリック | `take_recover` `take_list` |
| Workspace › Overlays › Lists › TakesDialog › Dialog › Rows › TakeEntry › Lap › Recover | button | `2026-12-24 21:30:00 · <track> › <scene> の 4 周め をスロットに入れる` | ループしながら録ったテイクの周を開いてクリック | `take_recover` `take_list` |
| Workspace › Overlays › Lists › TakesDialog › Dialog | button | `閉じる (Esc)` | ループしながら録ったテイクの周を開いてクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Ask › Dialog | button | `戻る` | テイクを捨てるときクリック | — (画面の中だけ) |
| Workspace › Overlays › Lists › TakesDialog › Ask › Dialog | button | `捨てる` | テイクを捨てるときクリック | `take_discard` `take_list` |
| Workspace › Overlays › RecoveryDialog › Ask › Dialog | button | `閉じる` | 残った作業を取り戻したあとクリック | — (画面の中だけ) |
| Workspace › Footer › StatusBar | button | `未保存の作業 3 件` | 前の起動の作業が残っているときクリック | — (画面の中だけ) |
| Workspace › Footer › StatusBar | button | `使えない音声ファイル 1 件` | 使えない音声ファイルがあるときクリック | — (画面の中だけ) |
| Workspace › Footer › StatusBar › RunningJobs › JobProgress | button | `やめる` | 仕事が進んでいるときクリック | `job_cancel` |
| Workspace › Footer › StatusBar › RunningJobs › SavingMark | button | `やめる` | 保存が長びいているときクリック | `job_cancel` |
| Workspace › Footer › MadeBars › BehindBar › JobNews | button | `集める` | クリック | `asset_collect` |
| Workspace › Footer › MadeBars › BehindBar › JobNews | button | `写せなかった音声ファイルの知らせを片づける` | クリック | — (画面の中だけ) |
