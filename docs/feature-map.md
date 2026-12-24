# 機能地図

<!-- 生成物。手で書き換えない。scripts/update-visual.sh が、動いている画面 (apps/desktop/visual/featureMap.spec.ts) から作り直す。 -->

## 領域

| 領域 | コンポーネント |
| --- | --- |
| `header.bar` | TopBar |
| `main.session` | App |
| `section.column` | TrackColumn |
| `section.column.scenes` | SceneColumn |
| `section.roll` | PianoRoll |
| `footer.status` | StatusBar |

## 操作

| コンポーネント | 役割 | アクセシブルな名前 | 操作 | 送るもの (`Command` の type / ファイル操作) |
| --- | --- | --- | --- | --- |
| TopBar | button | `テンポを下げる` | クリック | `tempo_set` |
| TopBar | button | `テンポを上げる` | クリック | `tempo_set` |
| TopBar | button | `New` | クリック | `new` |
| TopBar | button | `Open` | クリック | `open` |
| TopBar | button | `Save` | クリック | `save` |
| TopBar | button | `Save As` | クリック | `save` |
| TopBar | button | `Undo` | クリック | `undo` |
| TopBar | button | `Redo` | クリック | `redo` |
| TopBar | button | `+ Track` | クリック | `track_add` |
| TopBar | button | `+ Scene` | クリック | `scene_add` |
| TrackColumn › TrackHead | button | `<track> の名前を変える` | ダブルクリックして入力、Enter | `track_rename` |
| TrackColumn › TrackHead | button | `<track> の名前を変える` | Enter か F2 を押して入力、Enter | `track_rename` |
| TrackColumn › TrackHead | button | `<track> の名前を変える` | ダブルクリックして入力、Escape | — (画面の中だけ) |
| TrackColumn › TrackHead | button | `<track> を消す` | クリックして Yes | `track_remove` |
| TrackColumn › TrackHead | button | `<track> を消す` | クリックして No | — (画面の中だけ) |
| TrackColumn | button | `<track> シーン1 <clip>` | クリック | `clip_launch` |
| TrackColumn | button | `<track> シーン2 空` | クリック | `clip_set` `track_stop` |
| TrackColumn › TrackStrip › Choice | combobox | `<track> の音源` | 選択 | `device_set_param` |
| TrackColumn › TrackStrip › Stepper | button | `<track> のGainを下げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › Stepper | button | `<track> のGainを上げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › Stepper › Choice | combobox | `<track> の歪みの種類` | 選択 | `device_set_param` |
| TrackColumn › TrackStrip › Stepper | button | `<track> のDriveを下げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › Stepper | button | `<track> のDriveを上げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のビット数を下げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のビット数を上げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のクラッシャーのレートを下げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › CrushSteppers › Stepper | button | `<track> のクラッシャーのレートを上げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › FilterSteppers › Stepper › Choice | combobox | `<track> のフィルター` | 選択 | `device_set_param` |
| TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のカットオフを下げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のカットオフを上げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のレゾナンスを下げる` | クリック | `device_set_param` |
| TrackColumn › TrackStrip › FilterSteppers › Stepper | button | `<track> のレゾナンスを上げる` | クリック | `device_set_param` |
| SceneColumn | button | `<scene> 1` | クリック | `scene_launch` |
| SceneColumn | button | `<scene> 2` | クリック | `scene_launch` |
| PianoRoll › ClipEditor › RollToolbar | button | `表示を 1 オクターブ下げる` | クリック | — (画面の中だけ) |
| PianoRoll › ClipEditor › RollToolbar | button | `表示を 1 オクターブ上げる` | クリック | — (画面の中だけ) |
| PianoRoll › ClipEditor › RollToolbar | button | `長さ ÷2` | クリック | `clip_set_length` |
| PianoRoll › ClipEditor › RollToolbar | button | `長さ ×2` | クリック | `clip_set_length` |
| PianoRoll › ClipEditor › RollToolbar | button | `全消去` | クリック | `notes_clear` |
| PianoRoll › ClipEditor › RollToolbar | button | `クリップ削除` | クリック | `clip_clear` |
| PianoRoll › ClipEditor › NoteGrid | button | `<pitch> 1 拍目のノート。クリックで削除、ドラッグで移動` | クリック | `note_remove` |
| PianoRoll › ClipEditor › NoteGrid | button | `<pitch> 1 拍目のノート。クリックで削除、ドラッグで移動` | ドラッグ | `note_move` |
| PianoRoll › ClipEditor › NoteGrid | button | `<pitch> 1 拍目のノート。クリックで削除、ドラッグで移動` | 右端をドラッグ | `note_set_length` |
| PianoRoll › ClipEditor › VelocityLane | slider | `<pitch> 1 拍目のノートの強さ` | 上下にドラッグ | `note_set_velocity` |
| PianoRoll › ClipEditor › NoteGrid | (マス目) | `ノートのグリッドの空いたマス` | クリック | `note_add` |
| (ウィンドウ全体) | (キー) | `⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⇧⌘S` | 押す | `save` |
| (ウィンドウ全体) | (キー) | `⌘O` | 押す | `open` |
