# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-31 |
| commit | `9200022e` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |
| load average | 1.88 |

## 読み方

- **realtime factor** — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。
- **mean / median / p99 / worst (µs)** — 1 ブロックの `Engine::render` にかかった時間。worst は、繰り返した回ごとの
  最大のうち最小のもの (割り込みなどの外乱を除いた、処理そのものの最悪値)。
- **load** — worst を、そのブロックの締め切り (128 フレームで 2666.7 µs、512 フレームで 10666.7 µs) で割ったもの。
  1 を超えると音が途切れる。
- **peak RSS (MiB)** — プロジェクトを組み立てて書き出し終えるまでの、プロセスの最大メモリ。
  `render` の中ではメモリを確保しない (`aoto-engine/tests/realtime.rs`) ので、ほぼ `Project` と計画とエンジンの大きさ。
- `all_` で始まらないものは、音の指紋 (`aoto-harness/tests/golden_audio.rs`) と同じプロジェクト。`all_tracks_busy` は上限の数の
  トラックがすべて 4 和音を鳴らし続けるもの、`all_tracks_eq_saturator` はその全トラックに EQ (6 バンド) と
  サチュレーターを足したもの、`all_tracks_racked` はそのエフェクトを、上限の数のラックとチェーンに分けたもの (差が並列の値段)、
  `all_tracks_eq_moving` は `all_tracks_eq_saturator` に加えて、ブロックごとに EQ の全バンドの周波数・Q・ゲインを
  動かし続けるもの (いつも値が向かう途中)、`all_tracks_eq_enveloped` は、同じ値を、計画を取り替えずに、クリップの
  エンベロープ (1 本に 64 点) で動かすもの、`all_tracks_eq_jumping` は、16 フレームごとに飛ぶ段で動かすもの、
  `all_tracks_five_eqs_enveloped` は、`all_tracks_busy` の全トラックに EQ を 5 つずつ挿し、周波数と Q を、クリップの
  上限の数 (32 本) のエンベロープで動かすもの、`all_tracks_filter_eq_lfo` は、`all_tracks_eq_saturator` の全トラックで、
  フィルターのカットオフと EQ の 8 つの値を LFO 2 つで揺らすもの、`all_tracks_cutoff_lfo` と `sixteen_tracks_cutoff_lfo` は、`all_tracks_busy` の
  トラックすべて (と、16 本だけ) のカットオフを、`all_tracks_volume_lfo` はストリップの音量を、トラックごとに LFO 1 つで揺らすもの、
  `all_strips_routed` は同じ数のストリップを、音の道の上限までつないだもの
  (いちばん深い入れ子のグループ、上限の数のリターン、輪にならないすべてのセンド、道ごとに違う遅れ)、
  `all_strips_echoing` は、同じ数のストリップすべてにディレイを、上限の数のリターンすべてにリバーブも挿したもの、
  `all_tracks_arpeggiated` は、`all_tracks_busy` のすべてのトラックに、6 つの音を足すコードと、いちばん速い
  (32 分 3 連) アルペジエーターを挿したもの、`all_notes_arpeggiated` は、上限の数のノートを押さえ、テンポも上限のもの、
  `all_pitches_arpeggiated` は、それを、高さの違う 32 個のノートでしたもの (アルペジエーターが持てる数の上限)、
  `all_strips_keyed` は、上限の数のトラックすべてに、1 つ前のトラックを鍵にするコンプレッサー (二乗平均、鍵のフィルター 2 つ) を挿したもの、
  `all_strips_keyed_twice` は、それを 2 つずつ (鍵の上限いっぱい)、`all_strips_keyed_moving` は、さらに、
  ブロックごとに計画を取り替え、しきい値を動かし続けるもの、
  `all_tracks_mastered` は、`all_tracks_busy` のマスターに、リバーブ、コンプレッサー、リミッターを挿したもの、
  `all_tracks_mastered_along_the_song` は、その音量とデバイスの 7 つの値を、曲の時間の線 8 本で動かし続けるもの、
  `all_voices_sampled` は、上限の数のトラックすべてで、上限の数の発音がステレオのサンプルを元の高さで読み続けるもの、
  `all_voices_sampled_two_octaves_up` は、それを 2 オクターブ上で読むもの、
  `all_voices_sampled_sixteen_times_fast` は、1 フレームに 16 フレーム読むもの (補間の窓がいちばん広い読み方。192 kHz の
  ファイルを 48 kHz で 2 オクターブ上げて読むのと同じ)、`all_voices_sampled_in_tiny_loops` は、さらに 48 フレームのループを
  回すもの (補間のタップが、毎フレーム何周もする)、
  `all_voices_fm…`・`all_voices_wavetable…`・`all_voices_analog…` は、同じ数の発音をシンセで鳴らし続けるもの (うしろのエフェクトは
  バイパス。`…_shaped` はワープと位置の包絡、`…_ladder` は波をすべて鳴らして歪ませたもの、`…_moving` はさらに値を LFO で動かすもの)、
  `all_tracks_audio_clips` は、上限の数のトラックすべてで、ステレオのオーディオクリップをループで鳴らし続けるもの、
  `all_tracks_audio_clips_two_octaves_up` は、それを 2 オクターブ上げたもの (1 フレームに 4 フレーム読む)、
  `all_tracks_audio_clips_restarting` は、4 オクターブ上げて、6 フレームごとに頭へ戻し続けるもの (いつも、前の音と混ぜている途中)、
  `all_tracks_warped_clips` は、`all_tracks_audio_clips` のクリップを、ワープで 2 倍に伸ばしたもの、
  `all_tracks_warped_clips_two_octaves_up` は、それを 2 オクターブ上げたもの、
  `all_tracks_warped_clips_resumed` は、伸ばしたクリップを途中から鳴らし始めるもの (はじめのブロックで、つなぎをたどり直す)、
  `all_tracks_ringing` は、上限の数のトラックに上限の数のエフェクト
  (EQ とサチュレーターを交互に 15 個) を挿して鳴らし、止めたあとの余韻だけを測るもの、`all_notes_sounding` はコマンドが許す上限いっぱい
  (全トラックで上限の数のノートが同時に鳴る) のもの (`aoto-harness/src/projects.rs`)。
- `all_notes_waiting` と `all_notes_unheard` は、1 音も鳴らないのに仕事がある状態。前者は上限の数のノートが
  全トラックで 3 拍めを待っている無音の区間、後者は 999 BPM・1/480 拍のループで上限の数のノートが
  同じフレームの中で始まって終わるもの (1 トラック)。この 2 つは基準と比べるだけでなく、ブロックの時間の
  **中央値 (median)** が締め切りを超えると `scripts/bench.sh` が失敗する (`--smoke` は時間を見ない)。
- `all_notes_wrapping` は `all_notes_sounding` を、ループの折り返しの少し手前から書き出すもの: 書き出すあいだに、
  すべてのノートの消音と次の回の発音 (64 トラック × 4096 個ずつ) が同じフレームに来る。`all_notes_resumed` は 1 拍と少し
  進んだところから書き出すもの (全部のノートが鳴っている途中から始める。途中から鳴らすノートを探す索引の重さを見る)。
- `all_notes_looping` は `all_notes_sounding` に、いちばん短いトランスポートのループ (曲の頭から 1/4 拍) を入れて、
  折り返しの少し手前から書き出すもの: 書き出すあいだに 1 度、曲だけが戻り、
  クリップは自分の時計で続く (発音は離さない。`aoto-engine/src/transport.rs`)。
  `all_notes_looping_fast` は、それを 300 BPM (2,400 フレームごとに折り返す) で 27 周ぶん続けるもの。
- `all_tracks_launched` は `all_notes_sounding` を鳴らしながら、同じシーンを次の拍で起動し直すもの: 書き出すあいだに
  1 度、同じフレームで、すべてのトラックの発音を離し、上限の数のノートを頭から鳴らす (`aoto-engine/src/launch.rs`)。
- `all_tracks_following` は `all_notes_sounding` の、すべてのトラックが、999 BPM で、フォローアクションの間隔の下限
  (1/4 拍) を少しずつ超えた長さごとに頭からやり直すもの: どのブロックでも、あちこちのフレームで 1 トラックずつ起きる。
- `short_notes_crossing` は 999 BPM・1/480 拍のループで、1 フレームに満たない長さのノートが上限の数だけ並び、
  その多くがフレームの境をまたいで 1 フレームだけ鳴るもの (1 トラック)。毎フレーム、発音と消音が何百も起きて、
  発音の置き場 (`aoto-engine/src/voices`) の横取りが続く。これも、ブロックの時間の中央値が締め切りを超えると失敗する。
- 計るのは `Engine::render` だけ。計画 (`RenderPlan`) は、計る前に 1 度作る (アプリでは、変更が通るたびに音声スレッドの外で作る)。

## 後退とみなす境

同じ機種で比べて、次のどれかに当たると `scripts/bench.sh` が warning を出す (終了コードは変えない)。
当たったプロジェクトは 2 回まで測り直し、項目ごとに良いほうの値で比べる (外乱で遅く出ただけのものを落とす)。

- realtime factor が基準の 0.8 倍未満
- worst が基準の 1.5 倍超
- peak RSS が基準の 1.2 倍超
- 基準では締め切りに間に合っていたものが、間に合わなくなった
- 計画を作る時間 (median) が基準の 1.5 倍超

CI では比べない。CI のマシンは回ごとに速さが違い、時間で落とすと理由のない失敗になる。
CI (macOS のジョブ) は `scripts/check.sh bench` で、計測が動くことだけを確かめる。
性能に関わる変更をしたら、手元の同じ機種で `scripts/bench.sh` を実行し、結果を PR の「検証」に貼る。

## 結果

