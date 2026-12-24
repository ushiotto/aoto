# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `6632803` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |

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
- `all_notes_resumed` は `all_notes_sounding` を 1 拍と少し進んだところから書き出すもの (全部のノートが鳴っている途中から始める)。
  `short_notes_crossing` は 999 BPM・1/480 拍のループで、1 フレームに満たない長さのノートが上限の数だけ並び、
  その多くがフレームの境をまたいで 1 フレームだけ鳴るもの (1 トラック。ノコギリ波の立ち上がりの最初のフレームなので、出力は無音)。どちらも、鳴らすノートを探す索引 (`aoto-engine/src/plan.rs`) の重さを見る。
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
| `demo_drop` | 6 | 32 | 128 | 1550 | 1.72 | 1.833 | 2.5 | 2.458 | 0.0009218 | 2.2 |
| `demo_drop` | 6 | 32 | 512 | 1894 | 5.633 | 6.042 | 8.417 | 8.292 | 0.0007774 | 2.2 |
| `demo_shaped` | 6 | 32 | 128 | 1014 | 2.629 | 2.75 | 3.334 | 3.375 | 0.001266 | 2.2 |
| `demo_shaped` | 6 | 32 | 512 | 1131 | 9.43 | 9.833 | 12 | 11.96 | 0.001121 | 2.2 |
| `solo_saw` | 1 | 1 | 128 | 9549 | 0.2792 | 0.333 | 0.417 | 0.375 | 0.0001406 | 2.1 |
| `solo_saw` | 1 | 1 | 512 | 14470 | 0.737 | 1.041 | 1.125 | 1.125 | 0.0001055 | 2.1 |
| `solo_kick` | 1 | 1 | 128 | 4503 | 0.5922 | 0.958 | 1.042 | 1.042 | 0.0003908 | 2.1 |
| `solo_kick` | 1 | 1 | 512 | 5190 | 2.055 | 3.625 | 3.75 | 3.75 | 0.0003516 | 2.1 |
| `solo_hat` | 1 | 1 | 128 | 5844 | 0.4563 | 0.708 | 0.75 | 0.75 | 0.0002813 | 2.1 |
| `solo_hat` | 1 | 1 | 512 | 7149 | 1.492 | 2.541 | 2.584 | 2.584 | 0.0002423 | 2.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 3833 | 0.6958 | 0.75 | 0.834 | 0.834 | 0.0003127 | 2.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 4276 | 2.495 | 2.791 | 2.875 | 2.875 | 0.0002695 | 2.1 |
| `all_tracks_busy` | 64 | 4096 | 128 | 14.69 | 181.6 | 180.1 | 200.3 | 204.5 | 0.07669 | 3.1 |
| `all_tracks_busy` | 64 | 4096 | 512 | 15.35 | 694.9 | 692.5 | 733.7 | 736.6 | 0.06906 | 3.1 |
| `all_notes_sounding` | 64 | 262144 | 128 | 0.01675 | 159200 | 158600 | 159700 | 160600 | 60.21 | 26.2 |
| `all_notes_sounding` | 64 | 262144 | 512 | 0.01718 | 621000 | 624500 | 617500 | 624000 | 58.5 | 26.2 |
| `all_notes_waiting` | 64 | 262144 | 128 | 70.91 | 37.61 | 37.54 | 40.38 | 42.17 | 0.01581 | 26.2 |
| `all_notes_waiting` | 64 | 262144 | 512 | 78.53 | 135.8 | 135.3 | 139.5 | 138.4 | 0.01297 | 26.2 |
| `all_notes_unheard` | 1 | 4096 | 128 | 2452 | 1.088 | 1.083 | 1.125 | 1.125 | 0.0004219 | 3.0 |
| `all_notes_unheard` | 1 | 4096 | 512 | 2605 | 4.095 | 4.042 | 4.125 | 4.084 | 0.0003829 | 3.0 |
| `all_notes_resumed` | 64 | 262144 | 128 | 0.01772 | 150500 | 150000 | 151100 | 150800 | 56.55 | 26.2 |
| `all_notes_resumed` | 64 | 262144 | 512 | 0.01851 | 576300 | 577700 | 576300 | 576300 | 54.03 | 26.2 |
| `short_notes_crossing` | 1 | 4096 | 128 | 0.7341 | 3632 | 3651 | 3933 | 3928 | 1.473 | 3.7 |
| `short_notes_crossing` | 1 | 4096 | 512 | 0.7352 | 14510 | 14730 | 15170 | 15120 | 1.417 | 3.7 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 160600 µs で、締め切り 2666.7 µs の 60.21 倍。
- `all_notes_sounding` (512 フレーム): いちばん遅いブロックが 624000 µs で、締め切り 10666.7 µs の 58.5 倍。
- `all_notes_resumed` (128 フレーム): いちばん遅いブロックが 150800 µs で、締め切り 2666.7 µs の 56.55 倍。
- `all_notes_resumed` (512 フレーム): いちばん遅いブロックが 576300 µs で、締め切り 10666.7 µs の 54.03 倍。
- `short_notes_crossing` (128 フレーム): いちばん遅いブロックが 3928 µs で、締め切り 2666.7 µs の 1.473 倍。
- `short_notes_crossing` (512 フレーム): いちばん遅いブロックが 15120 µs で、締め切り 10666.7 µs の 1.417 倍。

