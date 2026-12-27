# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `5e7e1e8-dirty` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |
| load average | 2.67 |

## 読み方

- **realtime factor** — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。
- **mean / median / p99 / worst (µs)** — 1 ブロックの `Engine::render` にかかった時間。worst は、繰り返した回ごとの
  最大のうち最小のもの (割り込みなどの外乱を除いた、処理そのものの最悪値)。
- **load** — worst を、そのブロックの締め切り (128 フレームで 2666.7 µs、512 フレームで 10666.7 µs) で割ったもの。
  1 を超えると音が途切れる。
- **peak RSS (MiB)** — プロジェクトを組み立てて書き出し終えるまでの、プロセスの最大メモリ。
  `render` の中ではメモリを確保しない (`aoto-engine/tests/realtime.rs`) ので、ほぼ `Project` と計画とエンジンの大きさ。
- `all_` で始まらないものは、音の指紋 (`aoto-harness/tests/golden_audio.rs`) と同じプロジェクト。`all_tracks_busy` は上限の数の
  トラックがすべて 4 和音を鳴らし続けるもの、`all_tracks_eq_saturator` はその全トラックに EQ (6 バンド) とサチュレーターを足したもの、
  `all_tracks_eq_moving` はさらに、ブロックごとに EQ の全バンドの周波数・Q・ゲインを動かし続けるもの
  (いつも値が向かう途中)、`all_strips_routed` は同じ数のストリップを、音の道の上限までつないだもの
  (いちばん深い入れ子のグループ、上限の数のリターン、輪にならないすべてのセンド、道ごとに違う遅れ)、
  `all_tracks_ringing` は、上限の数のトラックに上限の数のエフェクト (EQ とサチュレーターを交互に 15 個) を
  挿して鳴らし、止めたあとの余韻だけを測るもの、`all_notes_sounding` はコマンドが許す上限いっぱい
  (全トラックで上限の数のノートが同時に鳴る) のもの (`aoto-harness/src/projects.rs`)。
- `all_notes_waiting` と `all_notes_unheard` は、1 音も鳴らないのに仕事がある状態。前者は上限の数のノートが
  全トラックで 3 拍めを待っている無音の区間、後者は 999 BPM・1/480 拍のループで上限の数のノートが
  同じフレームの中で始まって終わるもの (1 トラック)。この 2 つは基準と比べるだけでなく、ブロックの時間の
  **中央値 (median)** が締め切りを超えると `scripts/bench.sh` が失敗する (`--smoke` は時間を見ない)。
- `all_notes_wrapping` は `all_notes_sounding` を、ループの折り返しの少し手前から書き出すもの: 書き出すあいだに、
  すべてのノートの消音と次の回の発音 (64 トラック × 4096 個ずつ) が同じフレームに来る。`all_notes_resumed` は 1 拍と少し
  進んだところから書き出すもの (全部のノートが鳴っている途中から始める。途中から鳴らすノートを探す索引の重さを見る)。
