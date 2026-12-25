# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `71fc431` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |
| load average | 4.34 — **暫定**: ほかの処理が動いている機械で測った (load average が 4 を超えている)。時間の数値は遅いほうへ揺れている。静かな機械で `scripts/bench.sh --update` し直すこと |

## 読み方

- **realtime factor** — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。
- **mean / median / p99 / worst (µs)** — 1 ブロックの `Engine::render` にかかった時間。worst は、繰り返した回ごとの
  最大のうち最小のもの (割り込みなどの外乱を除いた、処理そのものの最悪値)。
- **load** — worst を、そのブロックの締め切り (128 フレームで 2666.7 µs、512 フレームで 10666.7 µs) で割ったもの。
  1 を超えると音が途切れる。
- **peak RSS (MiB)** — プロジェクトを組み立てて書き出し終えるまでの、プロセスの最大メモリ。
  `render` の中ではメモリを確保しない (`aoto-engine/tests/realtime.rs`) ので、ほぼ `Project` と計画とエンジンの大きさ。
- `all_` で始まらないものは、音の指紋 (`aoto-harness/tests/golden_audio.rs`) と同じプロジェクト。`all_tracks_busy` は上限の数の
  トラックがすべて 4 和音を鳴らし続けるもの、`all_notes_sounding` はコマンドが許す上限いっぱい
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
| `demo_drop` | 6 | 32 | 128 | 1895 | 1.407 | 1.334 | 2.209 | 2.25 | 0.0008438 | 3.5 |
| `demo_drop` | 6 | 32 | 512 | 2215 | 4.817 | 4.834 | 8.042 | 6.958 | 0.0006523 | 3.5 |
| `demo_shaped` | 6 | 32 | 128 | 1245 | 2.142 | 1.959 | 3.292 | 3.125 | 0.001172 | 3.7 |
| `demo_shaped` | 6 | 32 | 512 | 1286 | 8.296 | 7.708 | 12.25 | 10.96 | 0.001027 | 3.7 |
| `solo_saw` | 1 | 1 | 128 | 11450 | 0.2329 | 0.333 | 0.417 | 0.708 | 0.0002655 | 3.6 |
| `solo_saw` | 1 | 1 | 512 | 12760 | 0.8357 | 1.334 | 1.5 | 1.709 | 0.0001602 | 3.6 |
| `solo_kick` | 1 | 1 | 128 | 8913 | 0.2992 | 0.458 | 0.542 | 0.625 | 0.0002344 | 3.6 |
| `solo_kick` | 1 | 1 | 512 | 9850 | 1.083 | 1.833 | 1.958 | 2 | 0.0001875 | 3.6 |
| `solo_hat` | 1 | 1 | 128 | 9191 | 0.2902 | 0.458 | 0.5 | 0.583 | 0.0002186 | 3.6 |
| `solo_hat` | 1 | 1 | 512 | 10080 | 1.058 | 1.791 | 1.875 | 1.958 | 0.0001836 | 3.6 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 3716 | 0.7176 | 0.791 | 1.125 | 1.125 | 0.0004219 | 3.6 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 3841 | 2.777 | 3.125 | 4.459 | 3.5 | 0.0003281 | 3.6 |
| `all_tracks_busy` | 64 | 4096 | 128 | 18.68 | 142.7 | 134.3 | 276.2 | 280.5 | 0.1052 | 4.6 |
| `all_tracks_busy` | 64 | 4096 | 512 | 18.54 | 575.3 | 542.8 | 823.2 | 819.6 | 0.07684 | 4.6 |
| `all_notes_sounding` | 64 | 262144 | 128 | 3.184 | 837.6 | 808.9 | 820 | 1012 | 0.3797 | 32.1 |
| `all_notes_sounding` | 64 | 262144 | 512 | 3.021 | 3531 | 3839 | 3225 | 3503 | 0.3284 | 32.1 |
| `all_notes_wrapping` | 64 | 262144 | 128 | 2.996 | 890.2 | 814.8 | 878.3 | 1366 | 0.5122 | 32.2 |
| `all_notes_wrapping` | 64 | 262144 | 512 | 2.981 | 3578 | 3868 | 3265 | 3821 | 0.3582 | 32.2 |
| `all_notes_looping` | 64 | 262144 | 128 | 3.01 | 885.8 | 826.4 | 876.6 | 1219 | 0.457 | 32.2 |
| `all_notes_looping` | 64 | 262144 | 512 | 2.912 | 3663 | 4063 | 3272 | 3813 | 0.3575 | 32.2 |
| `all_notes_looping_fast` | 64 | 262144 | 128 | 3.17 | 841.3 | 808 | 1395 | 1439 | 0.5395 | 32.2 |
| `all_notes_looping_fast` | 64 | 262144 | 512 | 3.134 | 3404 | 3243 | 4321 | 4399 | 0.4124 | 32.2 |
| `all_notes_resumed` | 64 | 262144 | 128 | 3.301 | 807.8 | 800.4 | 811.3 | 868.1 | 0.3255 | 32.1 |
| `all_notes_resumed` | 64 | 262144 | 512 | 3.297 | 3235 | 3269 | 3199 | 3249 | 0.3046 | 32.1 |
| `all_notes_waiting` | 64 | 262144 | 128 | 130.9 | 20.37 | 20.21 | 21.29 | 27.71 | 0.01039 | 32.1 |
| `all_notes_waiting` | 64 | 262144 | 512 | 148.8 | 71.69 | 71.04 | 78.67 | 78.88 | 0.007395 | 32.1 |
| `all_notes_unheard` | 1 | 4096 | 128 | 2212 | 1.206 | 1.208 | 1.25 | 1.333 | 0.0004999 | 4.4 |
| `all_notes_unheard` | 1 | 4096 | 512 | 2325 | 4.589 | 4.583 | 4.667 | 4.75 | 0.0004453 | 4.4 |
| `short_notes_crossing` | 1 | 4096 | 128 | 6.162 | 432.8 | 433.7 | 473.7 | 468.8 | 0.1758 | 4.5 |
| `short_notes_crossing` | 1 | 4096 | 512 | 6.198 | 1721 | 1722 | 1799 | 1807 | 0.1694 | 4.5 |