| プロジェクト | トラック | ノート | ブロック | realtime factor | mean µs | median µs | p99 µs | worst µs | load | peak RSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `demo_drop` | 6 | 32 | 128 | 736.3 | 3.622 | 3.875 | 4.667 | 5.167 | 0.001938 | 13.5 |
| `demo_drop` | 6 | 32 | 512 | 880.8 | 12.11 | 12.92 | 15.75 | 15.67 | 0.001469 | 13.5 |
| `demo_shaped` | 6 | 32 | 128 | 550.2 | 4.847 | 4.875 | 6.125 | 6.208 | 0.002328 | 13.5 |
| `demo_shaped` | 6 | 32 | 512 | 622 | 17.15 | 17.21 | 21.83 | 21.71 | 0.002035 | 13.5 |
| `solo_saw` | 1 | 1 | 128 | 2343 | 1.138 | 1.333 | 1.709 | 2.042 | 0.0007658 | 13.1 |
| `solo_saw` | 1 | 1 | 512 | 2948 | 3.619 | 4.25 | 5.833 | 6.084 | 0.0005704 | 13.1 |
| `solo_kick` | 1 | 1 | 128 | 2391 | 1.115 | 1.375 | 1.541 | 1.958 | 0.0007343 | 13.1 |
| `solo_kick` | 1 | 1 | 512 | 3050 | 3.497 | 4.625 | 5 | 5.334 | 0.0005001 | 13.1 |
| `solo_hat` | 1 | 1 | 128 | 2364 | 1.128 | 1.416 | 1.542 | 1.958 | 0.0007343 | 13.1 |
| `solo_hat` | 1 | 1 | 512 | 3051 | 3.496 | 4.625 | 4.917 | 5.25 | 0.0004922 | 13.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 1282 | 2.081 | 2.083 | 2.417 | 2.75 | 0.001031 | 13.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 1452 | 7.347 | 7.292 | 8.708 | 8.917 | 0.000836 | 13.1 |
| `solo_fm` | 1 | 1 | 128 | 1899 | 1.404 | 1.875 | 2.042 | 2.5 | 0.0009375 | 13.2 |
| `solo_fm` | 1 | 1 | 512 | 2267 | 4.705 | 6.542 | 7.125 | 7.416 | 0.0006953 | 13.2 |
| `solo_wavetable` | 1 | 1 | 128 | 1776 | 1.502 | 2.042 | 2.209 | 2.667 | 0.001 | 14.4 |
| `solo_wavetable` | 1 | 1 | 512 | 2096 | 5.089 | 7.25 | 7.875 | 8.291 | 0.0007773 | 14.4 |
| `solo_analog` | 1 | 1 | 128 | 806.8 | 3.305 | 5.333 | 5.5 | 6 | 0.00225 | 13.1 |
| `solo_analog` | 1 | 1 | 512 | 876.9 | 12.16 | 20.08 | 20.75 | 21.08 | 0.001977 | 13.1 |
| `demo_eq_saturator` | 6 | 32 | 128 | 89.43 | 29.82 | 29.75 | 32.79 | 37.75 | 0.01416 | 13.6 |
| `demo_eq_saturator` | 6 | 32 | 512 | 90.49 | 117.9 | 117.6 | 129.4 | 128.8 | 0.01207 | 13.6 |
| `demo_delay_reverb` | 7 | 32 | 128 | 194.9 | 13.68 | 13.62 | 14.96 | 17.25 | 0.006469 | 18.2 |
| `demo_delay_reverb` | 7 | 32 | 512 | 206.3 | 51.7 | 51.54 | 56.25 | 55.92 | 0.005242 | 18.2 |
| `demo_chorus` | 7 | 32 | 128 | 193.2 | 13.8 | 12.5 | 18.88 | 18.83 | 0.007062 | 13.5 |
| `demo_chorus` | 7 | 32 | 512 | 204.9 | 52.05 | 47.04 | 70.92 | 70.29 | 0.00659 | 13.5 |
| `demo_compressor_limiter` | 6 | 32 | 128 | 233 | 11.44 | 11.67 | 13.25 | 12.83 | 0.004812 | 13.6 |
| `demo_compressor_limiter` | 6 | 32 | 512 | 261.5 | 40.79 | 42.04 | 46.83 | 46.5 | 0.004359 | 13.6 |
| `demo_note_devices` | 6 | 32 | 128 | 665.4 | 4.008 | 4.125 | 5.292 | 6.125 | 0.002297 | 13.6 |
| `demo_note_devices` | 6 | 32 | 512 | 778.3 | 13.71 | 14.21 | 18.21 | 18.12 | 0.001699 | 13.6 |
| `demo_master_chain` | 6 | 32 | 128 | 211.8 | 12.59 | 12.71 | 14.12 | 14.12 | 0.005297 | 14.1 |
| `demo_master_chain` | 6 | 32 | 512 | 224.4 | 47.53 | 48.08 | 53.79 | 52.38 | 0.00491 | 14.1 |
| `demo_envelopes` | 7 | 32 | 128 | 79.98 | 33.34 | 34.25 | 38.21 | 45.75 | 0.01716 | 15.4 |
| `demo_envelopes` | 7 | 32 | 512 | 82.77 | 128.9 | 132.2 | 148.1 | 148.7 | 0.01394 | 15.4 |
| `demo_racks` | 6 | 32 | 128 | 132.1 | 20.19 | 21.08 | 23.25 | 24.21 | 0.009078 | 14.4 |
| `demo_racks` | 6 | 32 | 512 | 135.1 | 78.97 | 81.71 | 90.54 | 87.54 | 0.008207 | 14.4 |
| `sampler_riff` | 3 | 13 | 128 | 531.5 | 5.017 | 4.375 | 13 | 13.58 | 0.005094 | 13.1 |
| `sampler_riff` | 3 | 13 | 512 | 604.4 | 17.65 | 15.96 | 45.25 | 45.96 | 0.004309 | 13.1 |
| `drum_kit` | 1 | 9 | 128 | 1074 | 2.483 | 2.542 | 3.792 | 5.459 | 0.002047 | 13.2 |
| `drum_kit` | 1 | 9 | 512 | 1204 | 8.858 | 9.167 | 11.79 | 13.88 | 0.001301 | 13.2 |
| `drum_exits` | 1 | 9 | 128 | 520.8 | 5.121 | 3.542 | 8.833 | 10.29 | 0.00386 | 13.2 |
| `drum_exits` | 1 | 9 | 512 | 545.6 | 19.55 | 13.29 | 32.79 | 33.75 | 0.003164 | 13.2 |
| `choked_hats` | 1 | 11 | 128 | 1158 | 2.303 | 2 | 4.042 | 5.416 | 0.002031 | 13.1 |
| `choked_hats` | 1 | 11 | 512 | 1313 | 8.124 | 7.125 | 14.5 | 14.12 | 0.001324 | 13.1 |
| `audio_loops` | 3 | 0 | 128 | 392.7 | 6.791 | 4.5 | 17.17 | 18.29 | 0.00686 | 13.2 |
| `audio_loops` | 3 | 0 | 512 | 417.3 | 25.56 | 16.54 | 55.08 | 67.46 | 0.006324 | 13.2 |
| `audio_warped` | 3 | 0 | 128 | 553.9 | 4.815 | 4.5 | 12.71 | 13.29 | 0.004985 | 13.2 |
| `audio_warped` | 3 | 0 | 512 | 618.4 | 17.25 | 16.88 | 27.62 | 41.83 | 0.003922 | 13.2 |
| `all_tracks_busy` | 64 | 4096 | 128 | 14.1 | 189.1 | 179.9 | 327.8 | 331 | 0.1241 | 16.8 |
| `all_tracks_busy` | 64 | 4096 | 512 | 14.77 | 722.2 | 687.4 | 965.8 | 1013 | 0.09499 | 16.8 |
| `all_tracks_eq_saturator` | 64 | 4096 | 128 | 3.132 | 851.3 | 828.5 | 1026 | 1045 | 0.3918 | 18.3 |
| `all_tracks_eq_saturator` | 64 | 4096 | 512 | 3.03 | 3520 | 3547 | 4034 | 3698 | 0.3467 | 18.3 |
| `all_tracks_racked` | 64 | 4096 | 128 | 2.745 | 971.5 | 946.2 | 1151 | 1106 | 0.4149 | 25.7 |
| `all_tracks_racked` | 64 | 4096 | 512 | 2.692 | 3962 | 3904 | 4486 | 4464 | 0.4185 | 25.7 |
| `all_tracks_eq_moving` | 64 | 4096 | 128 | 1.83 | 1457 | 1423 | 1657 | 1657 | 0.6213 | 27.4 |
| `all_tracks_eq_moving` | 64 | 4096 | 512 | 1.967 | 5422 | 5348 | 6042 | 5986 | 0.5611 | 27.4 |
| `all_tracks_eq_enveloped` | 64 | 4096 | 128 | 1.498 | 1780 | 1751 | 2014 | 2310 | 0.8663 | 35.9 |
| `all_tracks_eq_enveloped` | 64 | 4096 | 512 | 1.457 | 7319 | 7281 | 7927 | 8094 | 0.7588 | 35.9 |
| `all_tracks_eq_jumping` | 64 | 256 | 128 | 1.074 | 2484 | 2453 | 2984 | 3056 | 1.146 | 54.8 |
| `all_tracks_eq_jumping` | 64 | 256 | 512 | 1.109 | 9615 | 9544 | 11010 | 10680 | 1.001 | 54.8 |
| `all_tracks_five_eqs_enveloped` | 64 | 4096 | 128 | 1.516 | 1760 | 2110 | 2302 | 3468 | 1.301 | 31.2 |
| `all_tracks_five_eqs_enveloped` | 64 | 4096 | 512 | 1.536 | 6943 | 8356 | 10300 | 10900 | 1.022 | 31.2 |
| `all_tracks_filter_eq_lfo` | 64 | 4096 | 128 | 1.62 | 1646 | 1612 | 1866 | 1873 | 0.7025 | 19.6 |
| `all_tracks_filter_eq_lfo` | 64 | 4096 | 512 | 1.608 | 6635 | 6719 | 7170 | 7117 | 0.6672 | 19.6 |
| `all_tracks_cutoff_lfo` | 64 | 4096 | 128 | 6.829 | 390.5 | 382.1 | 518.7 | 534.2 | 0.2003 | 17.4 |
| `all_tracks_cutoff_lfo` | 64 | 4096 | 512 | 7.069 | 1509 | 1477 | 1763 | 1770 | 0.1659 | 17.4 |
| `sixteen_tracks_cutoff_lfo` | 16 | 1024 | 128 | 28.19 | 94.61 | 92.08 | 129.2 | 131 | 0.04913 | 14.3 |
| `sixteen_tracks_cutoff_lfo` | 16 | 1024 | 512 | 29.05 | 367.2 | 358 | 432.2 | 442 | 0.04144 | 14.3 |
| `all_tracks_volume_lfo` | 64 | 4096 | 128 | 8.455 | 315.4 | 306 | 453 | 458.5 | 0.1719 | 17.4 |
| `all_tracks_volume_lfo` | 64 | 4096 | 512 | 8.581 | 1243 | 1216 | 1541 | 1565 | 0.1467 | 17.4 |
| `all_strips_routed` | 64 | 2816 | 128 | 3.875 | 688.1 | 678.4 | 802.5 | 848.3 | 0.3181 | 19.5 |
| `all_strips_routed` | 64 | 2816 | 512 | 4.034 | 2644 | 2583 | 3139 | 2862 | 0.2683 | 19.5 |
| `all_strips_echoing` | 64 | 3328 | 128 | 7.077 | 376.8 | 369.1 | 490.3 | 493.2 | 0.185 | 89.2 |
| `all_strips_echoing` | 64 | 3328 | 512 | 7.585 | 1406 | 1376 | 1621 | 1636 | 0.1534 | 89.2 |
| `all_strips_keyed` | 64 | 4096 | 128 | 8.599 | 310.1 | 301.5 | 450.8 | 453.1 | 0.1699 | 27.6 |
| `all_strips_keyed` | 64 | 4096 | 512 | 9.204 | 1159 | 1127 | 1417 | 1461 | 0.137 | 27.6 |
| `all_strips_keyed_twice` | 64 | 4096 | 128 | 6.42 | 415.4 | 407 | 557.2 | 568.8 | 0.2133 | 38.4 |
| `all_strips_keyed_twice` | 64 | 4096 | 512 | 6.986 | 1527 | 1499 | 1794 | 1830 | 0.1716 | 38.4 |
| `all_strips_keyed_moving` | 64 | 4096 | 128 | 3.234 | 824.5 | 813.8 | 972.9 | 992.1 | 0.372 | 72.4 |
| `all_strips_keyed_moving` | 64 | 4096 | 512 | 4.714 | 2263 | 2241 | 2552 | 2565 | 0.2405 | 72.4 |
| `all_tracks_arpeggiated` | 64 | 4096 | 128 | 5.713 | 466.8 | 588 | 726.5 | 803.5 | 0.3013 | 18.1 |
| `all_tracks_arpeggiated` | 64 | 4096 | 512 | 5.399 | 1976 | 2254 | 2885 | 2954 | 0.2769 | 18.1 |
| `all_notes_arpeggiated` | 64 | 262144 | 128 | 2.383 | 1119 | 1120 | 1420 | 1550 | 0.5811 | 45.8 |
| `all_notes_arpeggiated` | 64 | 262144 | 512 | 2.251 | 4738 | 4703 | 4936 | 5103 | 0.4784 | 45.8 |
| `all_pitches_arpeggiated` | 64 | 2048 | 128 | 2.314 | 1152 | 1152 | 1457 | 1545 | 0.5794 | 18.0 |
| `all_pitches_arpeggiated` | 64 | 2048 | 512 | 2.2 | 4848 | 4808 | 5035 | 5212 | 0.4886 | 18.0 |
| `all_tracks_mastered` | 64 | 4096 | 128 | 13.37 | 199.5 | 189.7 | 338.9 | 340.5 | 0.1277 | 18.1 |
| `all_tracks_mastered` | 64 | 4096 | 512 | 13.87 | 768.8 | 729.8 | 1040 | 1062 | 0.09955 | 18.1 |
| `all_tracks_mastered_along_the_song` | 64 | 4096 | 128 | 12.42 | 214.8 | 205.5 | 354.6 | 358.1 | 0.1343 | 18.5 |
| `all_tracks_mastered_along_the_song` | 64 | 4096 | 512 | 12.9 | 826.7 | 789.6 | 1087 | 1112 | 0.1043 | 18.5 |
| `all_voices_sampled` | 64 | 2048 | 128 | 1.43 | 1865 | 1812 | 2752 | 3147 | 1.18 | 17.1 |
| `all_voices_sampled` | 64 | 2048 | 512 | 1.45 | 7354 | 7155 | 8079 | 8487 | 0.7956 | 17.1 |
| `all_voices_sampled_two_octaves_up` | 64 | 2048 | 128 | 0.5179 | 5149 | 4873 | 7941 | 11090 | 4.158 | 17.1 |
| `all_voices_sampled_two_octaves_up` | 64 | 2048 | 512 | 0.5191 | 20550 | 20410 | 20790 | 28760 | 2.696 | 17.1 |
| `all_voices_sampled_sixteen_times_fast` | 64 | 2048 | 128 | 0.1514 | 17620 | 16860 | 29430 | 31180 | 11.69 | 17.1 |
| `all_voices_sampled_sixteen_times_fast` | 64 | 2048 | 512 | 0.1517 | 70320 | 68170 | 78900 | 80680 | 7.564 | 17.1 |
| `all_voices_sampled_in_tiny_loops` | 64 | 2048 | 128 | 0.06602 | 40390 | 39510 | 43410 | 43350 | 16.26 | 17.1 |
| `all_voices_sampled_in_tiny_loops` | 64 | 2048 | 512 | 0.06573 | 162300 | 163800 | 166100 | 164900 | 15.46 | 17.1 |
| `all_tracks_striking_pads` | 64 | 65536 | 128 | 1.349 | 1976 | 1845 | 4020 | 4017 | 1.506 | 27.0 |
| `all_tracks_striking_pads` | 64 | 65536 | 512 | 1.367 | 7801 | 7305 | 9480 | 9468 | 0.8876 | 27.0 |
| `all_tracks_striking_racked_pads` | 64 | 65536 | 128 | 1.322 | 2017 | 1889 | 4086 | 4069 | 1.526 | 28.4 |
| `all_tracks_striking_racked_pads` | 64 | 65536 | 512 | 1.346 | 7922 | 7430 | 9619 | 9621 | 0.902 | 28.4 |
| `all_tracks_striking_pads_apart` | 64 | 65536 | 128 | 1.3 | 2051 | 1920 | 4123 | 4135 | 1.551 | 30.4 |
| `all_tracks_striking_pads_apart` | 64 | 65536 | 512 | 1.321 | 8073 | 7592 | 9793 | 9807 | 0.9194 | 30.4 |
| `all_tracks_audio_clips` | 64 | 0 | 128 | 31.25 | 85.34 | 82.42 | 111.9 | 448.3 | 0.1681 | 15.6 |
| `all_tracks_audio_clips` | 64 | 0 | 512 | 34.06 | 313.2 | 301.4 | 670.1 | 670.7 | 0.06288 | 15.6 |
| `all_tracks_audio_clips_two_octaves_up` | 64 | 0 | 128 | 14.14 | 188.6 | 178.1 | 425.5 | 584.1 | 0.219 | 15.7 |
| `all_tracks_audio_clips_two_octaves_up` | 64 | 0 | 512 | 14.69 | 725.9 | 709.1 | 1093 | 1096 | 0.1028 | 15.7 |
| `all_tracks_audio_clips_restarting` | 64 | 0 | 128 | 1.9 | 1403 | 1403 | 1472 | 1494 | 0.5601 | 15.6 |
| `all_tracks_audio_clips_restarting` | 64 | 0 | 512 | 1.924 | 5543 | 5554 | 5757 | 5719 | 0.5362 | 15.6 |
| `all_tracks_warped_clips` | 64 | 0 | 128 | 20.78 | 128.3 | 136.5 | 459.2 | 478.5 | 0.1794 | 15.7 |
| `all_tracks_warped_clips` | 64 | 0 | 512 | 21.67 | 492.3 | 516.5 | 842.5 | 1793 | 0.1681 | 15.7 |
| `all_tracks_warped_clips_two_octaves_up` | 64 | 0 | 128 | 8.974 | 297.1 | 317.5 | 664.3 | 690.5 | 0.2589 | 15.9 |
| `all_tracks_warped_clips_two_octaves_up` | 64 | 0 | 512 | 8.732 | 1222 | 1249 | 2350 | 2614 | 0.245 | 15.9 |
| `all_tracks_warped_clips_resumed` | 64 | 0 | 128 | 9.322 | 286.1 | 136.9 | 137.4 | 1348 | 0.5054 | 15.8 |
| `all_tracks_warped_clips_resumed` | 64 | 0 | 512 | 9.488 | 1124 | 1771 | 477.1 | 1745 | 0.1636 | 15.8 |
| `all_tracks_ringing` | 64 | 4096 | 128 | 0.5845 | 4562 | 4430 | 4927 | 4909 | 1.841 | 51.5 |
| `all_tracks_ringing` | 64 | 4096 | 512 | 0.5923 | 18010 | 17810 | 18300 | 18610 | 1.745 | 51.5 |
| `all_notes_sounding` | 64 | 262144 | 128 | 2.954 | 902.8 | 855.3 | 916.2 | 1181 | 0.4429 | 44.4 |
| `all_notes_sounding` | 64 | 262144 | 512 | 2.72 | 3922 | 4405 | 3449 | 4362 | 0.4089 | 44.4 |
| `all_notes_wrapping` | 64 | 262144 | 128 | 2.792 | 955 | 855.4 | 991.9 | 1547 | 0.5801 | 44.3 |
| `all_notes_wrapping` | 64 | 262144 | 512 | 2.797 | 3814 | 4129 | 3499 | 4082 | 0.3827 | 44.3 |
| `all_notes_looping` | 64 | 262144 | 128 | 3.121 | 854.3 | 838 | 854 | 966 | 0.3623 | 44.6 |
| `all_notes_looping` | 64 | 262144 | 512 | 3.136 | 3401 | 3470 | 3337 | 3454 | 0.3238 | 44.6 |
| `all_notes_looping_fast` | 64 | 262144 | 128 | 3.136 | 850.4 | 843.9 | 892.5 | 1595 | 0.598 | 44.6 |
| `all_notes_looping_fast` | 64 | 262144 | 512 | 3.152 | 3384 | 3343 | 3566 | 4846 | 0.4543 | 44.6 |
| `all_tracks_launched` | 64 | 262144 | 128 | 2.682 | 994.4 | 911.4 | 1082 | 1389 | 0.521 | 44.5 |
| `all_tracks_launched` | 64 | 262144 | 512 | 2.609 | 4088 | 4712 | 3513 | 4663 | 0.4371 | 44.5 |
| `all_tracks_following` | 64 | 262144 | 128 | 2.291 | 1164 | 1158 | 1559 | 2273 | 0.8524 | 44.9 |
| `all_tracks_following` | 64 | 262144 | 512 | 2.301 | 4636 | 4638 | 4933 | 5505 | 0.5161 | 44.9 |
| `all_tracks_in_a_song` | 64 | 25600 | 128 | 2.281 | 1169 | 1172 | 2229 | 2207 | 0.8278 | 70.7 |
| `all_tracks_in_a_song` | 64 | 25600 | 512 | 2.267 | 4705 | 4590 | 5422 | 5872 | 0.5505 | 70.7 |
| `all_notes_resumed` | 64 | 262144 | 128 | 3.133 | 851.1 | 836.9 | 855.1 | 962.6 | 0.361 | 44.3 |
| `all_notes_resumed` | 64 | 262144 | 512 | 3.133 | 3405 | 3471 | 3339 | 3413 | 0.32 | 44.3 |
| `all_notes_waiting` | 64 | 262144 | 128 | 78.98 | 33.76 | 33.62 | 34.71 | 45.29 | 0.01698 | 44.3 |
| `all_notes_waiting` | 64 | 262144 | 512 | 100.2 | 106.4 | 106 | 112.4 | 114.8 | 0.01077 | 44.3 |
| `all_notes_unheard` | 1 | 4096 | 128 | 1358 | 1.964 | 1.958 | 2.042 | 2.5 | 0.0009375 | 15.0 |
| `all_notes_unheard` | 1 | 4096 | 512 | 1531 | 6.965 | 6.958 | 7.125 | 7.542 | 0.0007071 | 15.0 |
| `short_notes_crossing` | 1 | 4096 | 128 | 1.791 | 1489 | 1491 | 1609 | 1605 | 0.6019 | 15.2 |
| `short_notes_crossing` | 1 | 4096 | 512 | 1.799 | 5931 | 6010 | 6155 | 6177 | 0.5791 | 15.2 |
| `all_voices_fm` | 64 | 2048 | 128 | 1.478 | 1804 | 1804 | 1857 | 1876 | 0.7033 | 17.1 |
| `all_voices_fm` | 64 | 2048 | 512 | 1.529 | 6978 | 6949 | 7145 | 7009 | 0.6571 | 17.1 |
| `all_voices_fm_moving` | 64 | 2048 | 128 | 1.196 | 2230 | 2226 | 2275 | 2310 | 0.8664 | 17.3 |
| `all_voices_fm_moving` | 64 | 2048 | 512 | 1.213 | 8793 | 8790 | 8839 | 8847 | 0.8294 | 17.3 |
| `all_voices_wavetable` | 64 | 2048 | 128 | 1.271 | 2098 | 2103 | 2137 | 2166 | 0.8123 | 18.6 |
| `all_voices_wavetable` | 64 | 2048 | 512 | 1.283 | 8317 | 8317 | 8400 | 8387 | 0.7862 | 18.6 |
| `all_voices_wavetable_shaped` | 64 | 2048 | 128 | 1.124 | 2372 | 2375 | 2420 | 2440 | 0.9148 | 18.8 |
| `all_voices_wavetable_shaped` | 64 | 2048 | 512 | 1.135 | 9401 | 9397 | 9490 | 9496 | 0.8902 | 18.8 |
| `all_voices_wavetable_moving` | 64 | 2048 | 128 | 1.038 | 2570 | 2574 | 2620 | 2630 | 0.9861 | 19.0 |
| `all_voices_wavetable_moving` | 64 | 2048 | 512 | 1.045 | 10210 | 10210 | 10300 | 10300 | 0.966 | 19.0 |
| `all_voices_analog` | 64 | 2048 | 128 | 1.117 | 2387 | 2385 | 2437 | 2457 | 0.9214 | 17.0 |
| `all_voices_analog` | 64 | 2048 | 512 | 1.126 | 9474 | 9487 | 9581 | 9554 | 0.8957 | 17.0 |
| `all_voices_analog_ladder` | 64 | 2048 | 128 | 0.7185 | 3712 | 3711 | 3795 | 3822 | 1.433 | 17.5 |
| `all_voices_analog_ladder` | 64 | 2048 | 512 | 0.7252 | 14710 | 14720 | 14920 | 14880 | 1.395 | 17.5 |
| `all_voices_analog_moving` | 64 | 2048 | 128 | 0.5805 | 4594 | 4605 | 4670 | 4686 | 1.757 | 18.1 |
| `all_voices_analog_moving` | 64 | 2048 | 512 | 0.5831 | 18290 | 18260 | 18360 | 18370 | 1.722 | 18.1 |

