# ショートカット

<!-- 生成物。手で書き換えない。apps/desktop/src/logic/keymap.ts の表を変えて、apps/desktop で `npx vitest run src/test/shortcutsDoc.test.ts -u` を実行すると、作り直される。 -->

画面の操作と、そのキー。キーの無い操作は、キーボードでの行き方を書いてある。どの操作も、右の CLI で同じことができる
(`—` は、画面の中だけで終わる操作)。アプリの中では、下の帯の `Keys` か ⌘/ で同じ一覧が出る。

- 入力欄・選択欄にフォーカスがあるあいだ、文字のキー・Space・Delete・矢印・⌘Z は、その欄のもの (ショートカットにならない)。
- キーは、キーボードの場所ではなく、文字で決まります。JIS と US で場所の違う記号も、刻印の文字を押せば効きます。
- 日本語入力などの変換中のキーは、ショートカットにならない。
- ボタンにフォーカスがあるあいだ、Space と Enter は、そのボタンを押す。ノートの上の Space は、再生と停止 (選ぶのは Enter)。
- 曲の画面の下の欄は、クリップか、曲の時間の線の、どちらか 1 つのもの。A で線が開き、もう 1 度 A か、配置で Enter かダブルクリックで、クリップに戻る。
- ダイアログが出ているあいだは、ダイアログのキー (Tab、Esc、Enter) だけが効く。