- `all_notes_looping` は `all_notes_sounding` に、いちばん短いトランスポートのループ (曲の頭から 1/4 拍) を入れて、
  折り返しの少し手前から書き出すもの: 書き出すあいだに 1 度、すべてのトラックで、押さえている発音をすべて離し、
  鳴っているはずのノートを途中から鳴らし直す (`aoto-engine/src/transport.rs`)。
  `all_notes_looping_fast` は、それを 300 BPM (2,400 フレームごとに折り返す) で 27 周ぶん続けるもの。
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
| `demo_drop` | 6 | 32 | 128 | 1349 | 1.977 | 1.958 | 3.208 | 3.25 | 0.001219 | 3.8 |
| `demo_drop` | 6 | 32 | 512 | 1473 | 7.243 | 7.333 | 10.21 | 10.12 | 0.0009492 | 3.8 |
| `demo_shaped` | 6 | 32 | 128 | 791.5 | 3.369 | 3.25 | 4.709 | 4.583 | 0.001719 | 3.8 |
| `demo_shaped` | 6 | 32 | 512 | 811.1 | 13.15 | 12.17 | 18.67 | 16.62 | 0.001559 | 3.8 |
| `solo_saw` | 1 | 1 | 128 | 5978 | 0.4461 | 0.625 | 0.875 | 1.25 | 0.0004688 | 3.7 |
| `solo_saw` | 1 | 1 | 512 | 6084 | 1.753 | 2.5 | 3.875 | 3.25 | 0.0003047 | 3.7 |
| `solo_kick` | 1 | 1 | 128 | 5242 | 0.5087 | 0.75 | 0.834 | 1.25 | 0.0004688 | 3.7 |
| `solo_kick` | 1 | 1 | 512 | 5710 | 1.868 | 2.958 | 3.167 | 3.5 | 0.0003281 | 3.7 |
| `solo_hat` | 1 | 1 | 128 | 5295 | 0.5036 | 0.791 | 0.834 | 1.25 | 0.0004688 | 3.7 |
| `solo_hat` | 1 | 1 | 512 | 5710 | 1.868 | 3 | 3.125 | 3.458 | 0.0003242 | 3.7 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 1909 | 1.397 | 1.417 | 1.75 | 2 | 0.00075 | 3.7 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 1925 | 5.541 | 5.666 | 6.917 | 6.167 | 0.0005782 | 3.7 |
| `demo_eq_saturator` (暫定) | 6 | 32 | 128 | 78.25 | 34.08 | 33.88 | 39.21 | 40.79 | 0.0153 | 3.6 |
| `demo_eq_saturator` (暫定) | 6 | 32 | 512 | 74.87 | 142.5 | 143.2 | 149.6 | 145.5 | 0.01364 | 3.6 |
| `all_tracks_busy` | 64 | 4096 | 128 | 15.29 | 174.4 | 165.2 | 305.2 | 315.5 | 0.1183 | 4.9 |
| `all_tracks_busy` | 64 | 4096 | 512 | 15.33 | 695.9 | 662.7 | 945.6 | 951.1 | 0.08916 | 4.9 |
| `all_tracks_eq_saturator` (暫定) | 64 | 4096 | 128 | 2.673 | 997.7 | 993.6 | 1213 | 1222 | 0.4583 | 6.1 |
| `all_tracks_eq_saturator` (暫定) | 64 | 4096 | 512 | 2.547 | 4188 | 4059 | 6750 | 4559 | 0.4274 | 6.1 |
| `all_tracks_eq_moving` (暫定) | 64 | 4096 | 128 | 1.867 | 1428 | 1420 | 1630 | 1654 | 0.6203 | 8.6 |
| `all_tracks_eq_moving` (暫定) | 64 | 4096 | 512 | 1.888 | 5651 | 5635 | 6172 | 6208 | 0.582 | 8.6 |
| `all_strips_routed` (暫定) | 64 | 2816 | 128 | 3.336 | 799.4 | 784.4 | 924.5 | 959.3 | 0.3597 | - |
| `all_strips_routed` (暫定) | 64 | 2816 | 512 | 3.486 | 3059 | 3063 | 3350 | 3367 | 0.3157 | - |
| `all_tracks_ringing` (暫定) | 64 | 4096 | 128 | 0.5977 | 4462 | 4408 | 4933 | 4800 | 1.8 | - |
| `all_tracks_ringing` (暫定) | 64 | 4096 | 512 | 0.6006 | 17760 | 17700 | 18140 | 18510 | 1.735 | - |
| `all_tracks_audio_clips` (暫定) | 64 | 0 | 128 | 6.281 | 424.6 | 205.1 | 941.6 | 2163 | 0.8112 | - |
| `all_tracks_audio_clips` (暫定) | 64 | 0 | 512 | 9.034 | 1181 | 735.2 | 9463 | 3729 | 0.3496 | - |
| `all_tracks_warped_clips` (暫定) | 64 | 0 | 128 | 6.908 | 386 | 208.7 | 2289 | 1193 | 0.4472 | - |
| `all_tracks_warped_clips` (暫定) | 64 | 0 | 512 | 7.26 | 1469 | 1143 | 6931 | 2481 | 0.2326 | - |
| `all_tracks_audio_clips_two_octaves_up` (暫定) | 64 | 0 | 128 | 2.963 | 900.1 | 373.5 | 2871 | 11680 | 4.381 | - |
| `all_tracks_audio_clips_two_octaves_up` (暫定) | 64 | 0 | 512 | 3.204 | 3329 | 1470 | 82400 | 8028 | 0.7526 | - |
| `all_tracks_warped_clips_two_octaves_up` (暫定) | 64 | 0 | 128 | 2.277 | 1171 | 684.1 | 10050 | 21280 | 7.978 | - |
| `all_tracks_warped_clips_two_octaves_up` (暫定) | 64 | 0 | 512 | 2.472 | 4316 | 2952 | 14520 | 10140 | 0.951 | - |
| `all_tracks_warped_clips_resumed` (暫定) | 64 | 0 | 128 | 3.992 | 668 | 397.5 | 398.5 | 1347 | 0.505 | - |
| `all_tracks_warped_clips_resumed` (暫定) | 64 | 0 | 512 | 4.631 | 2303 | 3428 | 800.5 | 1827 | 0.1713 | - |
| `all_notes_sounding` | 64 | 262144 | 128 | 3.032 | 879.5 | 845.7 | 875.2 | 1050 | 0.3938 | 32.2 |
| `all_notes_sounding` | 64 | 262144 | 512 | 2.93 | 3640 | 3881 | 3346 | 3588 | 0.3364 | 32.2 |
| `all_notes_wrapping` | 64 | 262144 | 128 | 2.91 | 916.4 | 841.9 | 902.6 | 1398 | 0.5244 | 32.2 |
| `all_notes_wrapping` | 64 | 262144 | 512 | 2.898 | 3681 | 3966 | 3386 | 3932 | 0.3686 | 32.2 |
| `all_notes_looping` | 64 | 262144 | 128 | 2.903 | 918.5 | 851.9 | 934.4 | 1240 | 0.4652 | 32.2 |
| `all_notes_looping` | 64 | 262144 | 512 | 2.772 | 3848 | 4302 | 3393 | 3981 | 0.3732 | 32.2 |
| `all_notes_looping_fast` | 64 | 262144 | 128 | 3.055 | 872.9 | 839.3 | 1413 | 1466 | 0.5499 | 32.2 |
| `all_notes_looping_fast` | 64 | 262144 | 512 | 3.011 | 3542 | 3365 | 4501 | 4449 | 0.4171 | 32.2 |
| `all_notes_resumed` | 64 | 262144 | 128 | 3.186 | 837.1 | 825.2 | 837.2 | 889.3 | 0.3335 | 32.2 |
| `all_notes_resumed` | 64 | 262144 | 512 | 3.183 | 3351 | 3392 | 3313 | 3374 | 0.3163 | 32.2 |
| `all_notes_waiting` | 64 | 262144 | 128 | 106.1 | 25.13 | 25.33 | 28.58 | 32.71 | 0.01227 | 32.2 |
| `all_notes_waiting` | 64 | 262144 | 512 | 120.7 | 88.38 | 87.58 | 96.25 | 95.29 | 0.008934 | 32.2 |
| `all_notes_unheard` | 1 | 4096 | 128 | 1880 | 1.418 | 1.417 | 1.459 | 1.875 | 0.0007031 | 4.5 |
| `all_notes_unheard` | 1 | 4096 | 512 | 1946 | 5.482 | 5.458 | 5.542 | 5.875 | 0.0005508 | 4.5 |
| `short_notes_crossing` | 1 | 4096 | 128 | 6.123 | 435.5 | 434.2 | 474.6 | 475 | 0.1781 | 4.6 |
| `short_notes_crossing` | 1 | 4096 | 512 | 6.142 | 1737 | 1742 | 1812 | 1836 | 0.1721 | 4.6 |

