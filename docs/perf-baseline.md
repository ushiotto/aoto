# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `b7007a4` |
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

CI では比べない。CI のマシンは回ごとに速さが違い、時間で落とすと理由のない失敗になる。
CI (macOS のジョブ) は `scripts/check.sh bench` で、計測が動くことだけを確かめる。
性能に関わる変更をしたら、手元の同じ機種で `scripts/bench.sh` を実行し、結果を PR の「検証」に貼る。

## 結果

| プロジェクト | トラック | ノート | ブロック | realtime factor | mean µs | median µs | p99 µs | worst µs | load | peak RSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `demo_drop` | 6 | 32 | 128 | 1525 | 1.748 | 1.875 | 2.542 | 2.542 | 0.0009532 | 2.1 |
| `demo_drop` | 6 | 32 | 512 | 1842 | 5.792 | 6.25 | 8.625 | 8.584 | 0.0008048 | 2.1 |
| `demo_shaped` | 6 | 32 | 128 | 974.8 | 2.736 | 2.875 | 3.5 | 3.5 | 0.001313 | 2.1 |
| `demo_shaped` | 6 | 32 | 512 | 1086 | 9.823 | 10.21 | 12.46 | 12.38 | 0.00116 | 2.1 |
| `solo_saw` | 1 | 1 | 128 | 9898 | 0.2694 | 0.333 | 0.417 | 0.417 | 0.0001564 | 2.1 |
| `solo_saw` | 1 | 1 | 512 | 14270 | 0.7474 | 1.042 | 1.166 | 1.125 | 0.0001055 | 2.1 |
| `solo_kick` | 1 | 1 | 128 | 4367 | 0.6107 | 1 | 1.084 | 1.084 | 0.0004065 | 2.1 |
| `solo_kick` | 1 | 1 | 512 | 5039 | 2.117 | 3.708 | 3.875 | 3.875 | 0.0003633 | 2.1 |
| `solo_hat` | 1 | 1 | 128 | 5751 | 0.4637 | 0.75 | 0.792 | 0.792 | 0.000297 | 2.1 |
| `solo_hat` | 1 | 1 | 512 | 6928 | 1.54 | 2.625 | 2.667 | 2.667 | 0.00025 | 2.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 3731 | 0.7148 | 0.791 | 0.875 | 0.834 | 0.0003127 | 2.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 4233 | 2.52 | 2.833 | 2.958 | 2.875 | 0.0002695 | 2.1 |
| `all_tracks_busy` | 64 | 4096 | 128 | 14.3 | 186.5 | 184.7 | 205.5 | 209.8 | 0.07869 | 2.9 |
| `all_tracks_busy` | 64 | 4096 | 512 | 15.01 | 710.8 | 707.2 | 745.1 | 744.6 | 0.06981 | 2.9 |
| `all_notes_sounding` | 64 | 262144 | 128 | 0.01688 | 157900 | 158300 | 158900 | 159000 | 59.62 | 26.1 |
| `all_notes_sounding` | 64 | 262144 | 512 | 0.01727 | 617500 | 620300 | 614400 | 619800 | 58.1 | 26.1 |
| `all_notes_waiting` | 64 | 262144 | 128 | 69.12 | 38.58 | 38.46 | 41.75 | 43.42 | 0.01628 | 26.1 |
| `all_notes_waiting` | 64 | 262144 | 512 | 76.96 | 138.6 | 139.2 | 144.3 | 145.8 | 0.01366 | 26.1 |
| `all_notes_unheard` | 1 | 4096 | 128 | 2393 | 1.114 | 1.125 | 1.167 | 1.167 | 0.0004376 | 2.9 |
| `all_notes_unheard` | 1 | 4096 | 512 | 2573 | 4.146 | 4.125 | 4.208 | 4.167 | 0.0003907 | 2.9 |
| `all_notes_resumed` | 64 | 262144 | 128 | 0.01755 | 152000 | 151500 | 152400 | 152100 | 57.04 | 26.1 |
| `all_notes_resumed` | 64 | 262144 | 512 | 0.01831 | 582600 | 583300 | 581900 | 581700 | 54.54 | 26.1 |
| `short_notes_crossing` | 1 | 4096 | 128 | 0.7207 | 3700 | 3705 | 3992 | 3984 | 1.494 | 3.7 |
| `short_notes_crossing` | 1 | 4096 | 512 | 0.7205 | 14800 | 15040 | 15470 | 15480 | 1.451 | 3.7 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 159000 µs で、締め切り 2666.7 µs の 59.62 倍。
- `all_notes_sounding` (512 フレーム): いちばん遅いブロックが 619800 µs で、締め切り 10666.7 µs の 58.1 倍。
- `all_notes_resumed` (128 フレーム): いちばん遅いブロックが 152100 µs で、締め切り 2666.7 µs の 57.04 倍。
- `all_notes_resumed` (512 フレーム): いちばん遅いブロックが 581700 µs で、締め切り 10666.7 µs の 54.54 倍。
- `short_notes_crossing` (128 フレーム): いちばん遅いブロックが 3984 µs で、締め切り 2666.7 µs の 1.494 倍。
- `short_notes_crossing` (512 フレーム): いちばん遅いブロックが 15480 µs で、締め切り 10666.7 µs の 1.451 倍。

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 2,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "b7007a4",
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
      "peak_rss_bytes": 2228224,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1525.0,
          "mean_block_us": 1.748,
          "median_block_us": 1.875,
          "p99_block_us": 2.542,
          "worst_block_us": 2.542,
          "worst_block_us_any_run": 18.67,
          "worst_block_load": 0.0009532
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1842.0,
          "mean_block_us": 5.792,
          "median_block_us": 6.25,
          "p99_block_us": 8.625,
          "worst_block_us": 8.584,
          "worst_block_us_any_run": 23.62,
          "worst_block_load": 0.0008048
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 2228224,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 974.8,
          "mean_block_us": 2.736,
          "median_block_us": 2.875,
          "p99_block_us": 3.5,
          "worst_block_us": 3.5,
          "worst_block_us_any_run": 20.71,
          "worst_block_load": 0.001313
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1086.0,
          "mean_block_us": 9.823,
          "median_block_us": 10.21,
          "p99_block_us": 12.46,
          "worst_block_us": 12.38,
          "worst_block_us_any_run": 27.21,
          "worst_block_load": 0.00116
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 2195456,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 9898.0,
          "mean_block_us": 0.2694,
          "median_block_us": 0.333,
          "p99_block_us": 0.417,
          "worst_block_us": 0.417,
          "worst_block_us_any_run": 16.62,
          "worst_block_load": 0.0001564
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 14270.0,
          "mean_block_us": 0.7474,
          "median_block_us": 1.042,
          "p99_block_us": 1.166,
          "worst_block_us": 1.125,
          "worst_block_us_any_run": 16.79,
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
      "peak_rss_bytes": 2195456,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4367.0,
          "mean_block_us": 0.6107,
          "median_block_us": 1.0,
          "p99_block_us": 1.084,
          "worst_block_us": 1.084,
          "worst_block_us_any_run": 15.79,
          "worst_block_load": 0.0004065
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5039.0,
          "mean_block_us": 2.117,
          "median_block_us": 3.708,
          "p99_block_us": 3.875,
          "worst_block_us": 3.875,
          "worst_block_us_any_run": 18.38,
          "worst_block_load": 0.0003633
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.56,
      "peak_rss_bytes": 2195456,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5751.0,
          "mean_block_us": 0.4637,
          "median_block_us": 0.75,
          "p99_block_us": 0.792,
          "worst_block_us": 0.792,
          "worst_block_us_any_run": 15.96,
          "worst_block_load": 0.000297
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6928.0,
          "mean_block_us": 1.54,
          "median_block_us": 2.625,
          "p99_block_us": 2.667,
          "worst_block_us": 2.667,
          "worst_block_us_any_run": 14.71,
          "worst_block_load": 0.00025
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 2195456,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3731.0,
          "mean_block_us": 0.7148,
          "median_block_us": 0.791,
          "p99_block_us": 0.875,
          "worst_block_us": 0.834,
          "worst_block_us_any_run": 16.42,
          "worst_block_load": 0.0003127
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4233.0,
          "mean_block_us": 2.52,
          "median_block_us": 2.833,
          "p99_block_us": 2.958,
          "worst_block_us": 2.875,
          "worst_block_us_any_run": 15.75,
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
      "peak_rss_bytes": 3080192,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 14.3,
          "mean_block_us": 186.5,
          "median_block_us": 184.7,
          "p99_block_us": 205.5,
          "worst_block_us": 209.8,
          "worst_block_us_any_run": 281.2,
          "worst_block_load": 0.07869
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 15.01,
          "mean_block_us": 710.8,
          "median_block_us": 707.2,
          "p99_block_us": 745.1,
          "worst_block_us": 744.6,
          "worst_block_us_any_run": 811.4,
          "worst_block_load": 0.06981
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -14.51,
      "peak_rss_bytes": 27377664,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.01688,
          "mean_block_us": 157900.0,
          "median_block_us": 158300.0,
          "p99_block_us": 158900.0,
          "worst_block_us": 159000.0,
          "worst_block_us_any_run": 170100.0,
          "worst_block_load": 59.62
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.01727,
          "mean_block_us": 617500.0,
          "median_block_us": 620300.0,
          "p99_block_us": 614400.0,
          "worst_block_us": 619800.0,
          "worst_block_us_any_run": 620800.0,
          "worst_block_load": 58.1
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 27328512,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 69.12,
          "mean_block_us": 38.58,
          "median_block_us": 38.46,
          "p99_block_us": 41.75,
          "worst_block_us": 43.42,
          "worst_block_us_any_run": 59.75,
          "worst_block_load": 0.01628
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 76.96,
          "mean_block_us": 138.6,
          "median_block_us": 139.2,
          "p99_block_us": 144.3,
          "worst_block_us": 145.8,
          "worst_block_us_any_run": 163.6,
          "worst_block_load": 0.01366
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 3080192,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2393.0,
          "mean_block_us": 1.114,
          "median_block_us": 1.125,
          "p99_block_us": 1.167,
          "worst_block_us": 1.167,
          "worst_block_us_any_run": 1.541,
          "worst_block_load": 0.0004376
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2573.0,
          "mean_block_us": 4.146,
          "median_block_us": 4.125,
          "p99_block_us": 4.208,
          "worst_block_us": 4.167,
          "worst_block_us_any_run": 7.625,
          "worst_block_load": 0.0003907
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -13.66,
      "peak_rss_bytes": 27377664,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.01755,
          "mean_block_us": 152000.0,
          "median_block_us": 151500.0,
          "p99_block_us": 152400.0,
          "worst_block_us": 152100.0,
          "worst_block_us_any_run": 153100.0,
          "worst_block_load": 57.04
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.01831,
          "mean_block_us": 582600.0,
          "median_block_us": 583300.0,
          "p99_block_us": 581900.0,
          "worst_block_us": 581700.0,
          "worst_block_us_any_run": 619000.0,
          "worst_block_load": 54.54
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": null,
      "peak_rss_bytes": 3833856,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.7207,
          "mean_block_us": 3700.0,
          "median_block_us": 3705.0,
          "p99_block_us": 3992.0,
          "worst_block_us": 3984.0,
          "worst_block_us_any_run": 4323.0,
          "worst_block_load": 1.494
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.7205,
          "mean_block_us": 14800.0,
          "median_block_us": 15040.0,
          "p99_block_us": 15470.0,
          "worst_block_us": 15480.0,
          "worst_block_us_any_run": 16650.0,
          "worst_block_load": 1.451
        }
      ]
    }
  ]
}
```