| 操作 | キー | 効く場所 / キーボードでの行き方 | 同じ操作の CLI |
| --- | --- | --- | --- |
| 新規プロジェクト | ⌘N | どこでも | `aoto --live new` |
| プロジェクトを開く | ⌘O | どこでも | `aoto --live open <PATH>` |
| 保存 | ⌘S | どこでも | `aoto --live save` |
| 別名で保存 | ⇧⌘S | どこでも | `aoto --live save <PATH>` |
| 窓を閉じる (アプリを終える) | ⌘W / ⌘Q | どこでも | `aoto --live quit [--discard]` |
| 取り消す | ⌘Z | どこでも | `aoto --live undo` |
| やり直す | ⇧⌘Z | どこでも | `aoto --live redo` |
| 再生する・止める | Space | どこでも | `aoto --live transport-toggle` |
| 選んだ空のスロットにクリップを作る (何も鳴っていないトラックでは、ダブルクリックでも) | ⇧⌘M | セッション | `aoto --live clip-set` |
| 選んだスロットのクリップを消す | ⌫ / ⌦ | セッション | `aoto --live clip-clear` |
| 選んだクリップを切り取る (貼り付けるまで、もとのスロットに残る。Esc でやめる) | ⌘X | セッション | — |
| 選んだクリップをコピーする | ⌘C | セッション | — |
| 切り取った・コピーしたクリップを、選んだ空のスロットに置く | ⌘V | セッション | `aoto --live clip-move / aoto --live clip-copy` |
| 選んだクリップを、下の最初の空のスロットへ複製する | ⌘D | セッション | `aoto --live clip-duplicate` |
| 選んだクリップを、曲の終わりに置く | ⇧⌘D | セッション | `aoto --live arrange-add` |
| 左のスロットを選ぶ | ← | セッション | — |
| 右のスロットを選ぶ | → | セッション | — |
| 上のスロットを選ぶ | ↑ | セッション | — |
| 下のスロットを選ぶ | ↓ | セッション | — |
| 右のトラックの見出しへ移る | → | トラックの見出し | — |
| 左のトラックの見出しへ移る | ← | トラックの見出し | — |
| トラックを 1 つ左へ動かす。グループは、中身ごと (ポインターなら、名前をドラッグ) | ⌘← | トラックの見出し | `aoto --live track-move` |
| トラックを 1 つ右へ動かす。グループは、中身ごと (ポインターなら、名前をドラッグ) | ⌘→ | トラックの見出し | `aoto --live track-move` |
| トラックを、中身ごとすぐ右に複製する (曲を鳴らしていれば、写しも鳴る) | ⌘D | トラックの見出し | `aoto --live track-duplicate` |
| トラックを消す (確かめてから) | ⌫ / ⌦ | トラックの見出し | `aoto --live track-remove` |
| 下のシーンへ移る | ↓ | シーンの行 | — |
| 上のシーンへ移る | ↑ | シーンの行 | — |
| シーンを、クリップごと 1 つ上へ動かす (ポインターなら、番号をドラッグ) | ⌘↑ | シーンの行 | `aoto --live scene-move` |
| シーンを、クリップごと 1 つ下へ動かす (ポインターなら、番号をドラッグ) | ⌘↓ | シーンの行 | `aoto --live scene-move` |
| シーンを、クリップごとすぐ下に複製する | ⌘D | シーンの行 | `aoto --live scene-duplicate` |
| すぐ下に、空のシーンを挿す | ⇧⌘M | シーンの行 | `aoto --live scene-insert` |
| シーンを、クリップごと消す (確かめてから) | ⌫ / ⌦ | シーンの行 | `aoto --live scene-remove` |
| セッションの画面を開く | ⌘1 | どこでも | — |
| 曲の画面を開く | ⌘2 | どこでも | — |
| 曲を拡大する (曲の上でピンチか、⌘ を押してホイール) | ⇧+ / + / = | 曲・曲の線の欄 | — |
| 曲を縮小する | - | 曲・曲の線の欄 | — |
| 曲の全体を見せる | 0 | 曲・曲の線の欄 | — |
| 曲の見ているところを、見えている幅の半分だけ前へ動かす | PageUp | 曲・曲の線の欄 | — |
| 曲の見ているところを、見えている幅の半分だけ先へ動かす | PageDown | 曲・曲の線の欄 | — |
| 前の配置を選ぶ (Enter で中身の欄へ、Escape でやめる) | ← | 曲 | — |
| 次の配置を選ぶ | → | 曲 | — |
| 上のトラックの配置を選ぶ | ↑ | 曲 | — |
| 下のトラックの配置を選ぶ | ↓ | 曲 | — |
| 再生位置を、前の目盛りの線へ移す | , | 曲 | `aoto --live transport-seek` |
| 再生位置を、次の目盛りの線へ移す | . | 曲 | `aoto --live transport-seek` |
| 曲の時間の線の欄を、クリップの欄と入れ替えて開く・閉じる (配置で Enter かダブルクリックなら、クリップの欄に戻る。線の欄で Escape なら、開いたまま曲へ。エンベロープの欄からは、曲の画面で) | A | 曲・曲の線の欄・エンベロープの欄 | — |
| ループの範囲と同じ長さの時間を、その頭に入れる (すべてのトラックの、後ろの配置と線が動く) | ⌘I | 曲 | `aoto --live arrange-insert-time` |
| ループの範囲を曲から抜いて、すべてのトラックの後ろを詰める (消すものがあれば、見せるだけ。もう 1 度押すと決まる) | ⇧⌘⌫ / ⇧⌘⌦ | 曲 | `aoto --live arrange-delete-time` |
| 境界を待たずに、曲に戻す | ⌥Enter | 曲 | `aoto --live arrange-return` |
| 曲の配置をすべて選ぶ (見えていないトラックのものも。ポインターなら、⇧ か ⌘ を押しながら押して足す・外す、空いたところから囲む) | ⌘A | 曲 | — |
| 選んだ配置を、曲から消す (1 つなら、選択は次の配置へ。いくつもなら、全部) | ⌫ / ⌦ | 曲 | `aoto --live arrange-remove / aoto --live placements-remove` |
| 選んだ配置を (いくつもなら、まとめて) すぐ後ろに複製して、そちらを選ぶ (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⌘D | 曲 | `aoto --live arrange-duplicate / aoto --live placements-copy` |
| 選んだ配置を、再生位置で分ける | ⌘E | 曲 | `aoto --live arrange-split` |
| 選んだ配置を (いくつもなら、まとめて)、前の線へ動かす (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⌥← | 曲 | `aoto --live arrange-move / aoto --live placements-move` |
| 選んだ配置を (いくつもなら、まとめて)、次の線へ動かす (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⌥→ | 曲 | `aoto --live arrange-move / aoto --live placements-move` |
| 選んだ配置を (いくつもなら、まとめて)、上のトラックへ動かす (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⌥↑ | 曲 | `aoto --live arrange-move / aoto --live placements-move` |
| 選んだ配置を (いくつもなら、まとめて)、下のトラックへ動かす (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⌥↓ | 曲 | `aoto --live arrange-move / aoto --live placements-move` |
| 選んだ配置の終わりを、前の線へ (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⌥⇧← | 曲 | `aoto --live arrange-trim` |
| 選んだ配置の終わりを、次の線へ (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⌥⇧→ | 曲 | `aoto --live arrange-trim` |
| 選んだ配置の始まりを、前の線へ (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⇧⌘← | 曲 | `aoto --live arrange-trim` |
| 選んだ配置の始まりを、次の線へ (切るものがあれば、見せるだけ。もう 1 度押すと決まる) | ⇧⌘→ | 曲 | `aoto --live arrange-trim` |
| 選んだ音の配置の、入りのフェードが終わるところを、前の線へ (フェードは、配置の全体に 1 度だけ) | ⌥⌘← | 曲 | `aoto --live arrange-fade` |
| 選んだ音の配置の、入りのフェードが終わるところを、次の線へ (フェードは、配置の全体に 1 度だけ) | ⌥⌘→ | 曲 | `aoto --live arrange-fade` |
| 選んだ音の配置の、終わりのフェードが始まるところを、前の線へ | ⌥⇧⌘← | 曲 | `aoto --live arrange-fade` |
| 選んだ音の配置の、終わりのフェードが始まるところを、次の線へ | ⌥⇧⌘→ | 曲 | `aoto --live arrange-fade` |
| 選んだノートを消す (選んでいないノートにフォーカスがあれば、それ) | ⌫ / ⌦ | ピアノロール・強さの欄 | `aoto --live note-remove / aoto --live notes-remove` |
| 選んだノートを、16 分音符だけ前へ動かす | ← | ピアノロール | `aoto --live note-move / aoto --live notes-move` |
| 選んだノートを、16 分音符だけうしろへ動かす | → | ピアノロール | `aoto --live note-move / aoto --live notes-move` |
| 選んだノートを、半音上げる | ↑ | ピアノロール | `aoto --live note-move / aoto --live notes-move` |
| 選んだノートを、半音下げる | ↓ | ピアノロール | `aoto --live note-move / aoto --live notes-move` |
| 選んだノートを、1 オクターブ上げる | ⇧↑ | ピアノロール | `aoto --live note-move / aoto --live notes-move` |
| 選んだノートを、1 オクターブ下げる | ⇧↓ | ピアノロール | `aoto --live note-move / aoto --live notes-move` |
| 選んだノートを、1 だけ強くする | ↑ | 強さの欄 | `aoto --live note-set-velocity / aoto --live notes-velocity` |
| 選んだノートを、1 だけ弱くする | ↓ | 強さの欄 | `aoto --live note-set-velocity / aoto --live notes-velocity` |
| 選んだノートを、10 だけ強くする | ⇧↑ | 強さの欄 | `aoto --live note-set-velocity / aoto --live notes-velocity` |
| 選んだノートを、10 だけ弱くする | ⇧↓ | 強さの欄 | `aoto --live note-set-velocity / aoto --live notes-velocity` |
| 選んだノートを切り取る | ⌘X | ピアノロール・強さの欄 | `aoto --live note-remove / aoto --live notes-remove` |
| 選んだノートをコピーする | ⌘C | ピアノロール・強さの欄 | — |
| コピーしたノートを貼る (同じクリップなら、そのすぐ後ろ。別のクリップなら、同じ拍) | ⌘V | ピアノロール・強さの欄 | `aoto --live notes-add` |
| 選んだノートを、すぐ後ろに複製する | ⌘D | ピアノロール・強さの欄 | `aoto --live notes-copy` |
| 選んだノートを格子にそろえる (格子と量は、ピアノロールの Quant… で選んだもの) | ⌘U | ピアノロール・強さの欄 | `aoto --live notes-quantize` |
| 選んだノートの時間を 2 倍にする (いちばん前の始まりは動かない) | ] | ピアノロール・強さの欄 | `aoto --live notes-transform` |
| 選んだノートの時間を半分にする (いちばん前の始まりは動かない) | [ | ピアノロール・強さの欄 | `aoto --live notes-transform` |
| 選んだノートの前後を逆にする (いちばん前から、いちばん後ろまでの中で) | R | ピアノロール・強さの欄 | `aoto --live notes-transform` |
| 選んだノートを上下に返す (いちばん高い音と低い音のあいだで) | I | ピアノロール・強さの欄 | `aoto --live notes-transform` |
| クリップのノートをすべて選ぶ | ⌘A | ピアノロール・強さの欄 | — |
| 選んだ点を、16 分音符だけ前へ動かす | ← | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点を、16 分音符だけうしろへ動かす | → | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点を、つまみの 1 刻みだけ上げる | ↑ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点を、つまみの 1 刻みだけ下げる | ↓ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点を、細かく (1/100 拍) 前へ動かす | ⇧← | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点を、細かく (1/100 拍) うしろへ動かす | ⇧→ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点を、細かく上げる | ⇧↑ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点を、細かく下げる | ⇧↓ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-move-point / aoto --live envelope-set` |
| 選んだ点から次の点までの線を、上へ 5 % 曲げる | ⌥↑ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-set-point / aoto --live envelope-set` |
| 選んだ点から次の点までの線を、下へ 5 % 曲げる | ⌥↓ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-set-point / aoto --live envelope-set` |
| 選んだ点から次の点までの線を、細かく (1 %) 上へ曲げる | ⌥⇧↑ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-set-point / aoto --live envelope-set` |
| 選んだ点から次の点までの線を、細かく (1 %) 下へ曲げる | ⌥⇧↓ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-set-point / aoto --live envelope-set` |
| 選んだ点を消す | ⌫ / ⌦ | エンベロープの欄・曲の線の欄 | `aoto --live envelope-remove-point / aoto --live envelope-set / aoto --live envelope-clear` |
| 次の点を選ぶ | ⌘→ | エンベロープの欄・曲の線の欄 | — |
| 前の点を選ぶ | ⌘← | エンベロープの欄・曲の線の欄 | — |
| 次の点までを選ぶ | ⇧⌘→ | エンベロープの欄・曲の線の欄 | — |
| 前の点までを選ぶ | ⇧⌘← | エンベロープの欄・曲の線の欄 | — |
| 点をすべて選ぶ | ⌘A | エンベロープの欄・曲の線の欄 | — |
| オーディオクリップの波形を拡大する (波形の上でピンチか、⌘ を押してホイール) | ⇧+ / + / = | オーディオクリップの欄・ワープのマーカーの帯・切れ目の帯 | — |
| オーディオクリップの波形を縮小する | - | オーディオクリップの欄・ワープのマーカーの帯・切れ目の帯 | — |
| オーディオクリップの波形を、全体が見えるように戻す | 0 | オーディオクリップの欄・ワープのマーカーの帯・切れ目の帯 | — |
| 選んだワープのマーカーを、音の中で、10 ms 前へ動かす (拍は変わらない) | ← | ワープのマーカーの帯 | `aoto --live warp-marker-move` |
| 選んだワープのマーカーを、音の中で、10 ms うしろへ動かす (拍は変わらない) | → | ワープのマーカーの帯 | `aoto --live warp-marker-move` |
| 選んだワープのマーカーを、音の中で、細かく (1 ms) 前へ動かす | ⇧← | ワープのマーカーの帯 | `aoto --live warp-marker-move` |
| 選んだワープのマーカーを、音の中で、細かく (1 ms) うしろへ動かす | ⇧→ | ワープのマーカーの帯 | `aoto --live warp-marker-move` |
| 選んだワープのマーカーを、前の打音の頭へ動かす | ⌥← | ワープのマーカーの帯 | `aoto --live warp-marker-move` |
| 選んだワープのマーカーを、次の打音の頭へ動かす | ⌥→ | ワープのマーカーの帯 | `aoto --live warp-marker-move` |
| 選んだワープのマーカーを消す | ⌫ / ⌦ | ワープのマーカーの帯 | `aoto --live warp-marker-remove` |
| 次のワープのマーカーを選ぶ | ⌘→ | ワープのマーカーの帯 | — |
| 前のワープのマーカーを選ぶ | ⌘← | ワープのマーカーの帯 | — |
| 選んだ切れ目を、10 ms 前へ動かす | ← | 切れ目の帯 | — |
| 選んだ切れ目を、10 ms うしろへ動かす | → | 切れ目の帯 | — |
| 選んだ切れ目を、細かく (1 ms) 前へ動かす | ⇧← | 切れ目の帯 | — |
| 選んだ切れ目を、細かく (1 ms) うしろへ動かす | ⇧→ | 切れ目の帯 | — |
| 選んだ切れ目を、前の打音の頭へ動かす | ⌥← | 切れ目の帯 | — |
| 選んだ切れ目を、次の打音の頭へ動かす | ⌥→ | 切れ目の帯 | — |
| 次の切れ目を選ぶ | ⌘→ | 切れ目の帯 | — |
| 前の切れ目を選ぶ | ⌘← | 切れ目の帯 | — |
| 選んだ切れ目を消す | ⌫ / ⌦ | 切れ目の帯 | — |
| 音から切る範囲の端を、音の長さの 1/100 だけ前へ動かす | ← | 音から切る範囲の端 | — |
| 音から切る範囲の端を、音の長さの 1/100 だけうしろへ動かす | → | 音から切る範囲の端 | — |
| 音から切る範囲の端を、細かく (1/1000) 前へ動かす | ⇧← | 音から切る範囲の端 | — |
| 音から切る範囲の端を、細かく (1/1000) うしろへ動かす | ⇧→ | 音から切る範囲の端 | — |
| LFO の量か始まりを 5 % 増やす | → / ↑ | LFO のつまみ | `aoto --live lfo-set-depth / aoto --live lfo-set-phase` |
| LFO の量か始まりを 5 % 減らす | ← / ↓ | LFO のつまみ | `aoto --live lfo-set-depth / aoto --live lfo-set-phase` |
| LFO の量か始まりを 1 % 増やす | ⇧→ / ⇧↑ | LFO のつまみ | `aoto --live lfo-set-depth / aoto --live lfo-set-phase` |
| LFO の量か始まりを 1 % 減らす | ⇧← / ⇧↓ | LFO のつまみ | `aoto --live lfo-set-depth / aoto --live lfo-set-phase` |
| フォーカスのある LFO の先を外す | ⌫ / ⌦ | LFO のつまみ | `aoto --live lfo-clear-target` |
| 次の音を選ぶ (探す欄からは、はじめの音へ移る) | ↓ | 見つけた音 | — |
| 前の音を選ぶ | ↑ | 見つけた音 | — |
| 1 ページ先の音を選ぶ | PageDown | 見つけた音 | — |
| 1 ページ前の音を選ぶ | PageUp | 見つけた音 | — |
| 選んだ音を、取り込まずに鳴らす (鳴っているあいだは、頭から) | → | 見つけた音 | `aoto --live sound-play <PATH> --seen <SEEN> [--over]` |
| 鳴らしている音を止める | ← | 見つけた音 | `aoto --live sound-stop` |
| 右のパッドを選ぶ | → | ドラムのパッド | — |
| 左のパッドを選ぶ | ← | ドラムのパッド | — |
| 上のパッドを選ぶ | ↑ | ドラムのパッド | — |
| 下のパッドを選ぶ | ↓ | ドラムのパッド | — |
| 高いほうの 16 個を見せる | PageUp | ドラムのパッド | — |
| 低いほうの 16 個を見せる | PageDown | ドラムのパッド | — |
| 選んだパッドを消す | ⌫ / ⌦ | ドラムのパッド | `aoto --live pad-remove` |
| フォーカスのあるつまみを 1 刻み下げる (EQ のハンドルでは、周波数) | ← | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを 1 刻み上げる (EQ のハンドルでは、周波数) | → | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを 1 刻み上げる (EQ のハンドルでは、ゲイン) | ↑ | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを 1 刻み下げる (EQ のハンドルでは、ゲイン) | ↓ | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを細かく下げる (EQ のハンドルでは、周波数) | ⇧← | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを細かく上げる (EQ のハンドルでは、周波数) | ⇧→ | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを細かく上げる (EQ のハンドルでは、ゲイン) | ⇧↑ | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを細かく下げる (EQ のハンドルでは、ゲイン) | ⇧↓ | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるつまみを既定値に戻す | ⌫ / ⌦ | デバイスチェーン・オーディオクリップの欄 | `aoto --live device-set-param / aoto --live send-set / aoto --live rack-chain-set-gain / aoto --live macro-set / aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| フォーカスのあるデバイスか、見出しにフォーカスのあるラックを、1 つ前へ動かす | ⌘↑ | デバイスチェーン | `aoto --live device-move / aoto --live rack-move` |
| フォーカスのあるデバイスか、見出しにフォーカスのあるラックを、1 つうしろへ動かす | ⌘↓ | デバイスチェーン | `aoto --live device-move / aoto --live rack-move` |
| フォーカスのあるデバイスに、ラックの境を前へ 1 つ越えさせる (入れる・移す・出す) | ⇧⌘↑ | デバイスチェーン | `aoto --live device-move` |
| フォーカスのあるデバイスに、ラックの境をうしろへ 1 つ越えさせる (入れる・移す・出す) | ⇧⌘↓ | デバイスチェーン | `aoto --live device-move` |
| 音声の設定を開く・閉じる | ⌘, | どこでも | — |
| ショートカットの一覧を開く (Esc で閉じる) | ⌘/ | どこでも | — |
| 音を書き出すダイアログを開く (Esc で閉じる) | ⇧⌘E | どこでも | — |
| やめる (ドラッグ、確認、名前の入力)。開いている欄・ダイアログを閉じる | Esc | どこでも・ダイアログ | — |
| 名前や値の入力を確定する。トラック名・つまみの上では、書き換えを始める。見つけた音の上では、選んだ空のスロットに置く。パッドと、切れ目の帯の上では、鳴らす | Enter | どこでも・ダイアログ | — |
| トラック名の上で名前を、つまみの上で値を書き換える | F2 | どこでも | — |
| ダイアログの次のボタンか欄へ | Tab | ダイアログ | — |
| ダイアログの前のボタンか欄へ | ⇧Tab | ダイアログ | — |
| シーンの名前を変える | — | シーンの番号へ Tab で移り、Enter か F2 | `aoto --live scene-rename` |
| 行のフォローアクションの欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: シーンの行 | — |
| 起動した行が決めた長さだけ鳴ったあとにすること (行のフォローアクション) を選ぶ | — | シーンの行の「»」を開き、選択欄へ Tab で移り、矢印で選ぶ | `aoto --live scene-set-follow / aoto --live scene-clear-follow` |
| 行のフォローアクション A になる割合を変える | — | シーンの行の「»」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live scene-set-follow` |
| 行のフォローアクションの間隔を変える | — | シーンの行の「»」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live scene-set-follow` |
| 曲の画面で、再生位置のところへ動く | — | Tab でボタンへ移り、Enter か Space。キーを付けると: 曲 | — |
| 曲の全体の帯で、見ているところを動かす (枠を横へ引くと動き、下へ引くと拡大、上へ引くと縮小。枠の端を引くと、その端だけ。枠の外を押すと、そこへ) | — | 曲の画面で PageUp と PageDown、⇧+ / + / = と - | — |
| 再生位置を移す (曲の目盛りを押す。⌘ を押していれば、いちばん近い拍へ) | — | 曲の画面で , か . (前・次の線) | `aoto --live transport-seek` |
| ループの範囲を決める (曲の目盛りか、範囲の端をドラッグ。入・切は LOOP) | — | トランスポートの、ループの範囲の欄に打つ | `aoto --live loop-set` |
| 再生位置の小節から、拍子を変える (最初の小節なら、2 小節めから)。置いた変化は、下の欄で直す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: 曲 | `aoto --live signature-change-set` |
| 目盛りの上の拍子の変化を、下の欄に開く。ドラッグで移す (⌘ で拍に合わせる) | — | Tab でボタンへ移り、Enter か Space。移すのは、欄の「位置」に打つ | `aoto --live signature-change-move` |
| 途中の拍子の分子を 1 上げる | — | 目盛りの上の拍子の変化を開き、Tab でボタンへ移り、Enter か Space | `aoto --live signature-change-set` |
| 途中の拍子の分子を 1 下げる | — | 目盛りの上の拍子の変化を開き、Tab でボタンへ移り、Enter か Space | `aoto --live signature-change-set` |
| 拍子の変化を消す | — | 目盛りの上の拍子の変化を開き、Tab でボタンへ移り、Enter か Space | `aoto --live signature-change-remove` |
| 拍子の変化の欄を閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| 再生位置の小節から、テンポを変える (最初の小節なら、2 小節めから)。置いた変化は、下の欄で直す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: 曲 | `aoto --live tempo-change-set` |
| 目盛りの上のテンポの変化を、下の欄に開く。ドラッグで移す (⌘ で拍に合わせる) | — | Tab でボタンへ移り、Enter か Space。移すのは、欄の「位置」に打つ | `aoto --live tempo-change-move` |
| 途中のテンポを 1 BPM 上げる | — | 目盛りの上のテンポの変化を開き、Tab でボタンへ移り、Enter か Space | `aoto --live tempo-change-set` |
| 途中のテンポを 1 BPM 下げる | — | 目盛りの上のテンポの変化を開き、Tab でボタンへ移り、Enter か Space | `aoto --live tempo-change-set` |
| テンポの変化を消す | — | 目盛りの上のテンポの変化を開き、Tab でボタンへ移り、Enter か Space | `aoto --live tempo-change-remove` |
| テンポの変化の欄を閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| トラックを曲に戻す (⌥ を押しながらなら、境界を待たない) | — | Tab でボタンへ移り、Enter か Space | `aoto --live arrange-return` |
| すべてのトラックを曲に戻す (⌥ を押しながらなら、境界を待たない) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: 曲 | `aoto --live arrange-return` |
| シーンを、曲の終わりに置く | — | Tab でボタンへ移り、Enter か Space。キーを付けると: シーンの行 | `aoto --live arrange-scene` |
| 開いている曲の配置で、中身の何拍めから鳴らすかを決める | — | Tab で欄へ移って打つ | `aoto --live arrange-offset` |
| 曲の音の配置の、両端のフェードの長さを決める (配置の上の角を引く。⌘ で拍に合わせる。下の欄に打ってもよい) | — | 配置を選んで、⌥⌘← と ⌥⌘→ (終わりは ⌥⇧⌘← と ⌥⇧⌘→)。Tab で欄へ移って打ってもよい | `aoto --live arrange-fade` |
| 曲に置いたものを、ドラッグで動かす (⌥ なら写す。いくつも選んでいれば、その全部)。端なら、縮める・延ばす (⌘ で拍に合わせる。切られるところは、離す前に斜線で見える) | — | 配置を選んで、⌥← ⌥→ ⌥↑ ⌥↓ (始まりは ⇧⌘← と ⇧⌘→、終わりは ⌥⇧← と ⌥⇧→)。写すのは ⌘D | `aoto --live arrange-move / aoto --live arrange-trim / aoto --live placements-move / aoto --live placements-copy` |
| サンプラーの音を選ぶ | — | デバイスチェーンでサンプラーの「音を選ぶ…」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live track-set-sample` |
| サンプラーの音を外す | — | デバイスチェーンでサンプラーの「音を選ぶ…」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live track-clear-sample` |
| ウェーブテーブルの表にする音声ファイルを選ぶ | — | デバイスチェーンでウェーブテーブルの表を own にして「表を選ぶ…」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live track-set-table` |
| ウェーブテーブルの表にした音声ファイルを外す | — | デバイスチェーンでウェーブテーブルの表を own にして「表を選ぶ…」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live track-clear-table` |
| 空のスロットに置く音声ファイルを選ぶ | — | オーディオトラックの空のスロットを ← → ↑ ↓ で選び、下の欄で、Tab でボタンへ移り、Enter か Space | `aoto --live clip-set-audio` |
| オーディオクリップの音をくり返す・くり返さない | — | オーディオクリップを選び、下の欄で、Tab でボタンへ移り、Enter か Space。キーを付けると: オーディオクリップの欄 | `aoto --live clip-set-loop-enabled` |
| オーディオクリップの区間・始まり・ループ・フェード・音量・高さを変える | — | オーディオクリップを選び、下の欄のハンドルやつまみへ Tab で移り、← と → (細かくは ⇧← と ⇧→) | `aoto --live clip-set-region / aoto --live clip-set-start / aoto --live clip-set-loop / aoto --live clip-set-sound` |
| 音声ファイル (WAV) を取り込む (空のスロットの欄では、そこに置く) | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-import <PATH> [--track <TRACK> --scene <SCENE>]` |
| 見つからない音声ファイルを、同じ中身のファイルから戻す | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-locate <ASSET> <PATH>` |
| 音声ファイルを、別の中身のファイルに差し替える | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-locate --replace <ASSET> <PATH>` |
| 使われていない音声ファイルを、一覧から外す (ファイルは消えない) | — | 音声ファイルの一覧を開き、Tab でボタンへ移り、Enter か Space | `aoto --live asset-remove` |
| どこからも使われていない音声ファイルを調べる | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-unused` |
| 使われていない音声ファイルを隔離する (30 日たったものは消える) | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-purge` |
| 隔離した音声ファイルを、もとの場所に戻す | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-restore [FOLDER]` |
| 写せなかった音声ファイルを、もとのフォルダから集める | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-collect <FOLDER>` |
| 写せなかった音声ファイルの知らせを片づける | — | Tab でボタンへ移り、Enter か Space | — |
| 音声ファイルを、中身まで読んで確かめる | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-verify` |
| プロジェクトの音声ファイルの一覧を出す | — | Tab でボタンへ移り、Enter か Space | — |
| 音を探す欄を開く・閉じる (Esc は、探す言葉を消してから閉じる) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live sound-search [WORDS]` |
| 音を探すフォルダを足す (中身は読むだけ。調べるのは、別のボタン) | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-folder-add <FOLDER>` |
| 音を探すフォルダから外す (中のファイルには触らない) | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-folder-remove <FOLDER>` |
| 音のフォルダを調べて、一覧を新しくする | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-scan` |
| 見つけた音を、長さ・サンプリングレート・チャンネル数で絞る・絞るのをやめる | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-search [WORDS] [--min-seconds <S>] [--max-seconds <S>] [--sample-rate <HZ>] [--channels <N>]` |
| 音を、はじめから探し直す | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-search [WORDS]` |
| 表にする音声ファイルを選ぶ欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| サンプラーの音を選ぶ欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| 選んだとおりに、音を書き出す (保存先を選んでから) | — | Tab でボタンへ移り、Enter か Space | `aoto --live render <out.wav> --scene <SCENE>` |
| 書き出す先を選び直す | — | Tab でボタンへ移り、Enter か Space | — |
| 曲の範囲を、ループの範囲にする | — | Tab でボタンへ移り、Enter か Space | — |
| 曲の範囲を、全体に戻す | — | Tab でボタンへ移り、Enter か Space | — |
| 書き出す音に、メトロノームを入れる・入れない | — | Tab でボタンへ移り、Enter か Space | — |
| 書き出す音のピークを、決めた大きさにそろえる・そろえない | — | Tab でボタンへ移り、Enter か Space | — |
| 書き出す音の True Peak を、決めた大きさにそろえる・そろえない | — | Tab でボタンへ移り、Enter か Space | — |
| 書き出す音の聞こえる大きさ (LUFS) を、決めた大きさにそろえる・そろえない | — | Tab でボタンへ移り、Enter か Space | — |
| 24・16 bit への丸めに、ディザーを掛ける・掛けない | — | Tab でボタンへ移り、Enter か Space | — |
| トラックごとのファイル (ステム) にも分ける・分けない | — | Tab でボタンへ移り、Enter か Space | — |
| 書き出しの結果を片づける | — | Tab でボタンへ移り、Enter か Space | — |
| トラックをバウンスするダイアログを開く (トラックの欄の I/O の面) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | — |
| 選んだとおりに、トラックの音を書いて、新しいオーディオトラックにする | — | Tab でボタンへ移り、Enter か Space | `aoto --live bounce <TRACK> <SCENE> --turns <N>` |
| 前の周の余韻が重なった、最後の 1 周だけを書く・書かない | — | Tab でボタンへ移り、Enter か Space | — |
| もとのトラックを、消す・オフにして残す | — | Tab でボタンへ移り、Enter か Space | — |
| バウンスでできたクリップか配置を選んで見せる | — | Tab でボタンへ移り、Enter か Space | — |
| バウンスの結果を片づける | — | Tab でボタンへ移り、Enter か Space | — |
| 空のスロットに置く MIDI ファイルを選んで、読む (音を探す欄か、空のスロットの欄から) | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-read <FILE>` |
| 置くトラックを、ファイルの中から選ぶ | — | Tab でボタンへ移り、Enter か Space | — |
| 選んだトラックのノートを、空のスロットに置く | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-import <FILE> <TRACK> <SCENE> --from <N>` |
| 開いているクリップのノートを、MIDI ファイルに書く | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-export <OUT> <TRACK> <SCENE>` |
| 曲に並べたノートを、MIDI ファイルに書く | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-export <OUT> --song` |
| MIDI ファイルの結果を片づける | — | Tab でボタンへ移り、Enter か Space | — |
| 選んだスロットに録音を始める (録音の対象にしたトラックだけ)。オーディオトラックなら入力の音、音源のトラックなら弾いた音。ノートのクリップには重ねる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: オーディオクリップの欄 | `aoto --live record-start <TRACK> <SCENE> [--quantize <GRID>]` |
| 録音を、次の境界で終える | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live record-stop` |
| 起動と停止の演奏を、曲に録り始める (曲が止まっていれば、動き出すのを待つ。パンチを入れていれば、その範囲だけ) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live song-record-start` |
| 演奏を録り終えて、曲に並べる (まだ動き出していなければ、何も並べない) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live song-record-stop` |
| 録っている演奏を捨てる (曲は変わらない) | — | Tab でボタンへ移り、Enter か Space | `aoto --live song-record-cancel` |
| 録る前の入力の音を、トラックで聞くかを選ぶ | — | Tab で欄へ移り、上下の矢印 | `aoto --live track-set-monitor` |
| 入力の音を、スピーカーで聞き始める・やめる | — | Tab でボタンへ移り、Enter か Space | `aoto --live monitor-listen <true\|false> [--turn N]` |
| 録ったテイクの一覧を読む | — | Tab でボタンへ移り、Enter か Space | `aoto --live take-list` |
| テイクを、選んだ空のスロットに入れる | — | Tab でボタンへ移り、Enter か Space | `aoto --live take-recover <TAKE> <TRACK> <SCENE> [--lap N]` |
| テイクの周の一覧を開く・閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| テイクを捨てる (尋ねてから) | — | Tab でボタンへ移り、Enter か Space | `aoto --live take-discard <TAKE>` |
| 録音か演奏の結果を片づける | — | Tab でボタンへ移り、Enter か Space | — |
| 録音に使う入力の設定を見せる | — | Tab でボタンへ移り、Enter か Space | — |
| パンチの範囲の欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | — |
| パンチ (範囲の中だけを録る) を入れる・切る | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live punch-set-enabled` |
| パンチの範囲を変える | — | 「パンチの範囲」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live punch-set` |
| チェーンかデバイスかラックの、プリセットの一覧を読む (デバイスチェーンの欄) | — | Tab でボタンへ移り、Enter か Space | `aoto --live preset-list` |
| プリセットを、チェーンかデバイスかラックに当てる・チェーンの末尾かラックのチェーンに足す (変わったら Undo 1 回で戻る。いまと同じ設定なら、段は増えない) | — | Tab でボタンへ移り、Enter か Space | `aoto --live preset-load [--replaces <DEVICE> \| --replaces-rack <RACK> \| --chain <none \| RACK.CHAIN>] <NAME> <TRACK>` |
| いまのチェーンかデバイスかラックを、プリセットとして保存する (同じ名前があれば、尋ねてから) | — | Tab でボタンへ移り、Enter か Space | `aoto --live preset-save [--device <DEVICE> \| --rack <RACK>] [--overwrite <SEEN>] <NAME> <TRACK>` |
| プリセットの名前を変える | — | Tab でボタンへ移り、Enter か Space | `aoto --live preset-rename --seen <SEEN> <FROM> <TO>` |
| プリセットを消す (尋ねてから) | — | Tab でボタンへ移り、Enter か Space | `aoto --live preset-delete --seen <SEEN> <NAME>` |
| ライブラリのフォルダを見せる | — | Tab でボタンへ移り、Enter か Space | `aoto --live preset-list` |
| ライブラリのフォルダを選ぶ | — | Tab でボタンへ移り、Enter か Space | `aoto --live library-set <FOLDER>` |
| ライブラリのフォルダを、既定に戻す | — | Tab でボタンへ移り、Enter か Space | `aoto --live library-set` |
| エフェクトをラック (並列のチェーン) にする | — | Tab でボタンへ移り、Enter か Space | `aoto --live rack-group` |
| ラックをほどく | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live rack-ungroup` |
| ラックを、中のデバイスごと並べ替える (つまみをドラッグ) | — | ラックの見出しへ Tab で移り、⌘↑ / ⌘↓ | `aoto --live rack-move` |
| ラックをまるごとバイパスする・戻す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live rack-set-bypass` |
| ラックを、中のデバイスごと消す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live rack-remove` |
| ラックにチェーンを足す (ミュートして足す) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live rack-chain-add` |
| ラックのチェーンを、すぐ下に複製する (ミュートして足す) | — | Tab でボタンへ移り、Enter か Space | `aoto --live rack-chain-duplicate` |
| ラックのチェーンを消す | — | Tab でボタンへ移り、Enter か Space | `aoto --live rack-chain-remove` |
| ラックのチェーンの名前を変える | — | Tab でボタンへ移り、Enter か Space | `aoto --live rack-chain-rename` |
| ラックのチェーンをミュートする・戻す | — | Tab でボタンへ移り、Enter か Space | `aoto --live rack-chain-set-mute` |
| ラックのチェーンを開く・たたむ | — | Tab でボタンへ移り、Enter か Space | — |
| ラックにマクロを足す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live macro-add` |
| マクロを消す | — | Tab でボタンへ移り、Enter か Space | `aoto --live macro-remove` |
| マクロの名前を変える | — | Tab でボタンへ移り、Enter か Space | `aoto --live macro-rename` |
| マクロの先を、つまみを押して選ぶ | — | マクロの設定の「＋ 先を選ぶ」の一覧へ Tab で移り、矢印で選ぶ | `aoto --live macro-map` |
| マクロの先の範囲を変える | — | 範囲の欄へ Tab で移り、書いて Enter | `aoto --live macro-map` |
| マクロの先を、つまみで選ぶのを終える | — | Tab でボタンへ移り、Enter か Space | — |
| マクロの先を外す | — | Tab でボタンへ移り、Enter か Space | `aoto --live macro-unmap` |
| マクロの設定を開く・たたむ | — | Tab でボタンへ移り、Enter か Space | — |
| エンベロープの欄を開く・閉じる・先を選ぶ | — | Tab でボタンへ移り、Enter か Space | — |
| エンベロープの点を足す・動かす (⇧ で細かく) | — | エンベロープの欄へ Tab で移り、⌘← / ⌘→ で点を選んで、← → ↑ ↓ で動かす | `aoto --live envelope-set-point / aoto --live envelope-move-point / aoto --live envelope-set` |
| 点のあいだの線を曲げる (⌥ を押しながら、線のあるところを上・下へ引く。2 度押すと、まっすぐに戻す) | — | エンベロープの欄で点を選び、⌥↑ / ⌥↓ (細かくは ⌥⇧↑ / ⌥⇧↓) | `aoto --live envelope-set-point / aoto --live envelope-set` |
| 選んだ点から次の点までの曲がりを打ち込む (%。正は上へ) | — | クリップの「エンベロープ」で先を選び、Tab でボタンへ移り、Enter か Space | `aoto --live envelope-set-point` |
| エンベロープの点を、選んだ点のうしろに足す | — | クリップの「エンベロープ」で先を選び、Tab でボタンへ移り、Enter か Space | `aoto --live envelope-set-point` |
| 選んだ点の値を打ち込む | — | エンベロープの欄で点を選び、Enter か F2 | `aoto --live envelope-move-point` |
| 選んだ点から次の点までを、線か段にする | — | クリップの「エンベロープ」で先を選び、Tab でボタンへ移り、Enter か Space | `aoto --live envelope-set-point / aoto --live envelope-set` |
| エンベロープを消す (つまみの値に戻る) | — | クリップの「エンベロープ」で先を選び、Tab でボタンへ移り、Enter か Space | `aoto --live envelope-clear` |
| つまみの動きを、鳴っているクリップのエンベロープに書く・書かない | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live envelope-arm` |
| 手で上書きした値を、すべてエンベロープに戻す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live envelope-resume` |
| 手で上書きした値を、エンベロープに戻す | — | クリップの「エンベロープ」で先を選び、Tab でボタンへ移り、Enter か Space | `aoto --live envelope-resume` |
| オーディオクリップを、曲のテンポに合わせて伸び縮みさせる・させない | — | オーディオクリップを選び、下の欄の「ワープ」の段で、Tab でボタンへ移り、Enter か Space。キーを付けると: オーディオクリップの欄 | `aoto --live clip-set-warp` |
| オーディオクリップの、もとのテンポを決める (BPM か、区間の小節の数で) | — | オーディオクリップの「ワープ」の段の欄へ Tab で移り、書いて Enter | `aoto --live clip-set-warp-tempo / aoto --live clip-set-warp-bars` |
| オーディオクリップの音から聞こえたテンポ (か、ファイルの名前のテンポ) を使う | — | オーディオクリップを選び、下の欄の「ワープ」の段で、Tab でボタンへ移り、Enter か Space | `aoto --live clip-set-warp-tempo / aoto --live clip-set-start / aoto --live clip-set-length` |
| メモリに入らない長いオーディオクリップの、テンポを聞く (ファイルを読む仕事になる) | — | Tab でボタンへ移り、Enter か Space | `aoto --live clip-tempo <TRACK> <SCENE>` |
| オーディオクリップの、もとのテンポを半分にする | — | オーディオクリップを選び、下の欄の「ワープ」の段で、Tab でボタンへ移り、Enter か Space。キーを付けると: オーディオクリップの欄 | `aoto --live clip-scale-warp` |
| オーディオクリップの、もとのテンポを 2 倍にする | — | オーディオクリップを選び、下の欄の「ワープ」の段で、Tab でボタンへ移り、Enter か Space。キーを付けると: オーディオクリップの欄 | `aoto --live clip-scale-warp` |
| ワープのマーカーを足す | — | オーディオクリップを選び、下の欄の「ワープ」の段で、Tab でボタンへ移り、Enter か Space。キーを付けると: オーディオクリップの欄 | `aoto --live warp-marker-add` |
| ワープのマーカーを、音の中で動かす (打音の頭に合う。⌘ で合わせない) | — | マーカーの帯で選び、← と → | `aoto --live warp-marker-move` |
| 選んだワープのマーカーの拍を打ち込む | — | マーカーの帯で選び、Enter か F2 | `aoto --live warp-marker-move` |
| 選んだワープのマーカーを、ボタンで消す | — | オーディオクリップを選び、下の欄の「ワープ」の段で、Tab でボタンへ移り、Enter か Space | `aoto --live warp-marker-remove` |
| オーディオクリップを切り分ける段を開く・閉じる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: オーディオクリップの欄 | `aoto --live clip-slice <TRACK> <SCENE> [--grid=<BEATS> \| --at=<FRAME>...] [--dry-run]` |
| 打音の頭か、拍ごとに、切れ目を引く (まだ切らない) | — | Tab でボタンへ移り、Enter か Space | `aoto --live clip-slice <TRACK> <SCENE> [--grid=<BEATS> \| --at=<FRAME>...] [--dry-run]` |
| 切れ目のとおりに、ドラムのパッドへ切り分ける | — | Tab でボタンへ移り、Enter か Space | `aoto --live clip-slice <TRACK> <SCENE> [--grid=<BEATS> \| --at=<FRAME>...] [--dry-run]` |
| 選んだ切れ目から次までを聞く (帯の上では Enter) | — | Tab でボタンへ移り、Enter か Space | `aoto --live clip-hear <TRACK> <SCENE> --start=<FRAME> --end=<FRAME> [--over]` |
| 切れ目を足す | — | Tab でボタンへ移り、Enter か Space | — |
| 選んだ切れ目を、ボタンで消す | — | Tab でボタンへ移り、Enter か Space | — |
| 切り分けの結果の知らせを片づける | — | Tab でボタンへ移り、Enter か Space | — |
| 切り分けたあとで、2 重に聞こえるもとのトラックをミュートする | — | 切り分けた知らせの「もとをミュート」へ Tab で移り、Enter か Space | `aoto --live track-set-mute` |
| 音から表を切る欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| 切る音を、プロジェクトの音声ファイルから選ぶ (まだ切らない) | — | Tab でボタンへ移り、Enter か Space | `aoto --live table-cut <TRACK> (--asset=<ASSET> \| --file=<PATH>) [--dry-run]` |
| 切る音を、WAV のファイルから選ぶ (まだ切らない) | — | Tab でボタンへ移り、Enter か Space | `aoto --live table-cut <TRACK> (--asset=<ASSET> \| --file=<PATH>) [--dry-run]` |
| 選んだとおりに音から表を切り、このトラックで鳴らす | — | Tab でボタンへ移り、Enter か Space | `aoto --live table-cut <TRACK> (--asset=<ASSET> \| --file=<PATH>) [--dry-run]` |
| オーディオクリップの波形で、見えていないハンドルかマーカーのところへ動く | — | Tab でボタンへ移り、Enter か Space | — |
| LFO を足す (1 小節のサイン) | — | トラックかマスターのデバイスの面の、いちばん下の LFO の段で、Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live lfo-add` |
| LFO を消す | — | トラックかマスターのデバイスの面の、いちばん下の LFO の段で、Tab でボタンへ移り、Enter か Space | `aoto --live lfo-remove` |
| LFO の形を選ぶ | — | LFO の段の選択欄へ Tab で移り、矢印で選ぶ | `aoto --live lfo-set-shape` |
| LFO を、トラックで 1 つ揺らすか、ノートごとに揺らすかを選ぶ | — | LFO の段の選択欄へ Tab で移り、矢印で選ぶ | `aoto --live lfo-set-start` |
| LFO の速さを選ぶか、打ち込む | — | LFO の段の選択欄へ Tab で移り、矢印で選ぶ | `aoto --live lfo-set-rate` |
| サンプル & ホールドの種を打ち込む | — | LFO の段の「種」の欄へ Tab で移り、書いて Enter | `aoto --live lfo-set-seed` |
| LFO の量か始まりを、つまみで動かすか打ち込む | — | つまみへ Tab で移り、→ / ↑ と ← / ↓ で動かすか、Enter で打ち込む | `aoto --live lfo-set-depth / aoto --live lfo-set-phase` |
| LFO の先を、つまみを押して選ぶ | — | LFO の段の「＋ 先を選ぶ」の一覧へ Tab で移り、矢印で選ぶ | `aoto --live lfo-set-depth` |
| LFO の先を外す | — | トラックかマスターのデバイスの面の、いちばん下の LFO の段で、Tab でボタンへ移り、Enter か Space | `aoto --live lfo-clear-target` |
| LFO の先を、つまみで選ぶのを終える | — | Tab でボタンへ移り、Enter か Space | — |
| LFO の段をたたむ・開く | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | — |
| 取り込む前の音を鳴らす大きさを変える | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-play-set --level=<DB>` |
| 選んだら鳴らすかを切り替える | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-play-set --on-choosing=<true\|false>` |
| 取り込む前の音を、曲のテンポに合わせて鳴らすかを切り替える | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-play-set --follow-tempo=<true\|false>` |
| 見つけた音を選んで、波形を見る (「選んだら鳴らす」が入なら、鳴らす) | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-outline <PATH> --seen <SEEN> / aoto --live sound-play <PATH> --seen <SEEN> / aoto --live sound-stop` |
| 選んだ音の波形を、もう 1 度読む | — | Tab でボタンへ移り、Enter か Space | `aoto --live sound-outline <PATH> --seen <SEEN>` |
| 見つけた音を、名前の出ている行き先へ取り込むか、切り分けてドラムのトラックにする (音を探す欄で音を選び、Tab でボタンへ移り、Enter か Space) | — | Tab でボタンへ移り、Enter か Space | `aoto --live asset-import <PATH> --seen <SEEN> [--track <TRACK> --scene <SCENE>] / aoto --live sound-slice <PATH> <SCENE> --seen <SEEN>` |
| パッドを選ぶ (鳴らさない) | — | Tab でボタンへ移り、Enter か Space | — |
| 選んだパッドを、トラックを通して 1 度鳴らす (マス目の上では Enter) | — | Tab でボタンへ移り、Enter か Space | `aoto --live pad-play <TRACK> <PAD>` |
| 選んだ空のマスに、パッドを足す | — | ドラムのトラックのデバイスチェーンで音源を開き、マス目で選んで、Tab でボタンへ移り、Enter か Space | `aoto --live pad-add` |
| パッドの名前・鳴らすノート・強さの範囲を変える | — | ドラムのトラックのデバイスチェーンで音源を開き、マス目で選んで、Tab でボタンへ移り、Enter か Space | `aoto --live pad-rename / aoto --live pad-set-keys` |
| パッドの出口 (音源のすぐうしろのラックの、どのチェーンに出るか) を選ぶ | — | ドラムのトラックのデバイスチェーンで音源を開き、マス目で選んで、Tab でボタンへ移り、Enter か Space | `aoto --live pad-set-chain` |
| パッドの音を選ぶ・外す | — | ドラムのトラックのデバイスチェーンで音源を開き、マス目で選んで、Tab でボタンへ移り、Enter か Space | `aoto --live pad-set-sample` |
| パッドをすべて消す | — | ドラムのトラックのデバイスチェーンで音源を開き、マス目で選んで、Tab でボタンへ移り、Enter か Space | `aoto --live pads-clear` |
| テンポを 1 上げる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live tempo-set` |
| テンポを 1 下げる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live tempo-set` |
| 再生する (再生中は、いまの位置から鳴らし直す) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live transport-start` |
| 止める (止まっているときは、頭に戻す) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live transport-stop` |
| ループを入れる・切る | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live loop-set-enabled` |
| メトロノームを入れる・切る | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live metronome-set-enabled` |
| 拍子の分子を 1 上げる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live time-signature-set` |
| 拍子の分子を 1 下げる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live time-signature-set` |
| トラックを足す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live track-add` |
| オーディオトラックを足す (音声ファイルをクリップとして鳴らす) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live audio-track-add` |
| リターンを足す (センドを受けるトラック) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live return-add` |
| グループを足す (ほかのトラックを集めるトラック) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live group-add` |
| シーンを足す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live scene-add` |
| クリップを起動して開く / 空のスロットで止める (もう一度で、いますぐ) | — | Tab でボタンへ移り、Enter か Space。キーを付けると: セッション | `aoto --live clip-launch / aoto --live track-stop / aoto --live track-stop-now` |
| シーンを鳴らす | — | Tab でボタンへ移り、Enter か Space。キーを付けると: セッション | `aoto --live scene-launch` |
| トラックをミュートする・戻す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: セッション | `aoto --live track-set-mute` |
| トラックをソロにする・戻す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: セッション | `aoto --live track-set-solo` |
| トラックをオフにする (音も計算も止める)・戻す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: セッション | `aoto --live track-set-off` |
| トラックを、MIDI の入力と録音の対象にする・外す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: セッション | `aoto --live track-set-arm` |
| トラックの名前を変える | — | トラック名へ Tab で移り、Enter か F2 | `aoto --live track-rename` |
| 音作りの値を変える (音源、歪み、フィルター、音量) | — | Tab でボタンへ移り、Enter か Space | `aoto --live device-set-param` |
| デバイスを並べ替える (つまみをドラッグ) | — | デバイスの中へ Tab で移り、⌘↑ / ⌘↓ (ラックの境を越えるなら ⇧⌘↑ / ⇧⌘↓) | `aoto --live device-move` |
| デバイスをチェーンから消す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live device-remove` |
| デバイスをバイパスする・戻す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | `aoto --live device-set-bypass` |
| デバイスをチェーンか、ラックの開いているチェーンのうしろに足す | — | 「デバイスを足す」へ Tab で移り、選ぶ | `aoto --live device-insert` |
| コンプレッサーの鍵 (大きさを測る音) を選ぶ | — | コンプレッサーを開き、「鍵」へ Tab で移り、矢印で選ぶ | `aoto --live device-set-key` |
| 起動が待つ境界と、シーンの空きスロットの扱いを選ぶ | — | 帯の選択欄へ Tab で移り、矢印で選ぶ | `aoto --live launch-set-quantize / aoto --live launch-set-empty-slots` |
| クリップごとの境界と、鳴っているときの起動の動きを選ぶ | — | ピアノロールの選択欄へ Tab で移り、矢印で選ぶ | `aoto --live clip-set-launch-quantize / aoto --live clip-set-launch-mode` |
| クリップが決めた長さだけ鳴ったあとにすること (フォローアクション) を選ぶ | — | ピアノロールの「Follow…」を開き、選択欄へ Tab で移り、矢印で選ぶ | `aoto --live clip-set-follow / aoto --live clip-clear-follow` |
| フォローアクション A になる割合を変える | — | ピアノロールの「Follow…」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live clip-set-follow` |
| フォローアクションの間隔を変える | — | ピアノロールの「Follow…」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live clip-set-follow` |
| ループの範囲を変える | — | 範囲の入力欄へ Tab で移り、書いて Enter | `aoto --live loop-set` |
| トラックの音量とパンを変える | — | Tab でボタンへ移り、Enter か Space | `aoto --live track-set-mix` |
| 出力の先 (マスターかグループ) を選ぶ | — | トラックの行き先 (I/O) を開き、「出力」へ Tab で移り、矢印で選ぶ | `aoto --live track-set-output` |
| リターンへのセンドを足す | — | トラックの行き先 (I/O) を開き、「センドを足す」へ Tab で移り、選ぶ | `aoto --live send-set` |
| センドを、ストリップの前から送る・あとから送る | — | トラックの行き先 (I/O) を開き、Tab でボタンへ移り、Enter か Space | `aoto --live send-set-pre` |
| センドを消す | — | トラックの行き先 (I/O) を開き、Tab でボタンへ移り、Enter か Space | `aoto --live send-remove` |
| メトロノームの音量を変える | — | 「メトロノームの設定」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live metronome-set-level` |
| カウントインの小節数を変える (0 で切) | — | 「メトロノームの設定」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live count-in-set` |
| マスターの音量を変える | — | Tab でボタンへ移り、Enter か Space | `aoto --live master-set-volume` |
| クリップの長さを半分・倍にする | — | Tab でボタンへ移り、Enter か Space | `aoto --live clip-set-length` |
| クリップのノートをすべて消す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: ピアノロール | `aoto --live notes-clear` |
| クリップを消す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: ピアノロール・オーディオクリップの欄 | `aoto --live clip-clear` |
| クリップを空のスロットへドラッグして移す (⌥ を押したまま離すと、写す) | — | クリップを ← → ↑ ↓ で選んで ⌘X か ⌘C、行き先を同じに選んで ⌘V | `aoto --live clip-move / aoto --live clip-copy` |
| ノートをそろえる欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: ピアノロール | — |
| そろえる量と、終わりもそろえるかを選ぶ | — | Tab でボタンへ移り、Enter か Space | — |
| ノートを置く (空いたところをダブルクリック) | — | ポインターで位置を決める。キーボードからは CLI | `aoto --live note-add` |
| ノートを選ぶ・動かす (Option なら写す)・長さと強さを変える・ダブルクリックで消す | — | ノートへ Tab で移り、Enter で選ぶ (⇧ で足す・外す)、← → ↑ ↓ で動かす、⌘D で写す、⌫ / ⌦ で消す。強さは、強さの欄の棒へ Tab で移り、↑ と ↓ で変える (10 ずつは ⇧↑ と ⇧↓)。長さは CLI | `aoto --live note-move / aoto --live notes-move / aoto --live notes-copy / aoto --live note-set-length / aoto --live notes-stretch / aoto --live note-set-velocity / aoto --live notes-velocity / aoto --live note-remove` |
| システムの既定の出力についていく | — | Tab でボタンへ移り、Enter か Space | `aoto --live audio-set --device default` |
| 音声の流れを開き直す | — | Tab でボタンへ移り、Enter か Space | `aoto --live audio-restart` |
| マスターの全体の大きさとピークを測り直す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live meter-reset` |
| MIDI の入力の設定を見せる | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-status` |
| つながっている MIDI の入力を、すべて使う | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-set all` |
| MIDI の入力を使う・使わない | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-set <ID>...` |
| MIDI の割り当ての一覧を見せる | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-status / aoto show` |
| MIDI の割り当てを始める・終える (部品を選び、つまみかパッドを動かす) | — | Tab でボタンへ移り、Enter か Space | `aoto --live midi-learn <TARGET> / aoto --live midi-learn off` |
| MIDI の割り当ての、値の範囲と向きを変える | — | 音声の設定の「Map」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live mapping-set-range` |
| MIDI の割り当ての、つまみの送り方を選ぶ | — | 音声の設定の「Map」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live mapping-set-source` |
| MIDI の割り当てを消す | — | 音声の設定の「Map」を開き、Tab でボタンへ移り、Enter か Space | `aoto --live mapping-remove` |
| 保存してから、窓を閉じる | — | Tab でボタンへ移り、Enter か Space | `aoto --live save / aoto --live quit` |
| 保存しないで、窓を閉じる | — | Tab でボタンへ移り、Enter か Space | `aoto --live quit --discard` |
| 通らなかった操作があっても、窓を閉じる | — | Tab でボタンへ移り、Enter か Space | `aoto --live quit` |
| 保存の競合で、見せられた版を置き換えて保存する | — | Tab でボタンへ移り、Enter か Space | `aoto --live save --overwrite sha256:<HEX>:<BYTES> <PATH>` |
| 保存の競合で、別の場所に保存する | — | Tab でボタンへ移り、Enter か Space | `aoto --live save <PATH>` |
| 保存の競合で、ディスクの版を開き直す | — | Tab でボタンへ移り、Enter か Space | `aoto --live open <PATH>` |
| 前の起動の、保存していない作業を取り戻す | — | Tab でボタンへ移り、Enter か Space | `aoto --live recover [--force] <JOURNAL>` |
| 前の起動の、保存していない作業を捨てる | — | Tab でボタンへ移り、Enter か Space | `aoto --live recovery-discard <JOURNAL>` |
| 進んでいる仕事 (音声ファイルの取り込みなど) をやめる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live job-cancel` |
| 前の起動の、保存していない作業の一覧を出す | — | Tab でボタンへ移り、Enter か Space | — |
| 音声の出力の設定を見せる | — | Tab でボタンへ移り、Enter か Space | — |
| メトロノームの設定の欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | — |
| フォローアクションの欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: ピアノロール・オーディオクリップの欄 | — |
| トラックかマスターの欄 (デバイスチェーンか、最後に見ていた面) を開く・閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| トラックの音作りのつまみをたたむ・出す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: セッション | — |
| トラックの行き先 (出力とセンド) の欄を開く・閉じる | — | Tab でボタンへ移り、Enter か Space | — |
| トラックかマスターの欄 (デバイスチェーンか行き先) を閉じる | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | — |
| デバイスのつまみを開く | — | Tab でボタンへ移り、Enter か Space。キーを付けると: デバイスチェーン | — |
| 閉じる前に、操作が終わるのをもう一度待つ | — | Tab でボタンへ移り、Enter か Space | — |
| ピアノロールの表示を 1 オクターブ動かす | — | Tab でボタンへ移り、Enter か Space | — |
| 操作のキーを替える・足す・なくす (ショートカットの一覧で、キーを押す) | — | Tab でボタンへ移り、Enter か Space | `aoto --live keys-set <操作> <キー> / aoto --live keys-clear <操作>` |
| ほかの操作が使っているキーを、そこから外して付ける | — | Tab でボタンへ移り、Enter か Space | `aoto --live keys-set <操作> <キー> --take / aoto --live keys-reset <操作> --take` |
| ショートカットの一覧を、言葉とキーの付き方で絞る | — | 一覧を開き、Tab で欄へ移って打つ | — |
| 操作のキーを既定に戻す・すべてを戻す | — | Tab でボタンへ移り、Enter か Space | `aoto --live keys-reset [<操作>]` |
