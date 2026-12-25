# 機能地図

<!-- 生成物。手で書き換えない。scripts/update-visual.sh が、動いている画面 (apps/desktop/visual/featureMap.spec.ts) から作り直す。 -->

## 領域

| 領域 | コンポーネント |
| --- | --- |
| `header.bar` | Workspace › TopBar |
| `main.session` | Workspace |
| `section.column` | Workspace › TrackColumn |
| `section.column.scenes` | Workspace › SceneColumn |
| `section.roll` | Workspace › PianoRoll |
| `section.prefs` | Workspace › Preferences |
| `footer.status` | Workspace › StatusBar |

## 操作

| コンポーネント | 役割 | アクセシブルな名前 | 操作 | 送るもの (`Command` の type / ファイル操作) |
| --- | --- | --- | --- | --- |
| Workspace › TopBar | button | `テンポを下げる` | クリック | `tempo_set` |
| Workspace › TopBar | button | `テンポを上げる` | クリック | `tempo_set` |
| Workspace › TopBar | button | `New` | クリック | `new` |
| Workspace › TopBar | button | `Open` | クリック | `open` |
| Workspace › TopBar | button | `Save` | クリック | `save` |
| Workspace › TopBar | button | `Save As` | クリック | `save` |
| Workspace › TopBar | button | `Undo` | クリック | `undo` |
| Workspace › TopBar | button | `Redo` | クリック | `redo` |
| Workspace › TopBar | button | `+ Track` | クリック | `track_add` |
| Workspace › TopBar | button | `+ Scene` | クリック | `scene_add` |
| Workspace › TrackColumn › TrackHead | button | `<track> の名前を変える` | ダブルクリックして入力、Enter | `track_rename` |
| Workspace › TrackColumn › TrackHead | button | `<track> の名前を変える` | Enter か F2 を押して入力、Enter | `track_rename` |
| Workspace › TrackColumn › TrackHead | button | `<track> の名前を変える` | ダブルクリックして入力、Escape | — (画面の中だけ) |
| Workspace › TrackColumn › TrackHead | button | `<track> を消す` | クリックして Yes | `track_remove` |
| Workspace › TrackColumn › TrackHead | button | `<track> を消す` | クリックして No | — (画面の中だけ) |
| Workspace › TrackColumn | button | `<track> シーン1 <clip>` | クリック | `clip_launch` |
| Workspace › TrackColumn | button | `<track> シーン2 空` | クリック | `clip_set` `track_stop` |
| Workspace › TrackColumn › TrackStrip › Choice | combobox | `<track> の音源` | 選択 | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › Stepper | button | `<track> のGainを下げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › Stepper | button | `<track> のGainを上げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › Stepper › Choice | combobox | `<track> の歪みの種類` | 選択 | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › Stepper | button | `<track> のDriveを下げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › Stepper | button | `<track> のDriveを上げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のビット数を下げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のビット数を上げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のクラッシャーのレートを下げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のクラッシャーのレートを上げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › FilterSteppers › Stepper › Choice | combobox | `<track> のフィルター` | 選択 | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のカットオフを下げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のカットオフを上げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のレゾナンスを下げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のレゾナンスを上げる` | クリック | `device_set_param` |
| Workspace › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> の音量を下げる` | クリック | `track_set_mix` |
| Workspace › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> の音量を上げる` | クリック | `track_set_mix` |
| Workspace › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> のパンを下げる` | クリック | `track_set_mix` |
| Workspace › TrackColumn › TrackStrip › TrackMixer › Stepper | button | `<track> のパンを上げる` | クリック | `track_set_mix` |
| Workspace › TrackColumn › TrackStrip › TrackMixer | button | `<track> のミュート` | クリック | `track_set_mute` |
| Workspace › TrackColumn › TrackStrip › TrackMixer | button | `<track> のソロ` | クリック | `track_set_solo` |
| Workspace › TrackColumn › TrackStrip › TrackMixer | button | `<track> の録音の対象` | クリック | `track_set_arm` |
| Workspace › SceneColumn | button | `<scene> 1` | クリック | `scene_launch` |
| Workspace › SceneColumn | button | `<scene> 2` | クリック | `scene_launch` |
| Workspace › SceneColumn › MasterStrip › Stepper | button | `マスターの音量を下げる` | クリック | `master_set_volume` |
| Workspace › SceneColumn › MasterStrip › Stepper | button | `マスターの音量を上げる` | クリック | `master_set_volume` |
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
| Workspace › Preferences | button | `Restart` | クリック | `audio_restart` |
| Workspace › Preferences | button | `音声の設定を閉じる` | クリック | — (画面の中だけ) |
| Workspace › StatusBar | button | `音声の設定` | クリック | — (画面の中だけ) |
| Workspace › PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | クリック | `note_add` |
| (ウィンドウ全体) | (キー) | `⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⇧⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⌘O` | 押す | `open` |