## 計画を作る時間

`Planner::plan` 1 回の時間 (µs)。アプリでは、編集が通るたびに、`App` の `Mutex` を持ったまま (画面と CLI からの
ほかの依頼を待たせて) 作る。音声スレッドの締め切りとは関係がない (音声スレッドは、できた計画を受け取るだけ)。
どれも、上限の数のトラックで、上限の数のノートが 4 拍のクリップにばらばらの順で散らばるプロジェクト (120 BPM)。

- `plan_scattered_fresh` — いちから作る (長さ 0.0008 拍)。ファイルを開いた直後や、シーンを起動した直後。
- `plan_scattered_gain_edit` — 音量を動かしたあと。クリップは変わっていないので索引は使い回すが、
  使い回せるかを決めるのに、全ノートの位置を tick にして比べている。
- `plan_tempo_alternating` — テンポを 120 と 180 BPM のあいだで行き来したあと (長さ 0.00005 拍。120 BPM では
  1 フレームより長く、180 BPM では短い)。索引の分かれ方が変わるので、鳴っているクリップの索引をすべて作り直す。

| 例 | トラック | ノート | 回数 | median µs | worst µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| `plan_scattered_fresh` | 64 | 262144 | 21 | 35780 | 36750 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 403.5 | 418.5 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 26420 | 36500 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "6632803",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 2260992,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1550.0,
          "mean_block_us": 1.72,
          "median_block_us": 1.833,
          "p99_block_us": 2.5,
          "worst_block_us": 2.458,
          "worst_block_us_any_run": 18.58,
          "worst_block_load": 0.0009218
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1894.0,
          "mean_block_us": 5.633,
          "median_block_us": 6.042,
          "p99_block_us": 8.417,
          "worst_block_us": 8.292,
          "worst_block_us_any_run": 26.0,
          "worst_block_load": 0.0007774
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 2260992,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1014.0,
          "mean_block_us": 2.629,
          "median_block_us": 2.75,
          "p99_block_us": 3.334,
          "worst_block_us": 3.375,
          "worst_block_us_any_run": 31.75,
          "worst_block_load": 0.001266
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1131.0,
          "mean_block_us": 9.43,
          "median_block_us": 9.833,
          "p99_block_us": 12.0,
          "worst_block_us": 11.96,
          "worst_block_us_any_run": 28.12,
          "worst_block_load": 0.001121
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 2211840,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 9549.0,
          "mean_block_us": 0.2792,
          "median_block_us": 0.333,
          "p99_block_us": 0.417,
          "worst_block_us": 0.375,
          "worst_block_us_any_run": 14.83,
          "worst_block_load": 0.0001406
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 14470.0,
          "mean_block_us": 0.737,
          "median_block_us": 1.041,
          "p99_block_us": 1.125,
          "worst_block_us": 1.125,
          "worst_block_us_any_run": 4.625,
          "worst_block_load": 0.0001055
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 2211840,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4503.0,
          "mean_block_us": 0.5922,
          "median_block_us": 0.958,
          "p99_block_us": 1.042,
          "worst_block_us": 1.042,
          "worst_block_us_any_run": 16.71,
          "worst_block_load": 0.0003908
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5190.0,
          "mean_block_us": 2.055,
          "median_block_us": 3.625,
          "p99_block_us": 3.75,
          "worst_block_us": 3.75,
          "worst_block_us_any_run": 19.54,
          "worst_block_load": 0.0003516
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.56,
      "peak_rss_bytes": 2211840,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5844.0,
          "mean_block_us": 0.4563,
          "median_block_us": 0.708,
          "p99_block_us": 0.75,
          "worst_block_us": 0.75,
          "worst_block_us_any_run": 17.17,
          "worst_block_load": 0.0002813
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 7149.0,
          "mean_block_us": 1.492,
          "median_block_us": 2.541,
          "p99_block_us": 2.584,
          "worst_block_us": 2.584,
          "worst_block_us_any_run": 19.0,
          "worst_block_load": 0.0002423
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 2211840,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3833.0,
          "mean_block_us": 0.6958,
          "median_block_us": 0.75,
          "p99_block_us": 0.834,
          "worst_block_us": 0.834,
          "worst_block_us_any_run": 16.38,
          "worst_block_load": 0.0003127
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4276.0,
          "mean_block_us": 2.495,
          "median_block_us": 2.791,
          "p99_block_us": 2.875,
          "worst_block_us": 2.875,
          "worst_block_us_any_run": 16.92,
          "worst_block_load": 0.0002695
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.76,
      "peak_rss_bytes": 3244032,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 14.69,
          "mean_block_us": 181.6,
          "median_block_us": 180.1,
          "p99_block_us": 200.3,
          "worst_block_us": 204.5,
          "worst_block_us_any_run": 239.3,
          "worst_block_load": 0.07669
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 15.35,
          "mean_block_us": 694.9,
          "median_block_us": 692.5,
          "p99_block_us": 733.7,
          "worst_block_us": 736.6,
          "worst_block_us_any_run": 761.2,
          "worst_block_load": 0.06906
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -14.51,
      "peak_rss_bytes": 27459584,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.01675,
          "mean_block_us": 159200.0,
          "median_block_us": 158600.0,
          "p99_block_us": 159700.0,
          "worst_block_us": 160600.0,
          "worst_block_us_any_run": 171000.0,
          "worst_block_load": 60.21
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.01718,
          "mean_block_us": 621000.0,
          "median_block_us": 624500.0,
          "p99_block_us": 617500.0,
          "worst_block_us": 624000.0,
          "worst_block_us_any_run": 673100.0,
          "worst_block_load": 58.5
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 27508736,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 70.91,
          "mean_block_us": 37.61,
          "median_block_us": 37.54,
          "p99_block_us": 40.38,
          "worst_block_us": 42.17,
          "worst_block_us_any_run": 59.58,
          "worst_block_load": 0.01581
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 78.53,
          "mean_block_us": 135.8,
          "median_block_us": 135.3,
          "p99_block_us": 139.5,
          "worst_block_us": 138.4,
          "worst_block_us_any_run": 175.2,
          "worst_block_load": 0.01297
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 3096576,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2452.0,
          "mean_block_us": 1.088,
          "median_block_us": 1.083,
          "p99_block_us": 1.125,
          "worst_block_us": 1.125,
          "worst_block_us_any_run": 1.375,
          "worst_block_load": 0.0004219
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2605.0,
          "mean_block_us": 4.095,
          "median_block_us": 4.042,
          "p99_block_us": 4.125,
          "worst_block_us": 4.084,
          "worst_block_us_any_run": 8.375,
          "worst_block_load": 0.0003829
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -13.66,
      "peak_rss_bytes": 27443200,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.01772,
          "mean_block_us": 150500.0,
          "median_block_us": 150000.0,
          "p99_block_us": 151100.0,
          "worst_block_us": 150800.0,
          "worst_block_us_any_run": 167200.0,
          "worst_block_load": 56.55
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.01851,
          "mean_block_us": 576300.0,
          "median_block_us": 577700.0,
          "p99_block_us": 576300.0,
          "worst_block_us": 576300.0,
          "worst_block_us_any_run": 591900.0,
          "worst_block_load": 54.03
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": null,
      "peak_rss_bytes": 3883008,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.7341,
          "mean_block_us": 3632.0,
          "median_block_us": 3651.0,
          "p99_block_us": 3933.0,
          "worst_block_us": 3928.0,
          "worst_block_us_any_run": 4225.0,
          "worst_block_load": 1.473
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.7352,
          "mean_block_us": 14510.0,
          "median_block_us": 14730.0,
          "p99_block_us": 15170.0,
          "worst_block_us": 15120.0,
          "worst_block_us_any_run": 16380.0,
          "worst_block_load": 1.417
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
      "median_us": 35780.0,
      "worst_us": 36750.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 403.5,
      "worst_us": 418.5
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 26420.0,
      "worst_us": 36500.0
    }
  ]
}
```
