# 機能地図

<!-- 生成物。手で書き換えない。scripts/update-visual.sh が、動いている画面 (apps/desktop/visual/featureMap.spec.ts) から作り直す。 -->

## 領域

| 領域 | コンポーネント |
| --- | --- |
| `header.bar` | Workspace › TopBar |
| `section.transport` | Workspace › Transport |
| `main.session` | Workspace › SessionGrid |
| `section.column` | Workspace › SessionGrid › TrackColumn |
| `section.column.scenes` | Workspace › SessionGrid › SceneColumn |
| `section.roll` | Workspace › PianoRoll › ClipEditor |
| `section.prefs` | Workspace › Preferences |
| `footer.status` | Workspace › StatusBar |

## 操作

| コンポーネント | 役割 | アクセシブルな名前 | 操作 | 送るもの (`Command` の type / ファイル操作) |
| --- | --- | --- | --- | --- |
| Workspace › TopBar | button | `テンポを下げる` | クリック | `tempo_set` |
| Workspace › TopBar | button | `テンポを上げる` | クリック | `tempo_set` |
| Workspace › TopBar › BarButton | button | `New` | クリック | `new` |
| Workspace › TopBar › BarButton | button | `Open` | クリック | `open` |
| Workspace › TopBar › BarButton | button | `Save` | クリック | `save` |
| Workspace › TopBar › BarButton | button | `Save As` | クリック | `save` |
| Workspace › TopBar › BarButton | button | `Undo` | クリック | `undo` |
| Workspace › TopBar › BarButton | button | `Redo` | クリック | `redo` |
| Workspace › TopBar › BarButton | button | `+ Track` | クリック | `track_add` |
| Workspace › TopBar › BarButton | button | `+ Scene` | クリック | `scene_add` |
| Workspace › Transport | button | `再生` | クリック | `transport_start` |
| Workspace › Transport | button | `停止` | クリック | `transport_stop` |
| Workspace › Transport | button | `拍子の分子を下げる` | クリック | `time_signature_set` |
| Workspace › Transport | button | `拍子の分子を上げる` | クリック | `time_signature_set` |
| Workspace › Transport › Choice | combobox | `拍子の分母` | 選択 | `time_signature_set` |
| Workspace › Transport | button | `ループ` | クリック | `loop_set_enabled` |
| Workspace › Transport › LoopRange | textbox | `ループの始まり` | 入力して Enter | `loop_set` |
| Workspace › Transport › LoopRange | textbox | `ループの終わり` | 入力して Enter | `loop_set` |
| Workspace › Transport | button | `メトロノーム` | クリック | `metronome_set_enabled` |
| Workspace › Transport › LaunchChoices › Choice | combobox | `起動が待つ境界` | 選択 | `launch_set_quantize` |
| Workspace › Transport › LaunchChoices › Choice | combobox | `シーンの空きスロット` | 選択 | `launch_set_empty_slots` |
| Workspace › SessionGrid › TrackColumn › TrackHead | button | `<track> の名前を変える` | ダブルクリックして入力、Enter | `track_rename` |
| Workspace › SessionGrid › TrackColumn › TrackHead | button | `<track> の名前を変える` | Enter か F2 を押して入力、Enter | `track_rename` |
| Workspace › SessionGrid › TrackColumn › TrackHead | button | `<track> の名前を変える` | ダブルクリックして入力、Escape | — (画面の中だけ) |
| Workspace › SessionGrid › TrackColumn › TrackHead | button | `<track> を消す` | クリックして Yes | `track_remove` |
| Workspace › SessionGrid › TrackColumn › TrackHead | button | `<track> を消す` | クリックして No | — (画面の中だけ) |
| Workspace › SessionGrid › TrackColumn | button | `<track> シーン1 <clip>` | クリック | `clip_launch` |
| Workspace › SessionGrid › TrackColumn | button | `<track> シーン2 空` | クリック | `track_stop` `track_stop_now` |
| Workspace › SessionGrid › TrackColumn | button | `<track> シーン2 空` | ダブルクリック | `clip_set` `track_stop` `track_stop_now` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › Choice | combobox | `<track> の音源` | 選択 | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › Stepper | button | `<track> のGainを下げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › Stepper | button | `<track> のGainを上げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › Stepper › Choice | combobox | `<track> の歪みの種類` | 選択 | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › Stepper | button | `<track> のDriveを下げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › Stepper | button | `<track> のDriveを上げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のビット数を下げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のビット数を上げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のクラッシャーのレートを下げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のクラッシャーのレートを上げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › FilterSteppers › Stepper › Choice | combobox | `<track> のフィルター` | 選択 | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のカットオフを下げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のカットオフを上げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のレゾナンスを下げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のレゾナンスを上げる` | クリック | `device_set_param` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> の音量を下げる` | クリック | `track_set_mix` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> の音量を上げる` | クリック | `track_set_mix` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> のパンを下げる` | クリック | `track_set_mix` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> のパンを上げる` | クリック | `track_set_mix` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › TrackMixer | button | `<track> のミュート` | クリック | `track_set_mute` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › TrackMixer | button | `<track> のソロ` | クリック | `track_set_solo` |
| Workspace › SessionGrid › TrackColumn › TrackStrip › TrackMixer | button | `<track> の録音の対象` | クリック | `track_set_arm` |
| Workspace › SessionGrid › SceneColumn | button | `<scene> 1` | クリック | `scene_launch` |
| Workspace › SessionGrid › SceneColumn | button | `<scene> 2` | クリック | `scene_launch` |
| Workspace › SessionGrid › SceneColumn › MasterStrip › Stepper | button | `マスターの音量を下げる` | クリック | `master_set_volume` |
| Workspace › SessionGrid › SceneColumn › MasterStrip › Stepper | button | `マスターの音量を上げる` | クリック | `master_set_volume` |
| Workspace › PianoRoll › ClipEditor › RollToolbar › Choice | combobox | `このクリップの起動が待つ境界` | 選択 | `clip_set_launch_quantize` |
| Workspace › PianoRoll › ClipEditor › RollToolbar › Choice | combobox | `鳴っているときの起動` | 選択 | `clip_set_launch_mode` |
| Workspace › PianoRoll › ClipEditor › RollToolbar | button | `表示を 1 オクターブ下げる` | クリック | — (画面の中だけ) |
| Workspace › PianoRoll › ClipEditor › RollToolbar | button | `表示を 1 オクターブ上げる` | クリック | — (画面の中だけ) |
| Workspace › PianoRoll › ClipEditor › RollToolbar | button | `長さ ÷2` | クリック | `clip_set_length` |
| Workspace › PianoRoll › ClipEditor › RollToolbar | button | `長さ ×2` | クリック | `clip_set_length` |
| Workspace › PianoRoll › ClipEditor › RollToolbar | button | `全消去` | クリック | `notes_clear` |
| Workspace › PianoRoll › ClipEditor › RollToolbar | button | `クリップ削除` | クリック | `clip_clear` |
| Workspace › PianoRoll › ClipEditor › NoteGrid | button | `<pitch> 1 拍目のノート。クリックで削除、ドラッグで移動` | クリック | `note_remove` |
| Workspace › PianoRoll › ClipEditor › NoteGrid | button | `<pitch> 1 拍目のノート。クリックで削除、ドラッグで移動` | ドラッグ | `note_move` |
| Workspace › PianoRoll › ClipEditor › NoteGrid | button | `<pitch> 1 拍目のノート。クリックで削除、ドラッグで移動` | 右端をドラッグ | `note_set_length` |
| Workspace › PianoRoll › ClipEditor › VelocityLane | slider | `<pitch> 1 拍目のノートの強さ` | 上下にドラッグ | `note_set_velocity` |
| Workspace › Preferences › Pick | combobox | `出力デバイス` | 選択 | `audio_set` |
| Workspace › Preferences | button | `既定についていく` | クリック | `audio_set` |
| Workspace › Preferences › Pick | combobox | `サンプルレート` | 選択 | `audio_set` |
| Workspace › Preferences › Pick | combobox | `バッファ` | 選択 | `audio_set` |
| Workspace › Preferences › Pick | combobox | `出力チャンネル` | 選択 | `audio_set` |
| Workspace › Preferences | button | `Restart` | クリック | `audio_restart` |
| Workspace › Preferences | button | `音声の設定を閉じる` | クリック | — (画面の中だけ) |
| Workspace › StatusBar | button | `ショートカットの一覧` | クリック | — (画面の中だけ) |
| Workspace › StatusBar | button | `音声の設定` | クリック | — (画面の中だけ) |
| Workspace › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | クリック | `note_add` |
| (ウィンドウ全体) | (キー) | `⌘N` | 押す | `new` |
| (ウィンドウ全体) | (キー) | `⌘O` | 押す | `open` |
| (ウィンドウ全体) | (キー) | `⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⇧⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⌘Z` | 押す | `undo` |
| (ウィンドウ全体) | (キー) | `⇧⌘Z` | 押す | `redo` |
| (ウィンドウ全体) | (キー) | `Space` | 押す | `transport_toggle` |
| (ウィンドウ全体) | (キー) | `⇧⌘M` | 空のスロットを選んで押す | `clip_set` |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | セッションにフォーカスを置いて押す | `clip_clear` |
| (ウィンドウ全体) | (キー) | `← / → / ↑ / ↓` | セッションにフォーカスを置いて押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌫ / ⌦` | ノートにフォーカスを置いて押す | `note_remove` |
| (ウィンドウ全体) | (キー) | `← / → / ↑ / ↓` | ノートにフォーカスを置いて押す | `note_move` |
| (ウィンドウ全体) | (キー) | `⌘,` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `⌘/` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `Esc` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `Enter` | 押す | — (画面の中だけ) |
| (ウィンドウ全体) | (キー) | `F2` | 押す | — (画面の中だけ) |
| Workspace › Overlays › Shortcuts › Dialog | button | `閉じる (Esc)` | ⌘/ で開いてクリック | — (画面の中だけ) |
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
| Workspace › Overlays › RecoveryDialog › Ask › Dialog | button | `閉じる` | 残った作業を取り戻したあとクリック | — (画面の中だけ) |
| Workspace › StatusBar | button | `未保存の作業 3 件` | 前の起動の作業が残っているときクリック | — (画面の中だけ) |