## 締め切りに間に合わないもの

なし。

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 13110 | 13400 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 1.833 | 3.625 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 2.416 | 24670 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "71fc431",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "load_average": 4.34,
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 3702784,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1895.0,
          "mean_block_us": 1.407,
          "median_block_us": 1.334,
          "p99_block_us": 2.209,
          "worst_block_us": 2.25,
          "worst_block_us_any_run": 17.0,
          "worst_block_load": 0.0008438
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2215.0,
          "mean_block_us": 4.817,
          "median_block_us": 4.834,
          "p99_block_us": 8.042,
          "worst_block_us": 6.958,
          "worst_block_us_any_run": 72.67,
          "worst_block_load": 0.0006523
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 3850240,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1245.0,
          "mean_block_us": 2.142,
          "median_block_us": 1.959,
          "p99_block_us": 3.292,
          "worst_block_us": 3.125,
          "worst_block_us_any_run": 18.88,
          "worst_block_load": 0.001172
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1286.0,
          "mean_block_us": 8.296,
          "median_block_us": 7.708,
          "p99_block_us": 12.25,
          "worst_block_us": 10.96,
          "worst_block_us_any_run": 26.21,
          "worst_block_load": 0.001027
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 3784704,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 11450.0,
          "mean_block_us": 0.2329,
          "median_block_us": 0.333,
          "p99_block_us": 0.417,
          "worst_block_us": 0.708,
          "worst_block_us_any_run": 15.71,
          "worst_block_load": 0.0002655
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 12760.0,
          "mean_block_us": 0.8357,
          "median_block_us": 1.334,
          "p99_block_us": 1.5,
          "worst_block_us": 1.709,
          "worst_block_us_any_run": 15.12,
          "worst_block_load": 0.0001602
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 3768320,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 8913.0,
          "mean_block_us": 0.2992,
          "median_block_us": 0.458,
          "p99_block_us": 0.542,
          "worst_block_us": 0.625,
          "worst_block_us_any_run": 17.08,
          "worst_block_load": 0.0002344
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9850.0,
          "mean_block_us": 1.083,
          "median_block_us": 1.833,
          "p99_block_us": 1.958,
          "worst_block_us": 2.0,
          "worst_block_us_any_run": 16.62,
          "worst_block_load": 0.0001875
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3768320,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 9191.0,
          "mean_block_us": 0.2902,
          "median_block_us": 0.458,
          "p99_block_us": 0.5,
          "worst_block_us": 0.583,
          "worst_block_us_any_run": 12.92,
          "worst_block_load": 0.0002186
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 10080.0,
          "mean_block_us": 1.058,
          "median_block_us": 1.791,
          "p99_block_us": 1.875,
          "worst_block_us": 1.958,
          "worst_block_us_any_run": 16.5,
          "worst_block_load": 0.0001836
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 3735552,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3716.0,
          "mean_block_us": 0.7176,
          "median_block_us": 0.791,
          "p99_block_us": 1.125,
          "worst_block_us": 1.125,
          "worst_block_us_any_run": 16.5,
          "worst_block_load": 0.0004219
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3841.0,
          "mean_block_us": 2.777,
          "median_block_us": 3.125,
          "p99_block_us": 4.459,
          "worst_block_us": 3.5,
          "worst_block_us_any_run": 18.29,
          "worst_block_load": 0.0003281
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 4849664,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 18.68,
          "mean_block_us": 142.7,
          "median_block_us": 134.3,
          "p99_block_us": 276.2,
          "worst_block_us": 280.5,
          "worst_block_us_any_run": 326.4,
          "worst_block_load": 0.1052
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 18.54,
          "mean_block_us": 575.3,
          "median_block_us": 542.8,
          "p99_block_us": 823.2,
          "worst_block_us": 819.6,
          "worst_block_us_any_run": 928.2,
          "worst_block_load": 0.07684
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 33701888,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.184,
          "mean_block_us": 837.6,
          "median_block_us": 808.9,
          "p99_block_us": 820.0,
          "worst_block_us": 1012.0,
          "worst_block_us_any_run": 1093.0,
          "worst_block_load": 0.3797
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.021,
          "mean_block_us": 3531.0,
          "median_block_us": 3839.0,
          "p99_block_us": 3225.0,
          "worst_block_us": 3503.0,
          "worst_block_us_any_run": 4511.0,
          "worst_block_load": 0.3284
        }
      ]
    },
    {
      "name": "all_notes_wrapping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.07,
      "peak_rss_bytes": 33734656,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.996,
          "mean_block_us": 890.2,
          "median_block_us": 814.8,
          "p99_block_us": 878.3,
          "worst_block_us": 1366.0,
          "worst_block_us_any_run": 1527.0,
          "worst_block_load": 0.5122
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.981,
          "mean_block_us": 3578.0,
          "median_block_us": 3868.0,
          "p99_block_us": 3265.0,
          "worst_block_us": 3821.0,
          "worst_block_us_any_run": 3917.0,
          "worst_block_load": 0.3582
        }
      ]
    },
    {
      "name": "all_notes_looping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.64,
      "peak_rss_bytes": 33734656,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.01,
          "mean_block_us": 885.8,
          "median_block_us": 826.4,
          "p99_block_us": 876.6,
          "worst_block_us": 1219.0,
          "worst_block_us_any_run": 1364.0,
          "worst_block_load": 0.457
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.912,
          "mean_block_us": 3663.0,
          "median_block_us": 4063.0,
          "p99_block_us": 3272.0,
          "worst_block_us": 3813.0,
          "worst_block_us_any_run": 4362.0,
          "worst_block_load": 0.3575
        }
      ]
    },
    {
      "name": "all_notes_looping_fast",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 1.365,
      "peak_db": -20.62,
      "peak_rss_bytes": 33783808,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.17,
          "mean_block_us": 841.3,
          "median_block_us": 808.0,
          "p99_block_us": 1395.0,
          "worst_block_us": 1439.0,
          "worst_block_us_any_run": 1606.0,
          "worst_block_load": 0.5395
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.134,
          "mean_block_us": 3404.0,
          "median_block_us": 3243.0,
          "p99_block_us": 4321.0,
          "worst_block_us": 4399.0,
          "worst_block_us_any_run": 4876.0,
          "worst_block_load": 0.4124
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.74,
      "peak_rss_bytes": 33701888,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.301,
          "mean_block_us": 807.8,
          "median_block_us": 800.4,
          "p99_block_us": 811.3,
          "worst_block_us": 868.1,
          "worst_block_us_any_run": 879.5,
          "worst_block_load": 0.3255
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.297,
          "mean_block_us": 3235.0,
          "median_block_us": 3269.0,
          "p99_block_us": 3199.0,
          "worst_block_us": 3249.0,
          "worst_block_us_any_run": 3288.0,
          "worst_block_load": 0.3046
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 33652736,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 130.9,
          "mean_block_us": 20.37,
          "median_block_us": 20.21,
          "p99_block_us": 21.29,
          "worst_block_us": 27.71,
          "worst_block_us_any_run": 40.29,
          "worst_block_load": 0.01039
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 148.8,
          "mean_block_us": 71.69,
          "median_block_us": 71.04,
          "p99_block_us": 78.67,
          "worst_block_us": 78.88,
          "worst_block_us_any_run": 94.79,
          "worst_block_load": 0.007395
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 4603904,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2212.0,
          "mean_block_us": 1.206,
          "median_block_us": 1.208,
          "p99_block_us": 1.25,
          "worst_block_us": 1.333,
          "worst_block_us_any_run": 11.71,
          "worst_block_load": 0.0004999
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2325.0,
          "mean_block_us": 4.589,
          "median_block_us": 4.583,
          "p99_block_us": 4.667,
          "worst_block_us": 4.75,
          "worst_block_us_any_run": 20.5,
          "worst_block_load": 0.0004453
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": -71.38,
      "peak_rss_bytes": 4734976,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6.162,
          "mean_block_us": 432.8,
          "median_block_us": 433.7,
          "p99_block_us": 473.7,
          "worst_block_us": 468.8,
          "worst_block_us_any_run": 497.0,
          "worst_block_load": 0.1758
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6.198,
          "mean_block_us": 1721.0,
          "median_block_us": 1722.0,
          "p99_block_us": 1799.0,
          "worst_block_us": 1807.0,
          "worst_block_us_any_run": 1885.0,
          "worst_block_load": 0.1694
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
      "median_us": 13110.0,
      "worst_us": 13400.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 1.833,
      "worst_us": 3.625
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.416,
      "worst_us": 24670.0
    }
  ]
}
```