## 締め切りに間に合わないもの

- `all_tracks_eq_jumping` (128 フレーム): いちばん遅いブロックが 3056 µs で、締め切り 2666.7 µs の 1.146 倍。
- `all_tracks_eq_jumping` (512 フレーム): いちばん遅いブロックが 10680 µs で、締め切り 10666.7 µs の 1.001 倍。
- `all_tracks_five_eqs_enveloped` (128 フレーム): いちばん遅いブロックが 3468 µs で、締め切り 2666.7 µs の 1.301 倍。
- `all_tracks_five_eqs_enveloped` (512 フレーム): いちばん遅いブロックが 10900 µs で、締め切り 10666.7 µs の 1.022 倍。
- `all_voices_sampled` (128 フレーム): いちばん遅いブロックが 3147 µs で、締め切り 2666.7 µs の 1.18 倍。
- `all_voices_sampled_two_octaves_up` (128 フレーム): いちばん遅いブロックが 11090 µs で、締め切り 2666.7 µs の 4.158 倍。
- `all_voices_sampled_two_octaves_up` (512 フレーム): いちばん遅いブロックが 28760 µs で、締め切り 10666.7 µs の 2.696 倍。
- `all_voices_sampled_sixteen_times_fast` (128 フレーム): いちばん遅いブロックが 31180 µs で、締め切り 2666.7 µs の 11.69 倍。
- `all_voices_sampled_sixteen_times_fast` (512 フレーム): いちばん遅いブロックが 80680 µs で、締め切り 10666.7 µs の 7.564 倍。
- `all_voices_sampled_in_tiny_loops` (128 フレーム): いちばん遅いブロックが 43350 µs で、締め切り 2666.7 µs の 16.26 倍。
- `all_voices_sampled_in_tiny_loops` (512 フレーム): いちばん遅いブロックが 164900 µs で、締め切り 10666.7 µs の 15.46 倍。
- `all_tracks_striking_pads` (128 フレーム): いちばん遅いブロックが 4017 µs で、締め切り 2666.7 µs の 1.506 倍。
- `all_tracks_striking_racked_pads` (128 フレーム): いちばん遅いブロックが 4069 µs で、締め切り 2666.7 µs の 1.526 倍。
- `all_tracks_striking_pads_apart` (128 フレーム): いちばん遅いブロックが 4135 µs で、締め切り 2666.7 µs の 1.551 倍。
- `all_tracks_ringing` (128 フレーム): いちばん遅いブロックが 4909 µs で、締め切り 2666.7 µs の 1.841 倍。
- `all_tracks_ringing` (512 フレーム): いちばん遅いブロックが 18610 µs で、締め切り 10666.7 µs の 1.745 倍。
- `all_voices_analog_ladder` (128 フレーム): いちばん遅いブロックが 3822 µs で、締め切り 2666.7 µs の 1.433 倍。
- `all_voices_analog_ladder` (512 フレーム): いちばん遅いブロックが 14880 µs で、締め切り 10666.7 µs の 1.395 倍。
- `all_voices_analog_moving` (128 フレーム): いちばん遅いブロックが 4686 µs で、締め切り 2666.7 µs の 1.757 倍。
- `all_voices_analog_moving` (512 フレーム): いちばん遅いブロックが 18370 µs で、締め切り 10666.7 µs の 1.722 倍。