**暫定**の行は、ほかの処理が動いている機械 (load average 15.5〜18.1) で 4 回測った最小値で、比較用のデータ (下の JSON) には
まだ入れていない。`all_tracks_ringing` は load average 7.7〜9.8 で 3 回測った最小値で、外乱を含むいちばん遅いブロックは
9063 µs (128 フレーム) と 28630 µs (512 フレーム)。`all_strips_routed` は load average 3.2〜3.4 で 3 回測った最小値。
オーディオクリップの 5 つ (`all_tracks_audio_clips` から `all_tracks_warped_clips_resumed` まで。loaded machine) は、load average 30〜54 で 3 回測った最小値。
遅いほうの値 (p99 と worst) はほとんど外乱なので、比べるなら median を見る。ワープの重いブロックを、ブロックごとに測り分けた値は #191。
静かな機械で `scripts/bench.sh --update` し直すと、ほかの行と同じ条件の値に置き換わる。

## 締め切りに間に合わないもの

- `all_tracks_ringing` (暫定): どちらのブロックでも、中央値が締め切りの約 1.7 倍。上限の数のトラックすべてに、
  EQ かサチュレーターを上限の数まで挿すと、鳴らしていても、止めたあとの余韻だけでも、間に合わない (`docs/architecture.md`)。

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 12200 | 12720 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 1.875 | 3.5 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 2.25 | 25560 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "5e7e1e8-dirty",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "load_average": 2.67,
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 3981312,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1349.0,
          "mean_block_us": 1.977,
          "median_block_us": 1.958,
          "p99_block_us": 3.208,
          "worst_block_us": 3.25,
          "worst_block_us_any_run": 18.88,
          "worst_block_load": 0.001219
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1473.0,
          "mean_block_us": 7.243,
          "median_block_us": 7.333,
          "p99_block_us": 10.21,
          "worst_block_us": 10.12,
          "worst_block_us_any_run": 28.42,
          "worst_block_load": 0.0009492
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 3948544,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 791.5,
          "mean_block_us": 3.369,
          "median_block_us": 3.25,
          "p99_block_us": 4.709,
          "worst_block_us": 4.583,
          "worst_block_us_any_run": 23.67,
          "worst_block_load": 0.001719
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 811.1,
          "mean_block_us": 13.15,
          "median_block_us": 12.17,
          "p99_block_us": 18.67,
          "worst_block_us": 16.62,
          "worst_block_us_any_run": 34.42,
          "worst_block_load": 0.001559
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 3883008,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5978.0,
          "mean_block_us": 0.4461,
          "median_block_us": 0.625,
          "p99_block_us": 0.875,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 16.33,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6084.0,
          "mean_block_us": 1.753,
          "median_block_us": 2.5,
          "p99_block_us": 3.875,
          "worst_block_us": 3.25,
          "worst_block_us_any_run": 29.83,
          "worst_block_load": 0.0003047
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 3899392,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5242.0,
          "mean_block_us": 0.5087,
          "median_block_us": 0.75,
          "p99_block_us": 0.834,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 16.21,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5710.0,
          "mean_block_us": 1.868,
          "median_block_us": 2.958,
          "p99_block_us": 3.167,
          "worst_block_us": 3.5,
          "worst_block_us_any_run": 17.67,
          "worst_block_load": 0.0003281
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3883008,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5295.0,
          "mean_block_us": 0.5036,
          "median_block_us": 0.791,
          "p99_block_us": 0.834,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 63.0,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5710.0,
          "mean_block_us": 1.868,
          "median_block_us": 3.0,
          "p99_block_us": 3.125,
          "worst_block_us": 3.458,
          "worst_block_us_any_run": 18.83,
          "worst_block_load": 0.0003242
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 3899392,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1909.0,
          "mean_block_us": 1.397,
          "median_block_us": 1.417,
          "p99_block_us": 1.75,
          "worst_block_us": 2.0,
          "worst_block_us_any_run": 18.38,
          "worst_block_load": 0.00075
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1925.0,
          "mean_block_us": 5.541,
          "median_block_us": 5.666,
          "p99_block_us": 6.917,
          "worst_block_us": 6.167,
          "worst_block_us_any_run": 22.96,
          "worst_block_load": 0.0005782
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 5160960,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 15.29,
          "mean_block_us": 174.4,
          "median_block_us": 165.2,
          "p99_block_us": 305.2,
          "worst_block_us": 315.5,
          "worst_block_us_any_run": 338.7,
          "worst_block_load": 0.1183
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 15.33,
          "mean_block_us": 695.9,
          "median_block_us": 662.7,
          "p99_block_us": 945.6,
          "worst_block_us": 951.1,
          "worst_block_us_any_run": 1072.0,
          "worst_block_load": 0.08916
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 33800192,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.032,
          "mean_block_us": 879.5,
          "median_block_us": 845.7,
          "p99_block_us": 875.2,
          "worst_block_us": 1050.0,
          "worst_block_us_any_run": 1126.0,
          "worst_block_load": 0.3938
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.93,
          "mean_block_us": 3640.0,
          "median_block_us": 3881.0,
          "p99_block_us": 3346.0,
          "worst_block_us": 3588.0,
          "worst_block_us_any_run": 4188.0,
          "worst_block_load": 0.3364
        }
      ]
    },
    {
      "name": "all_notes_wrapping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.07,
      "peak_rss_bytes": 33816576,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.91,
          "mean_block_us": 916.4,
          "median_block_us": 841.9,
          "p99_block_us": 902.6,
          "worst_block_us": 1398.0,
          "worst_block_us_any_run": 1461.0,
          "worst_block_load": 0.5244
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.898,
          "mean_block_us": 3681.0,
          "median_block_us": 3966.0,
          "p99_block_us": 3386.0,
          "worst_block_us": 3932.0,
          "worst_block_us_any_run": 4045.0,
          "worst_block_load": 0.3686
        }
      ]
    },
    {
      "name": "all_notes_looping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.64,
      "peak_rss_bytes": 33816576,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.903,
          "mean_block_us": 918.5,
          "median_block_us": 851.9,
          "p99_block_us": 934.4,
          "worst_block_us": 1240.0,
          "worst_block_us_any_run": 1423.0,
          "worst_block_load": 0.4652
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.772,
          "mean_block_us": 3848.0,
          "median_block_us": 4302.0,
          "p99_block_us": 3393.0,
          "worst_block_us": 3981.0,
          "worst_block_us_any_run": 4623.0,
          "worst_block_load": 0.3732
        }
      ]
    },
    {
      "name": "all_notes_looping_fast",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 1.365,
      "peak_db": -20.62,
      "peak_rss_bytes": 33800192,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.055,
          "mean_block_us": 872.9,
          "median_block_us": 839.3,
          "p99_block_us": 1413.0,
          "worst_block_us": 1466.0,
          "worst_block_us_any_run": 66020.0,
          "worst_block_load": 0.5499
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.011,
          "mean_block_us": 3542.0,
          "median_block_us": 3365.0,
          "p99_block_us": 4501.0,
          "worst_block_us": 4449.0,
          "worst_block_us_any_run": 7980.0,
          "worst_block_load": 0.4171
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.74,
      "peak_rss_bytes": 33783808,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.186,
          "mean_block_us": 837.1,
          "median_block_us": 825.2,
          "p99_block_us": 837.2,
          "worst_block_us": 889.3,
          "worst_block_us_any_run": 974.9,
          "worst_block_load": 0.3335
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.183,
          "mean_block_us": 3351.0,
          "median_block_us": 3392.0,
          "p99_block_us": 3313.0,
          "worst_block_us": 3374.0,
          "worst_block_us_any_run": 3541.0,
          "worst_block_load": 0.3163
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 33767424,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 106.1,
          "mean_block_us": 25.13,
          "median_block_us": 25.33,
          "p99_block_us": 28.58,
          "worst_block_us": 32.71,
          "worst_block_us_any_run": 46.21,
          "worst_block_load": 0.01227
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 120.7,
          "mean_block_us": 88.38,
          "median_block_us": 87.58,
          "p99_block_us": 96.25,
          "worst_block_us": 95.29,
          "worst_block_us_any_run": 109.9,
          "worst_block_load": 0.008934
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 4751360,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1880.0,
          "mean_block_us": 1.418,
          "median_block_us": 1.417,
          "p99_block_us": 1.459,
          "worst_block_us": 1.875,
          "worst_block_us_any_run": 5.625,
          "worst_block_load": 0.0007031
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1946.0,
          "mean_block_us": 5.482,
          "median_block_us": 5.458,
          "p99_block_us": 5.542,
          "worst_block_us": 5.875,
          "worst_block_us_any_run": 19.38,
          "worst_block_load": 0.0005508
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": -71.38,
      "peak_rss_bytes": 4849664,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6.123,
          "mean_block_us": 435.5,
          "median_block_us": 434.2,
          "p99_block_us": 474.6,
          "worst_block_us": 475.0,
          "worst_block_us_any_run": 581.2,
          "worst_block_load": 0.1781
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6.142,
          "mean_block_us": 1737.0,
          "median_block_us": 1742.0,
          "p99_block_us": 1812.0,
          "worst_block_us": 1836.0,
          "worst_block_us_any_run": 1997.0,
          "worst_block_load": 0.1721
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
      "median_us": 12200.0,
      "worst_us": 12720.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 1.875,
      "worst_us": 3.5
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.25,
      "worst_us": 25560.0
    }
  ]
}
```