## 計画を作る時間

`Planner::plan` 1 回の時間 (µs)。アプリでは、編集が通るたびに、`App` の `Mutex` を持ったまま (画面と CLI からの
ほかの依頼を待たせて) 作る。音声スレッドの締め切りとは関係がない (音声スレッドは、できた計画を受け取るだけ)。
どれも、上限の数のトラックで、上限の数のノートが 4 拍のクリップにばらばらの順で散らばるプロジェクト (120 BPM)。

- `plan_scattered_fresh` — いちから作る (長さ 0.0008 拍)。ファイルを開いた直後や、シーンを起動した直後。
- `plan_scattered_gain_edit` — 音量を動かしたあと。クリップのノートは変わっていないので、索引を使い回す
  (ノートの並びが同じ確保 (`Arc`) かどうかだけを見る。ノートは読まない)。
- `plan_tempo_alternating` — テンポを 120 と 180 BPM のあいだで行き来したあと (長さ 0.00005 拍。120 BPM では
  1 フレームより長く、180 BPM では短い)。索引の分かれ方が変わるが、クリップごとに分かれ方の違う索引を 2 つまで
  控えているので、行き来するだけなら作り直さない (worst は、2 つめの分かれ方を初めて作る 1 回)。

| 例 | トラック | ノート | 回数 | median µs | worst µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| `plan_scattered_fresh` | 64 | 262144 | 21 | 12560 | 12890 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 51.12 | 67.96 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 51.75 | 25380 |
| `plan_song_on_one_track` | 1 | 262144 | 21 | 405.6 | 454.3 |
| `plan_song_on_all_tracks` | 64 | 262144 | 21 | 450.9 | 502 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-31",
  "commit": "9200022e",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "load_average": 1.88,
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 14204928,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 736.3,
          "mean_block_us": 3.622,
          "median_block_us": 3.875,
          "p99_block_us": 4.667,
          "worst_block_us": 5.167,
          "worst_block_us_any_run": 22.29,
          "worst_block_load": 0.001938
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 880.8,
          "mean_block_us": 12.11,
          "median_block_us": 12.92,
          "p99_block_us": 15.75,
          "worst_block_us": 15.67,
          "worst_block_us_any_run": 30.38,
          "worst_block_load": 0.001469
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 14188544,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 550.2,
          "mean_block_us": 4.847,
          "median_block_us": 4.875,
          "p99_block_us": 6.125,
          "worst_block_us": 6.208,
          "worst_block_us_any_run": 24.33,
          "worst_block_load": 0.002328
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 622.0,
          "mean_block_us": 17.15,
          "median_block_us": 17.21,
          "p99_block_us": 21.83,
          "worst_block_us": 21.71,
          "worst_block_us_any_run": 41.38,
          "worst_block_load": 0.002035
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 13713408,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2343.0,
          "mean_block_us": 1.138,
          "median_block_us": 1.333,
          "p99_block_us": 1.709,
          "worst_block_us": 2.042,
          "worst_block_us_any_run": 17.71,
          "worst_block_load": 0.0007658
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2948.0,
          "mean_block_us": 3.619,
          "median_block_us": 4.25,
          "p99_block_us": 5.833,
          "worst_block_us": 6.084,
          "worst_block_us_any_run": 22.96,
          "worst_block_load": 0.0005704
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 13713408,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2391.0,
          "mean_block_us": 1.115,
          "median_block_us": 1.375,
          "p99_block_us": 1.541,
          "worst_block_us": 1.958,
          "worst_block_us_any_run": 19.17,
          "worst_block_load": 0.0007343
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3050.0,
          "mean_block_us": 3.497,
          "median_block_us": 4.625,
          "p99_block_us": 5.0,
          "worst_block_us": 5.334,
          "worst_block_us_any_run": 20.21,
          "worst_block_load": 0.0005001
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 13697024,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2364.0,
          "mean_block_us": 1.128,
          "median_block_us": 1.416,
          "p99_block_us": 1.542,
          "worst_block_us": 1.958,
          "worst_block_us_any_run": 18.17,
          "worst_block_load": 0.0007343
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3051.0,
          "mean_block_us": 3.496,
          "median_block_us": 4.625,
          "p99_block_us": 4.917,
          "worst_block_us": 5.25,
          "worst_block_us_any_run": 22.25,
          "worst_block_load": 0.0004922
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 13713408,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1282.0,
          "mean_block_us": 2.081,
          "median_block_us": 2.083,
          "p99_block_us": 2.417,
          "worst_block_us": 2.75,
          "worst_block_us_any_run": 19.46,
          "worst_block_load": 0.001031
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1452.0,
          "mean_block_us": 7.347,
          "median_block_us": 7.292,
          "p99_block_us": 8.708,
          "worst_block_us": 8.917,
          "worst_block_us_any_run": 23.46,
          "worst_block_load": 0.000836
        }
      ]
    },
    {
      "name": "solo_fm",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -13.98,
      "peak_rss_bytes": 13811712,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1899.0,
          "mean_block_us": 1.404,
          "median_block_us": 1.875,
          "p99_block_us": 2.042,
          "worst_block_us": 2.5,
          "worst_block_us_any_run": 20.08,
          "worst_block_load": 0.0009375
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2267.0,
          "mean_block_us": 4.705,
          "median_block_us": 6.542,
          "p99_block_us": 7.125,
          "worst_block_us": 7.416,
          "worst_block_us_any_run": 23.04,
          "worst_block_load": 0.0006953
        }
      ]
    },
    {
      "name": "solo_wavetable",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -13.0,
      "peak_rss_bytes": 15106048,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1776.0,
          "mean_block_us": 1.502,
          "median_block_us": 2.042,
          "p99_block_us": 2.209,
          "worst_block_us": 2.667,
          "worst_block_us_any_run": 18.88,
          "worst_block_load": 0.001
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2096.0,
          "mean_block_us": 5.089,
          "median_block_us": 7.25,
          "p99_block_us": 7.875,
          "worst_block_us": 8.291,
          "worst_block_us_any_run": 24.79,
          "worst_block_load": 0.0007773
        }
      ]
    },
    {
      "name": "solo_analog",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -13.98,
      "peak_rss_bytes": 13713408,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 806.8,
          "mean_block_us": 3.305,
          "median_block_us": 5.333,
          "p99_block_us": 5.5,
          "worst_block_us": 6.0,
          "worst_block_us_any_run": 24.92,
          "worst_block_load": 0.00225
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 876.9,
          "mean_block_us": 12.16,
          "median_block_us": 20.08,
          "p99_block_us": 20.75,
          "worst_block_us": 21.08,
          "worst_block_us_any_run": 42.08,
          "worst_block_load": 0.001977
        }
      ]
    },
    {
      "name": "demo_eq_saturator",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 3.532,
      "peak_rss_bytes": 14270464,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 89.43,
          "mean_block_us": 29.82,
          "median_block_us": 29.75,
          "p99_block_us": 32.79,
          "worst_block_us": 37.75,
          "worst_block_us_any_run": 58.08,
          "worst_block_load": 0.01416
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 90.49,
          "mean_block_us": 117.9,
          "median_block_us": 117.6,
          "p99_block_us": 129.4,
          "worst_block_us": 128.8,
          "worst_block_us_any_run": 163.2,
          "worst_block_load": 0.01207
        }
      ]
    },
    {
      "name": "demo_delay_reverb",
      "tracks": 7,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -2.452,
      "peak_rss_bytes": 19120128,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 194.9,
          "mean_block_us": 13.68,
          "median_block_us": 13.62,
          "p99_block_us": 14.96,
          "worst_block_us": 17.25,
          "worst_block_us_any_run": 37.62,
          "worst_block_load": 0.006469
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 206.3,
          "mean_block_us": 51.7,
          "median_block_us": 51.54,
          "p99_block_us": 56.25,
          "worst_block_us": 55.92,
          "worst_block_us_any_run": 79.25,
          "worst_block_load": 0.005242
        }
      ]
    },
    {
      "name": "demo_chorus",
      "tracks": 7,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.02,
      "peak_rss_bytes": 14155776,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 193.2,
          "mean_block_us": 13.8,
          "median_block_us": 12.5,
          "p99_block_us": 18.88,
          "worst_block_us": 18.83,
          "worst_block_us_any_run": 46.75,
          "worst_block_load": 0.007062
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 204.9,
          "mean_block_us": 52.05,
          "median_block_us": 47.04,
          "p99_block_us": 70.92,
          "worst_block_us": 70.29,
          "worst_block_us_any_run": 91.42,
          "worst_block_load": 0.00659
        }
      ]
    },
    {
      "name": "demo_compressor_limiter",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -3.137,
      "peak_rss_bytes": 14270464,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 233.0,
          "mean_block_us": 11.44,
          "median_block_us": 11.67,
          "p99_block_us": 13.25,
          "worst_block_us": 12.83,
          "worst_block_us_any_run": 40.21,
          "worst_block_load": 0.004812
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 261.5,
          "mean_block_us": 40.79,
          "median_block_us": 42.04,
          "p99_block_us": 46.83,
          "worst_block_us": 46.5,
          "worst_block_us_any_run": 69.83,
          "worst_block_load": 0.004359
        }
      ]
    },
    {
      "name": "demo_note_devices",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -0.8099,
      "peak_rss_bytes": 14270464,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 665.4,
          "mean_block_us": 4.008,
          "median_block_us": 4.125,
          "p99_block_us": 5.292,
          "worst_block_us": 6.125,
          "worst_block_us_any_run": 21.38,
          "worst_block_load": 0.002297
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 778.3,
          "mean_block_us": 13.71,
          "median_block_us": 14.21,
          "p99_block_us": 18.21,
          "worst_block_us": 18.12,
          "worst_block_us_any_run": 54.88,
          "worst_block_load": 0.001699
        }
      ]
    },
    {
      "name": "demo_master_chain",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.0,
      "peak_rss_bytes": 14794752,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 211.8,
          "mean_block_us": 12.59,
          "median_block_us": 12.71,
          "p99_block_us": 14.12,
          "worst_block_us": 14.12,
          "worst_block_us_any_run": 35.17,
          "worst_block_load": 0.005297
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 224.4,
          "mean_block_us": 47.53,
          "median_block_us": 48.08,
          "p99_block_us": 53.79,
          "worst_block_us": 52.38,
          "worst_block_us_any_run": 78.83,
          "worst_block_load": 0.00491
        }
      ]
    },
    {
      "name": "demo_envelopes",
      "tracks": 7,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 4.055,
      "peak_rss_bytes": 16138240,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 79.98,
          "mean_block_us": 33.34,
          "median_block_us": 34.25,
          "p99_block_us": 38.21,
          "worst_block_us": 45.75,
          "worst_block_us_any_run": 72.58,
          "worst_block_load": 0.01716
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 82.77,
          "mean_block_us": 128.9,
          "median_block_us": 132.2,
          "p99_block_us": 148.1,
          "worst_block_us": 148.7,
          "worst_block_us_any_run": 184.0,
          "worst_block_load": 0.01394
        }
      ]
    },
    {
      "name": "demo_racks",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 0.0,
      "peak_rss_bytes": 15073280,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 132.1,
          "mean_block_us": 20.19,
          "median_block_us": 21.08,
          "p99_block_us": 23.25,
          "worst_block_us": 24.21,
          "worst_block_us_any_run": 45.29,
          "worst_block_load": 0.009078
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 135.1,
          "mean_block_us": 78.97,
          "median_block_us": 81.71,
          "p99_block_us": 90.54,
          "worst_block_us": 87.54,
          "worst_block_us_any_run": 122.2,
          "worst_block_load": 0.008207
        }
      ]
    },
    {
      "name": "sampler_riff",
      "tracks": 3,
      "notes": 13,
      "audio_seconds": 2.048,
      "peak_db": -2.152,
      "peak_rss_bytes": 13729792,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 531.5,
          "mean_block_us": 5.017,
          "median_block_us": 4.375,
          "p99_block_us": 13.0,
          "worst_block_us": 13.58,
          "worst_block_us_any_run": 32.54,
          "worst_block_load": 0.005094
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 604.4,
          "mean_block_us": 17.65,
          "median_block_us": 15.96,
          "p99_block_us": 45.25,
          "worst_block_us": 45.96,
          "worst_block_us_any_run": 64.12,
          "worst_block_load": 0.004309
        }
      ]
    },
    {
      "name": "drum_kit",
      "tracks": 1,
      "notes": 9,
      "audio_seconds": 2.048,
      "peak_db": -1.715,
      "peak_rss_bytes": 13811712,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1074.0,
          "mean_block_us": 2.483,
          "median_block_us": 2.542,
          "p99_block_us": 3.792,
          "worst_block_us": 5.459,
          "worst_block_us_any_run": 21.75,
          "worst_block_load": 0.002047
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1204.0,
          "mean_block_us": 8.858,
          "median_block_us": 9.167,
          "p99_block_us": 11.79,
          "worst_block_us": 13.88,
          "worst_block_us_any_run": 28.83,
          "worst_block_load": 0.001301
        }
      ]
    },
    {
      "name": "drum_exits",
      "tracks": 1,
      "notes": 9,
      "audio_seconds": 2.048,
      "peak_db": -1.715,
      "peak_rss_bytes": 13795328,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 520.8,
          "mean_block_us": 5.121,
          "median_block_us": 3.542,
          "p99_block_us": 8.833,
          "worst_block_us": 10.29,
          "worst_block_us_any_run": 29.04,
          "worst_block_load": 0.00386
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 545.6,
          "mean_block_us": 19.55,
          "median_block_us": 13.29,
          "p99_block_us": 32.79,
          "worst_block_us": 33.75,
          "worst_block_us_any_run": 62.46,
          "worst_block_load": 0.003164
        }
      ]
    },
    {
      "name": "choked_hats",
      "tracks": 1,
      "notes": 11,
      "audio_seconds": 2.048,
      "peak_db": 2.546,
      "peak_rss_bytes": 13697024,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1158.0,
          "mean_block_us": 2.303,
          "median_block_us": 2.0,
          "p99_block_us": 4.042,
          "worst_block_us": 5.416,
          "worst_block_us_any_run": 21.83,
          "worst_block_load": 0.002031
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1313.0,
          "mean_block_us": 8.124,
          "median_block_us": 7.125,
          "p99_block_us": 14.5,
          "worst_block_us": 14.12,
          "worst_block_us_any_run": 28.42,
          "worst_block_load": 0.001324
        }
      ]
    },
    {
      "name": "audio_loops",
      "tracks": 3,
      "notes": 0,
      "audio_seconds": 2.048,
      "peak_db": 4.577,
      "peak_rss_bytes": 13811712,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 392.7,
          "mean_block_us": 6.791,
          "median_block_us": 4.5,
          "p99_block_us": 17.17,
          "worst_block_us": 18.29,
          "worst_block_us_any_run": 34.12,
          "worst_block_load": 0.00686
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 417.3,
          "mean_block_us": 25.56,
          "median_block_us": 16.54,
          "p99_block_us": 55.08,
          "worst_block_us": 67.46,
          "worst_block_us_any_run": 78.83,
          "worst_block_load": 0.006324
        }
      ]
    },
    {
      "name": "audio_warped",
      "tracks": 3,
      "notes": 0,
      "audio_seconds": 2.048,
      "peak_db": 4.813,
      "peak_rss_bytes": 13860864,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 553.9,
          "mean_block_us": 4.815,
          "median_block_us": 4.5,
          "p99_block_us": 12.71,
          "worst_block_us": 13.29,
          "worst_block_us_any_run": 35.83,
          "worst_block_load": 0.004985
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 618.4,
          "mean_block_us": 17.25,
          "median_block_us": 16.88,
          "p99_block_us": 27.62,
          "worst_block_us": 41.83,
          "worst_block_us_any_run": 49.0,
          "worst_block_load": 0.003922
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 17580032,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 14.1,
          "mean_block_us": 189.1,
          "median_block_us": 179.9,
          "p99_block_us": 327.8,
          "worst_block_us": 331.0,
          "worst_block_us_any_run": 361.8,
          "worst_block_load": 0.1241
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 14.77,
          "mean_block_us": 722.2,
          "median_block_us": 687.4,
          "p99_block_us": 965.8,
          "worst_block_us": 1013.0,
          "worst_block_us_any_run": 1117.0,
          "worst_block_load": 0.09499
        }
      ]
    },
    {
      "name": "all_tracks_eq_saturator",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.11,
      "peak_rss_bytes": 19169280,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.132,
          "mean_block_us": 851.3,
          "median_block_us": 828.5,
          "p99_block_us": 1026.0,
          "worst_block_us": 1045.0,
          "worst_block_us_any_run": 1243.0,
          "worst_block_load": 0.3918
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.03,
          "mean_block_us": 3520.0,
          "median_block_us": 3547.0,
          "p99_block_us": 4034.0,
          "worst_block_us": 3698.0,
          "worst_block_us_any_run": 4231.0,
          "worst_block_load": 0.3467
        }
      ]
    },
    {
      "name": "all_tracks_racked",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": 20.62,
      "peak_rss_bytes": 26918912,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.745,
          "mean_block_us": 971.5,
          "median_block_us": 946.2,
          "p99_block_us": 1151.0,
          "worst_block_us": 1106.0,
          "worst_block_us_any_run": 1344.0,
          "worst_block_load": 0.4149
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.692,
          "mean_block_us": 3962.0,
          "median_block_us": 3904.0,
          "p99_block_us": 4486.0,
          "worst_block_us": 4464.0,
          "worst_block_us_any_run": 4686.0,
          "worst_block_load": 0.4185
        }
      ]
    },
    {
      "name": "all_tracks_eq_moving",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.12,
      "peak_rss_bytes": 28770304,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.83,
          "mean_block_us": 1457.0,
          "median_block_us": 1423.0,
          "p99_block_us": 1657.0,
          "worst_block_us": 1657.0,
          "worst_block_us_any_run": 1764.0,
          "worst_block_load": 0.6213
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.967,
          "mean_block_us": 5422.0,
          "median_block_us": 5348.0,
          "p99_block_us": 6042.0,
          "worst_block_us": 5986.0,
          "worst_block_us_any_run": 6370.0,
          "worst_block_load": 0.5611
        }
      ]
    },
    {
      "name": "all_tracks_eq_enveloped",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.44,
      "peak_rss_bytes": 37601280,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.498,
          "mean_block_us": 1780.0,
          "median_block_us": 1751.0,
          "p99_block_us": 2014.0,
          "worst_block_us": 2310.0,
          "worst_block_us_any_run": 5493.0,
          "worst_block_load": 0.8663
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.457,
          "mean_block_us": 7319.0,
          "median_block_us": 7281.0,
          "p99_block_us": 7927.0,
          "worst_block_us": 8094.0,
          "worst_block_us_any_run": 9088.0,
          "worst_block_load": 0.7588
        }
      ]
    },
    {
      "name": "all_tracks_eq_jumping",
      "tracks": 64,
      "notes": 256,
      "audio_seconds": 2.048,
      "peak_db": -19.41,
      "peak_rss_bytes": 57491456,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.074,
          "mean_block_us": 2484.0,
          "median_block_us": 2453.0,
          "p99_block_us": 2984.0,
          "worst_block_us": 3056.0,
          "worst_block_us_any_run": 3811.0,
          "worst_block_load": 1.146
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.109,
          "mean_block_us": 9615.0,
          "median_block_us": 9544.0,
          "p99_block_us": 11010.0,
          "worst_block_us": 10680.0,
          "worst_block_us_any_run": 11890.0,
          "worst_block_load": 1.001
        }
      ]
    },
    {
      "name": "all_tracks_five_eqs_enveloped",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 32751616,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.516,
          "mean_block_us": 1760.0,
          "median_block_us": 2110.0,
          "p99_block_us": 2302.0,
          "worst_block_us": 3468.0,
          "worst_block_us_any_run": 4105.0,
          "worst_block_load": 1.301
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.536,
          "mean_block_us": 6943.0,
          "median_block_us": 8356.0,
          "p99_block_us": 10300.0,
          "worst_block_us": 10900.0,
          "worst_block_us_any_run": 12550.0,
          "worst_block_load": 1.022
        }
      ]
    },
    {
      "name": "all_tracks_filter_eq_lfo",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.16,
      "peak_rss_bytes": 20561920,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.62,
          "mean_block_us": 1646.0,
          "median_block_us": 1612.0,
          "p99_block_us": 1866.0,
          "worst_block_us": 1873.0,
          "worst_block_us_any_run": 2063.0,
          "worst_block_load": 0.7025
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.608,
          "mean_block_us": 6635.0,
          "median_block_us": 6719.0,
          "p99_block_us": 7170.0,
          "worst_block_us": 7117.0,
          "worst_block_us_any_run": 7617.0,
          "worst_block_load": 0.6672
        }
      ]
    },
    {
      "name": "all_tracks_cutoff_lfo",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.54,
      "peak_rss_bytes": 18235392,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6.829,
          "mean_block_us": 390.5,
          "median_block_us": 382.1,
          "p99_block_us": 518.7,
          "worst_block_us": 534.2,
          "worst_block_us_any_run": 571.3,
          "worst_block_load": 0.2003
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 7.069,
          "mean_block_us": 1509.0,
          "median_block_us": 1477.0,
          "p99_block_us": 1763.0,
          "worst_block_us": 1770.0,
          "worst_block_us_any_run": 1883.0,
          "worst_block_load": 0.1659
        }
      ]
    },
    {
      "name": "sixteen_tracks_cutoff_lfo",
      "tracks": 16,
      "notes": 1024,
      "audio_seconds": 2.048,
      "peak_db": -29.02,
      "peak_rss_bytes": 14958592,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 28.19,
          "mean_block_us": 94.61,
          "median_block_us": 92.08,
          "p99_block_us": 129.2,
          "worst_block_us": 131.0,
          "worst_block_us_any_run": 160.7,
          "worst_block_load": 0.04913
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 29.05,
          "mean_block_us": 367.2,
          "median_block_us": 358.0,
          "p99_block_us": 432.2,
          "worst_block_us": 442.0,
          "worst_block_us_any_run": 469.3,
          "worst_block_load": 0.04144
        }
      ]
    },
    {
      "name": "all_tracks_volume_lfo",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -15.37,
      "peak_rss_bytes": 18219008,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 8.455,
          "mean_block_us": 315.4,
          "median_block_us": 306.0,
          "p99_block_us": 453.0,
          "worst_block_us": 458.5,
          "worst_block_us_any_run": 505.7,
          "worst_block_load": 0.1719
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 8.581,
          "mean_block_us": 1243.0,
          "median_block_us": 1216.0,
          "p99_block_us": 1541.0,
          "worst_block_us": 1565.0,
          "worst_block_us_any_run": 1688.0,
          "worst_block_load": 0.1467
        }
      ]
    },
    {
      "name": "all_strips_routed",
      "tracks": 64,
      "notes": 2816,
      "audio_seconds": 2.048,
      "peak_db": -0.8007,
      "peak_rss_bytes": 20463616,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.875,
          "mean_block_us": 688.1,
          "median_block_us": 678.4,
          "p99_block_us": 802.5,
          "worst_block_us": 848.3,
          "worst_block_us_any_run": 1082.0,
          "worst_block_load": 0.3181
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4.034,
          "mean_block_us": 2644.0,
          "median_block_us": 2583.0,
          "p99_block_us": 3139.0,
          "worst_block_us": 2862.0,
          "worst_block_us_any_run": 3491.0,
          "worst_block_load": 0.2683
        }
      ]
    },
    {
      "name": "all_strips_echoing",
      "tracks": 64,
      "notes": 3328,
      "audio_seconds": 2.048,
      "peak_db": -21.19,
      "peak_rss_bytes": 93569024,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 7.077,
          "mean_block_us": 376.8,
          "median_block_us": 369.1,
          "p99_block_us": 490.3,
          "worst_block_us": 493.2,
          "worst_block_us_any_run": 529.0,
          "worst_block_load": 0.185
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 7.585,
          "mean_block_us": 1406.0,
          "median_block_us": 1376.0,
          "p99_block_us": 1621.0,
          "worst_block_us": 1636.0,
          "worst_block_us_any_run": 1770.0,
          "worst_block_load": 0.1534
        }
      ]
    },
    {
      "name": "all_strips_keyed",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -21.01,
      "peak_rss_bytes": 28917760,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 8.599,
          "mean_block_us": 310.1,
          "median_block_us": 301.5,
          "p99_block_us": 450.8,
          "worst_block_us": 453.1,
          "worst_block_us_any_run": 497.1,
          "worst_block_load": 0.1699
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9.204,
          "mean_block_us": 1159.0,
          "median_block_us": 1127.0,
          "p99_block_us": 1417.0,
          "worst_block_us": 1461.0,
          "worst_block_us_any_run": 1549.0,
          "worst_block_load": 0.137
        }
      ]
    },
    {
      "name": "all_strips_keyed_twice",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -21.03,
      "peak_rss_bytes": 40255488,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6.42,
          "mean_block_us": 415.4,
          "median_block_us": 407.0,
          "p99_block_us": 557.2,
          "worst_block_us": 568.8,
          "worst_block_us_any_run": 604.1,
          "worst_block_load": 0.2133
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6.986,
          "mean_block_us": 1527.0,
          "median_block_us": 1499.0,
          "p99_block_us": 1794.0,
          "worst_block_us": 1830.0,
          "worst_block_us_any_run": 4042.0,
          "worst_block_load": 0.1716
        }
      ]
    },
    {
      "name": "all_strips_keyed_moving",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -21.03,
      "peak_rss_bytes": 75956224,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.234,
          "mean_block_us": 824.5,
          "median_block_us": 813.8,
          "p99_block_us": 972.9,
          "worst_block_us": 992.1,
          "worst_block_us_any_run": 1175.0,
          "worst_block_load": 0.372
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4.714,
          "mean_block_us": 2263.0,
          "median_block_us": 2241.0,
          "p99_block_us": 2552.0,
          "worst_block_us": 2565.0,
          "worst_block_us_any_run": 2809.0,
          "worst_block_load": 0.2405
        }
      ]
    },
    {
      "name": "all_tracks_arpeggiated",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 0.3413,
      "peak_db": -19.02,
      "peak_rss_bytes": 19021824,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5.713,
          "mean_block_us": 466.8,
          "median_block_us": 588.0,
          "p99_block_us": 726.5,
          "worst_block_us": 803.5,
          "worst_block_us_any_run": 879.7,
          "worst_block_load": 0.3013
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5.399,
          "mean_block_us": 1976.0,
          "median_block_us": 2254.0,
          "p99_block_us": 2885.0,
          "worst_block_us": 2954.0,
          "worst_block_us_any_run": 3238.0,
          "worst_block_load": 0.2769
        }
      ]
    },
    {
      "name": "all_notes_arpeggiated",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.3413,
      "peak_db": -19.28,
      "peak_rss_bytes": 48070656,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.383,
          "mean_block_us": 1119.0,
          "median_block_us": 1120.0,
          "p99_block_us": 1420.0,
          "worst_block_us": 1550.0,
          "worst_block_us_any_run": 1642.0,
          "worst_block_load": 0.5811
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.251,
          "mean_block_us": 4738.0,
          "median_block_us": 4703.0,
          "p99_block_us": 4936.0,
          "worst_block_us": 5103.0,
          "worst_block_us_any_run": 5363.0,
          "worst_block_load": 0.4784
        }
      ]
    },
    {
      "name": "all_pitches_arpeggiated",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.3413,
      "peak_db": -13.11,
      "peak_rss_bytes": 18841600,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.314,
          "mean_block_us": 1152.0,
          "median_block_us": 1152.0,
          "p99_block_us": 1457.0,
          "worst_block_us": 1545.0,
          "worst_block_us_any_run": 1627.0,
          "worst_block_load": 0.5794
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.2,
          "mean_block_us": 4848.0,
          "median_block_us": 4808.0,
          "p99_block_us": 5035.0,
          "worst_block_us": 5212.0,
          "worst_block_us_any_run": 5500.0,
          "worst_block_load": 0.4886
        }
      ]
    },
    {
      "name": "all_tracks_mastered",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -12.84,
      "peak_rss_bytes": 18956288,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 13.37,
          "mean_block_us": 199.5,
          "median_block_us": 189.7,
          "p99_block_us": 338.9,
          "worst_block_us": 340.5,
          "worst_block_us_any_run": 366.8,
          "worst_block_load": 0.1277
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 13.87,
          "mean_block_us": 768.8,
          "median_block_us": 729.8,
          "p99_block_us": 1040.0,
          "worst_block_us": 1062.0,
          "worst_block_us_any_run": 1147.0,
          "worst_block_load": 0.09955
        }
      ]
    },
    {
      "name": "all_tracks_mastered_along_the_song",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -8.04,
      "peak_rss_bytes": 19365888,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 12.42,
          "mean_block_us": 214.8,
          "median_block_us": 205.5,
          "p99_block_us": 354.6,
          "worst_block_us": 358.1,
          "worst_block_us_any_run": 413.7,
          "worst_block_load": 0.1343
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 12.9,
          "mean_block_us": 826.7,
          "median_block_us": 789.6,
          "p99_block_us": 1087.0,
          "worst_block_us": 1112.0,
          "worst_block_us_any_run": 1219.0,
          "worst_block_load": 0.1043
        }
      ]
    },
    {
      "name": "all_voices_sampled",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -21.14,
      "peak_rss_bytes": 17891328,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.43,
          "mean_block_us": 1865.0,
          "median_block_us": 1812.0,
          "p99_block_us": 2752.0,
          "worst_block_us": 3147.0,
          "worst_block_us_any_run": 3474.0,
          "worst_block_load": 1.18
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.45,
          "mean_block_us": 7354.0,
          "median_block_us": 7155.0,
          "p99_block_us": 8079.0,
          "worst_block_us": 8487.0,
          "worst_block_us_any_run": 8651.0,
          "worst_block_load": 0.7956
        }
      ]
    },
    {
      "name": "all_voices_sampled_two_octaves_up",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -21.15,
      "peak_rss_bytes": 17891328,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.5179,
          "mean_block_us": 5149.0,
          "median_block_us": 4873.0,
          "p99_block_us": 7941.0,
          "worst_block_us": 11090.0,
          "worst_block_us_any_run": 11450.0,
          "worst_block_load": 4.158
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.5191,
          "mean_block_us": 20550.0,
          "median_block_us": 20410.0,
          "p99_block_us": 20790.0,
          "worst_block_us": 28760.0,
          "worst_block_us_any_run": 29190.0,
          "worst_block_load": 2.696
        }
      ]
    },
    {
      "name": "all_voices_sampled_sixteen_times_fast",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.08533,
      "peak_db": -21.16,
      "peak_rss_bytes": 17891328,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.1514,
          "mean_block_us": 17620.0,
          "median_block_us": 16860.0,
          "p99_block_us": 29430.0,
          "worst_block_us": 31180.0,
          "worst_block_us_any_run": 31730.0,
          "worst_block_load": 11.69
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.1517,
          "mean_block_us": 70320.0,
          "median_block_us": 68170.0,
          "p99_block_us": 78900.0,
          "worst_block_us": 80680.0,
          "worst_block_us_any_run": 81820.0,
          "worst_block_load": 7.564
        }
      ]
    },
    {
      "name": "all_voices_sampled_in_tiny_loops",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.08533,
      "peak_db": -22.78,
      "peak_rss_bytes": 17924096,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.06602,
          "mean_block_us": 40390.0,
          "median_block_us": 39510.0,
          "p99_block_us": 43410.0,
          "worst_block_us": 43350.0,
          "worst_block_us_any_run": 47190.0,
          "worst_block_load": 16.26
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.06573,
          "mean_block_us": 162300.0,
          "median_block_us": 163800.0,
          "p99_block_us": 166100.0,
          "worst_block_us": 164900.0,
          "worst_block_us_any_run": 183800.0,
          "worst_block_load": 15.46
        }
      ]
    },
    {
      "name": "all_tracks_striking_pads",
      "tracks": 64,
      "notes": 65536,
      "audio_seconds": 0.1707,
      "peak_db": -21.15,
      "peak_rss_bytes": 28360704,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.349,
          "mean_block_us": 1976.0,
          "median_block_us": 1845.0,
          "p99_block_us": 4020.0,
          "worst_block_us": 4017.0,
          "worst_block_us_any_run": 4203.0,
          "worst_block_load": 1.506
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.367,
          "mean_block_us": 7801.0,
          "median_block_us": 7305.0,
          "p99_block_us": 9480.0,
          "worst_block_us": 9468.0,
          "worst_block_us_any_run": 9681.0,
          "worst_block_load": 0.8876
        }
      ]
    },
    {
      "name": "all_tracks_striking_racked_pads",
      "tracks": 64,
      "notes": 65536,
      "audio_seconds": 0.1707,
      "peak_db": -21.13,
      "peak_rss_bytes": 29769728,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.322,
          "mean_block_us": 2017.0,
          "median_block_us": 1889.0,
          "p99_block_us": 4086.0,
          "worst_block_us": 4069.0,
          "worst_block_us_any_run": 4292.0,
          "worst_block_load": 1.526
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.346,
          "mean_block_us": 7922.0,
          "median_block_us": 7430.0,
          "p99_block_us": 9619.0,
          "worst_block_us": 9621.0,
          "worst_block_us_any_run": 10000.0,
          "worst_block_load": 0.902
        }
      ]
    },
    {
      "name": "all_tracks_striking_pads_apart",
      "tracks": 64,
      "notes": 65536,
      "audio_seconds": 0.1707,
      "peak_db": -21.15,
      "peak_rss_bytes": 31899648,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.3,
          "mean_block_us": 2051.0,
          "median_block_us": 1920.0,
          "p99_block_us": 4123.0,
          "worst_block_us": 4135.0,
          "worst_block_us_any_run": 4311.0,
          "worst_block_load": 1.551
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.321,
          "mean_block_us": 8073.0,
          "median_block_us": 7592.0,
          "p99_block_us": 9793.0,
          "worst_block_us": 9807.0,
          "worst_block_us_any_run": 10010.0,
          "worst_block_load": 0.9194
        }
      ]
    },
    {
      "name": "all_tracks_audio_clips",
      "tracks": 64,
      "notes": 0,
      "audio_seconds": 2.048,
      "peak_db": 34.32,
      "peak_rss_bytes": 16400384,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 31.25,
          "mean_block_us": 85.34,
          "median_block_us": 82.42,
          "p99_block_us": 111.9,
          "worst_block_us": 448.3,
          "worst_block_us_any_run": 475.6,
          "worst_block_load": 0.1681
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 34.06,
          "mean_block_us": 313.2,
          "median_block_us": 301.4,
          "p99_block_us": 670.1,
          "worst_block_us": 670.7,
          "worst_block_us_any_run": 699.6,
          "worst_block_load": 0.06288
        }
      ]
    },
    {
      "name": "all_tracks_audio_clips_two_octaves_up",
      "tracks": 64,
      "notes": 0,
      "audio_seconds": 2.048,
      "peak_db": 32.6,
      "peak_rss_bytes": 16433152,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 14.14,
          "mean_block_us": 188.6,
          "median_block_us": 178.1,
          "p99_block_us": 425.5,
          "worst_block_us": 584.1,
          "worst_block_us_any_run": 617.3,
          "worst_block_load": 0.219
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 14.69,
          "mean_block_us": 725.9,
          "median_block_us": 709.1,
          "p99_block_us": 1093.0,
          "worst_block_us": 1096.0,
          "worst_block_us_any_run": 1143.0,
          "worst_block_load": 0.1028
        }
      ]
    },
    {
      "name": "all_tracks_audio_clips_restarting",
      "tracks": 64,
      "notes": 0,
      "audio_seconds": 2.048,
      "peak_db": 30.76,
      "peak_rss_bytes": 16351232,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.9,
          "mean_block_us": 1403.0,
          "median_block_us": 1403.0,
          "p99_block_us": 1472.0,
          "worst_block_us": 1494.0,
          "worst_block_us_any_run": 1672.0,
          "worst_block_load": 0.5601
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.924,
          "mean_block_us": 5543.0,
          "median_block_us": 5554.0,
          "p99_block_us": 5757.0,
          "worst_block_us": 5719.0,
          "worst_block_us_any_run": 5992.0,
          "worst_block_load": 0.5362
        }
      ]
    },
    {
      "name": "all_tracks_warped_clips",
      "tracks": 64,
      "notes": 0,
      "audio_seconds": 1.365,
      "peak_db": 34.32,
      "peak_rss_bytes": 16498688,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 20.78,
          "mean_block_us": 128.3,
          "median_block_us": 136.5,
          "p99_block_us": 459.2,
          "worst_block_us": 478.5,
          "worst_block_us_any_run": 1105.0,
          "worst_block_load": 0.1794
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 21.67,
          "mean_block_us": 492.3,
          "median_block_us": 516.5,
          "p99_block_us": 842.5,
          "worst_block_us": 1793.0,
          "worst_block_us_any_run": 1877.0,
          "worst_block_load": 0.1681
        }
      ]
    },
    {
      "name": "all_tracks_warped_clips_two_octaves_up",
      "tracks": 64,
      "notes": 0,
      "audio_seconds": 1.365,
      "peak_db": 32.6,
      "peak_rss_bytes": 16678912,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 8.974,
          "mean_block_us": 297.1,
          "median_block_us": 317.5,
          "p99_block_us": 664.3,
          "worst_block_us": 690.5,
          "worst_block_us_any_run": 724.8,
          "worst_block_load": 0.2589
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 8.732,
          "mean_block_us": 1222.0,
          "median_block_us": 1249.0,
          "p99_block_us": 2350.0,
          "worst_block_us": 2614.0,
          "worst_block_us_any_run": 3170.0,
          "worst_block_load": 0.245
        }
      ]
    },
    {
      "name": "all_tracks_warped_clips_resumed",
      "tracks": 64,
      "notes": 0,
      "audio_seconds": 0.02133,
      "peak_db": 24.43,
      "peak_rss_bytes": 16613376,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 9.322,
          "mean_block_us": 286.1,
          "median_block_us": 136.9,
          "p99_block_us": 137.4,
          "worst_block_us": 1348.0,
          "worst_block_us_any_run": 1429.0,
          "worst_block_load": 0.5054
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9.488,
          "mean_block_us": 1124.0,
          "median_block_us": 1771.0,
          "p99_block_us": 477.1,
          "worst_block_us": 1745.0,
          "worst_block_us_any_run": 1805.0,
          "worst_block_load": 0.1636
        }
      ]
    },
    {
      "name": "all_tracks_ringing",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": 15.48,
      "peak_rss_bytes": 53968896,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.5845,
          "mean_block_us": 4562.0,
          "median_block_us": 4430.0,
          "p99_block_us": 4927.0,
          "worst_block_us": 4909.0,
          "worst_block_us_any_run": 5592.0,
          "worst_block_load": 1.841
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.5923,
          "mean_block_us": 18010.0,
          "median_block_us": 17810.0,
          "p99_block_us": 18300.0,
          "worst_block_us": 18610.0,
          "worst_block_us_any_run": 22530.0,
          "worst_block_load": 1.745
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 46579712,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.954,
          "mean_block_us": 902.8,
          "median_block_us": 855.3,
          "p99_block_us": 916.2,
          "worst_block_us": 1181.0,
          "worst_block_us_any_run": 1263.0,
          "worst_block_load": 0.4429
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.72,
          "mean_block_us": 3922.0,
          "median_block_us": 4405.0,
          "p99_block_us": 3449.0,
          "worst_block_us": 4362.0,
          "worst_block_us_any_run": 4546.0,
          "worst_block_load": 0.4089
        }
      ]
    },
    {
      "name": "all_notes_wrapping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.07,
      "peak_rss_bytes": 46497792,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.792,
          "mean_block_us": 955.0,
          "median_block_us": 855.4,
          "p99_block_us": 991.9,
          "worst_block_us": 1547.0,
          "worst_block_us_any_run": 1628.0,
          "worst_block_load": 0.5801
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.797,
          "mean_block_us": 3814.0,
          "median_block_us": 4129.0,
          "p99_block_us": 3499.0,
          "worst_block_us": 4082.0,
          "worst_block_us_any_run": 4622.0,
          "worst_block_load": 0.3827
        }
      ]
    },
    {
      "name": "all_notes_looping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -20.76,
      "peak_rss_bytes": 46792704,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.121,
          "mean_block_us": 854.3,
          "median_block_us": 838.0,
          "p99_block_us": 854.0,
          "worst_block_us": 966.0,
          "worst_block_us_any_run": 1111.0,
          "worst_block_load": 0.3623
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.136,
          "mean_block_us": 3401.0,
          "median_block_us": 3470.0,
          "p99_block_us": 3337.0,
          "worst_block_us": 3454.0,
          "worst_block_us_any_run": 3667.0,
          "worst_block_load": 0.3238
        }
      ]
    },
    {
      "name": "all_notes_looping_fast",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 1.365,
      "peak_db": -19.37,
      "peak_rss_bytes": 46759936,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.136,
          "mean_block_us": 850.4,
          "median_block_us": 843.9,
          "p99_block_us": 892.5,
          "worst_block_us": 1595.0,
          "worst_block_us_any_run": 2042.0,
          "worst_block_load": 0.598
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.152,
          "mean_block_us": 3384.0,
          "median_block_us": 3343.0,
          "p99_block_us": 3566.0,
          "worst_block_us": 4846.0,
          "worst_block_us_any_run": 7729.0,
          "worst_block_load": 0.4543
        }
      ]
    },
    {
      "name": "all_tracks_launched",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 46710784,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.682,
          "mean_block_us": 994.4,
          "median_block_us": 911.4,
          "p99_block_us": 1082.0,
          "worst_block_us": 1389.0,
          "worst_block_us_any_run": 1448.0,
          "worst_block_load": 0.521
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.609,
          "mean_block_us": 4088.0,
          "median_block_us": 4712.0,
          "p99_block_us": 3513.0,
          "worst_block_us": 4663.0,
          "worst_block_us_any_run": 4802.0,
          "worst_block_load": 0.4371
        }
      ]
    },
    {
      "name": "all_tracks_following",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.1707,
      "peak_db": -21.85,
      "peak_rss_bytes": 47104000,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.291,
          "mean_block_us": 1164.0,
          "median_block_us": 1158.0,
          "p99_block_us": 1559.0,
          "worst_block_us": 2273.0,
          "worst_block_us_any_run": 2331.0,
          "worst_block_load": 0.8524
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.301,
          "mean_block_us": 4636.0,
          "median_block_us": 4638.0,
          "p99_block_us": 4933.0,
          "worst_block_us": 5505.0,
          "worst_block_us_any_run": 5774.0,
          "worst_block_load": 0.5161
        }
      ]
    },
    {
      "name": "all_tracks_in_a_song",
      "tracks": 64,
      "notes": 25600,
      "audio_seconds": 0.1707,
      "peak_db": -21.62,
      "peak_rss_bytes": 74121216,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.281,
          "mean_block_us": 1169.0,
          "median_block_us": 1172.0,
          "p99_block_us": 2229.0,
          "worst_block_us": 2207.0,
          "worst_block_us_any_run": 2295.0,
          "worst_block_load": 0.8278
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.267,
          "mean_block_us": 4705.0,
          "median_block_us": 4590.0,
          "p99_block_us": 5422.0,
          "worst_block_us": 5872.0,
          "worst_block_us_any_run": 6048.0,
          "worst_block_load": 0.5505
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.74,
      "peak_rss_bytes": 46497792,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.133,
          "mean_block_us": 851.1,
          "median_block_us": 836.9,
          "p99_block_us": 855.1,
          "worst_block_us": 962.6,
          "worst_block_us_any_run": 999.1,
          "worst_block_load": 0.361
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.133,
          "mean_block_us": 3405.0,
          "median_block_us": 3471.0,
          "p99_block_us": 3339.0,
          "worst_block_us": 3413.0,
          "worst_block_us_any_run": 3611.0,
          "worst_block_load": 0.32
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 46415872,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 78.98,
          "mean_block_us": 33.76,
          "median_block_us": 33.62,
          "p99_block_us": 34.71,
          "worst_block_us": 45.29,
          "worst_block_us_any_run": 57.04,
          "worst_block_load": 0.01698
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 100.2,
          "mean_block_us": 106.4,
          "median_block_us": 106.0,
          "p99_block_us": 112.4,
          "worst_block_us": 114.8,
          "worst_block_us_any_run": 131.1,
          "worst_block_load": 0.01077
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 15728640,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1358.0,
          "mean_block_us": 1.964,
          "median_block_us": 1.958,
          "p99_block_us": 2.042,
          "worst_block_us": 2.5,
          "worst_block_us_any_run": 6.292,
          "worst_block_load": 0.0009375
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1531.0,
          "mean_block_us": 6.965,
          "median_block_us": 6.958,
          "p99_block_us": 7.125,
          "worst_block_us": 7.542,
          "worst_block_us_any_run": 12.33,
          "worst_block_load": 0.0007071
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": -71.38,
      "peak_rss_bytes": 15990784,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.791,
          "mean_block_us": 1489.0,
          "median_block_us": 1491.0,
          "p99_block_us": 1609.0,
          "worst_block_us": 1605.0,
          "worst_block_us_any_run": 1777.0,
          "worst_block_load": 0.6019
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.799,
          "mean_block_us": 5931.0,
          "median_block_us": 6010.0,
          "p99_block_us": 6155.0,
          "worst_block_us": 6177.0,
          "worst_block_us_any_run": 6299.0,
          "worst_block_load": 0.5791
        }
      ]
    },
    {
      "name": "all_voices_fm",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -10.7,
      "peak_rss_bytes": 17940480,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.478,
          "mean_block_us": 1804.0,
          "median_block_us": 1804.0,
          "p99_block_us": 1857.0,
          "worst_block_us": 1876.0,
          "worst_block_us_any_run": 1956.0,
          "worst_block_load": 0.7033
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.529,
          "mean_block_us": 6978.0,
          "median_block_us": 6949.0,
          "p99_block_us": 7145.0,
          "worst_block_us": 7009.0,
          "worst_block_us_any_run": 7453.0,
          "worst_block_load": 0.6571
        }
      ]
    },
    {
      "name": "all_voices_fm_moving",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -10.7,
      "peak_rss_bytes": 18186240,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.196,
          "mean_block_us": 2230.0,
          "median_block_us": 2226.0,
          "p99_block_us": 2275.0,
          "worst_block_us": 2310.0,
          "worst_block_us_any_run": 2434.0,
          "worst_block_load": 0.8664
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.213,
          "mean_block_us": 8793.0,
          "median_block_us": 8790.0,
          "p99_block_us": 8839.0,
          "worst_block_us": 8847.0,
          "worst_block_us_any_run": 9172.0,
          "worst_block_load": 0.8294
        }
      ]
    },
    {
      "name": "all_voices_wavetable",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -9.904,
      "peak_rss_bytes": 19464192,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.271,
          "mean_block_us": 2098.0,
          "median_block_us": 2103.0,
          "p99_block_us": 2137.0,
          "worst_block_us": 2166.0,
          "worst_block_us_any_run": 2235.0,
          "worst_block_load": 0.8123
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.283,
          "mean_block_us": 8317.0,
          "median_block_us": 8317.0,
          "p99_block_us": 8400.0,
          "worst_block_us": 8387.0,
          "worst_block_us_any_run": 8549.0,
          "worst_block_load": 0.7862
        }
      ]
    },
    {
      "name": "all_voices_wavetable_shaped",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -9.552,
      "peak_rss_bytes": 19660800,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.124,
          "mean_block_us": 2372.0,
          "median_block_us": 2375.0,
          "p99_block_us": 2420.0,
          "worst_block_us": 2440.0,
          "worst_block_us_any_run": 2512.0,
          "worst_block_load": 0.9148
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.135,
          "mean_block_us": 9401.0,
          "median_block_us": 9397.0,
          "p99_block_us": 9490.0,
          "worst_block_us": 9496.0,
          "worst_block_us_any_run": 9696.0,
          "worst_block_load": 0.8902
        }
      ]
    },
    {
      "name": "all_voices_wavetable_moving",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -9.553,
      "peak_rss_bytes": 19922944,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.038,
          "mean_block_us": 2570.0,
          "median_block_us": 2574.0,
          "p99_block_us": 2620.0,
          "worst_block_us": 2630.0,
          "worst_block_us_any_run": 2748.0,
          "worst_block_load": 0.9861
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.045,
          "mean_block_us": 10210.0,
          "median_block_us": 10210.0,
          "p99_block_us": 10300.0,
          "worst_block_us": 10300.0,
          "worst_block_us_any_run": 10690.0,
          "worst_block_load": 0.966
        }
      ]
    },
    {
      "name": "all_voices_analog",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -3.496,
      "peak_rss_bytes": 17858560,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.117,
          "mean_block_us": 2387.0,
          "median_block_us": 2385.0,
          "p99_block_us": 2437.0,
          "worst_block_us": 2457.0,
          "worst_block_us_any_run": 2557.0,
          "worst_block_load": 0.9214
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.126,
          "mean_block_us": 9474.0,
          "median_block_us": 9487.0,
          "p99_block_us": 9581.0,
          "worst_block_us": 9554.0,
          "worst_block_us_any_run": 9869.0,
          "worst_block_load": 0.8957
        }
      ]
    },
    {
      "name": "all_voices_analog_ladder",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -8.404,
      "peak_rss_bytes": 18350080,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.7185,
          "mean_block_us": 3712.0,
          "median_block_us": 3711.0,
          "p99_block_us": 3795.0,
          "worst_block_us": 3822.0,
          "worst_block_us_any_run": 3976.0,
          "worst_block_load": 1.433
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.7252,
          "mean_block_us": 14710.0,
          "median_block_us": 14720.0,
          "p99_block_us": 14920.0,
          "worst_block_us": 14880.0,
          "worst_block_us_any_run": 17310.0,
          "worst_block_load": 1.395
        }
      ]
    },
    {
      "name": "all_voices_analog_moving",
      "tracks": 64,
      "notes": 2048,
      "audio_seconds": 0.1707,
      "peak_db": -8.247,
      "peak_rss_bytes": 18972672,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.5805,
          "mean_block_us": 4594.0,
          "median_block_us": 4605.0,
          "p99_block_us": 4670.0,
          "worst_block_us": 4686.0,
          "worst_block_us_any_run": 4883.0,
          "worst_block_load": 1.757
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.5831,
          "mean_block_us": 18290.0,
          "median_block_us": 18260.0,
          "p99_block_us": 18360.0,
          "worst_block_us": 18370.0,
          "worst_block_us_any_run": 18940.0,
          "worst_block_load": 1.722
        }
      ]
    }
  ],
  "builds": [
    {
      "name": "plan_scattered_fresh",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 12560.0,
      "worst_us": 12890.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 51.12,
      "worst_us": 67.96
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 51.75,
      "worst_us": 25380.0
    },
    {
      "name": "plan_song_on_one_track",
      "tracks": 1,
      "notes": 262144,
      "runs": 21,
      "median_us": 405.6,
      "worst_us": 454.3
    },
    {
      "name": "plan_song_on_all_tracks",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 450.9,
      "worst_us": 502.0
    }
  ]
}
```
