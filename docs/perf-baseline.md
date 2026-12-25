# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `5d6b4e4` |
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
| `demo_drop` | 6 | 32 | 128 | 1169 | 2.282 | 2.25 | 4.042 | 3.792 | 0.001422 | 3.7 |
| `demo_drop` | 6 | 32 | 512 | 1219 | 8.748 | 8.417 | 15.67 | 11.96 | 0.001121 | 3.7 |
| `demo_shaped` | 6 | 32 | 128 | 734.4 | 3.631 | 3.416 | 5.625 | 5.375 | 0.002016 | 3.8 |
| `demo_shaped` | 6 | 32 | 512 | 750.1 | 14.22 | 13.21 | 21.12 | 18.83 | 0.001766 | 3.8 |
| `solo_saw` | 1 | 1 | 128 | 6593 | 0.4045 | 0.583 | 1.208 | 1.25 | 0.0004688 | 3.8 |
| `solo_saw` | 1 | 1 | 512 | 7204 | 1.481 | 2.333 | 4.291 | 2.667 | 0.00025 | 3.8 |
| `solo_kick` | 1 | 1 | 128 | 5878 | 0.4537 | 0.667 | 0.834 | 0.958 | 0.0003593 | 3.8 |
| `solo_kick` | 1 | 1 | 512 | 5785 | 1.844 | 3.125 | 3.292 | 3.083 | 0.000289 | 3.8 |
| `solo_hat` | 1 | 1 | 128 | 6072 | 0.4392 | 0.708 | 0.792 | 0.916 | 0.0003435 | 3.8 |
| `solo_hat` | 1 | 1 | 512 | 5861 | 1.82 | 3.125 | 3.209 | 3.333 | 0.0003125 | 3.8 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 2053 | 1.299 | 1.334 | 1.667 | 1.959 | 0.0007346 | 3.8 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 2276 | 4.686 | 5.458 | 6.041 | 5.541 | 0.0005195 | 3.8 |
| `all_tracks_busy` | 64 | 4096 | 128 | 10.92 | 244.3 | 230.1 | 475 | 489.2 | 0.1835 | 4.9 |
| `all_tracks_busy` | 64 | 4096 | 512 | 10.83 | 984.8 | 926.9 | 1434 | 1428 | 0.1339 | 4.9 |
| `all_notes_sounding` | 64 | 262144 | 128 | 1.417 | 1882 | 1375 | 1449 | 5333 | 2 | 27.8 |
| `all_notes_sounding` | 64 | 262144 | 512 | 1.412 | 7553 | 9601 | 5505 | 9440 | 0.885 | 27.8 |
| `all_notes_waiting` | 64 | 262144 | 128 | 75.48 | 35.33 | 35.25 | 35.54 | 47.33 | 0.01775 | 27.9 |
| `all_notes_waiting` | 64 | 262144 | 512 | 86.63 | 123.1 | 122.9 | 125.4 | 134.5 | 0.01261 | 27.9 |
| `all_notes_unheard` | 1 | 4096 | 128 | 1488 | 1.792 | 1.792 | 1.834 | 2 | 0.00075 | 4.8 |
| `all_notes_unheard` | 1 | 4096 | 512 | 1525 | 6.995 | 7 | 7.084 | 7.167 | 0.0006719 | 4.8 |
| `short_notes_crossing` | 1 | 4096 | 128 | 3.972 | 671.4 | 670.8 | 731.1 | 732.1 | 0.2745 | 4.5 |
| `short_notes_crossing` | 1 | 4096 | 512 | 3.947 | 2702 | 2729 | 2828 | 2858 | 0.268 | 4.5 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 5333 µs で、締め切り 2666.7 µs の 2 倍。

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 20260 | 20730 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 2.542 | 5.125 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 3.25 | 44550 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "5d6b4e4",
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
      "peak_rss_bytes": 3833856,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1169.0,
          "mean_block_us": 2.282,
          "median_block_us": 2.25,
          "p99_block_us": 4.042,
          "worst_block_us": 3.792,
          "worst_block_us_any_run": 44.17,
          "worst_block_load": 0.001422
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1219.0,
          "mean_block_us": 8.748,
          "median_block_us": 8.417,
          "p99_block_us": 15.67,
          "worst_block_us": 11.96,
          "worst_block_us_any_run": 10970.0,
          "worst_block_load": 0.001121
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 3997696,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 734.4,
          "mean_block_us": 3.631,
          "median_block_us": 3.416,
          "p99_block_us": 5.625,
          "worst_block_us": 5.375,
          "worst_block_us_any_run": 4943.0,
          "worst_block_load": 0.002016
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 750.1,
          "mean_block_us": 14.22,
          "median_block_us": 13.21,
          "p99_block_us": 21.12,
          "worst_block_us": 18.83,
          "worst_block_us_any_run": 5209.0,
          "worst_block_load": 0.001766
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 3948544,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6593.0,
          "mean_block_us": 0.4045,
          "median_block_us": 0.583,
          "p99_block_us": 1.208,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 4.208,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 7204.0,
          "mean_block_us": 1.481,
          "median_block_us": 2.333,
          "p99_block_us": 4.291,
          "worst_block_us": 2.667,
          "worst_block_us_any_run": 7.417,
          "worst_block_load": 0.00025
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 3948544,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5878.0,
          "mean_block_us": 0.4537,
          "median_block_us": 0.667,
          "p99_block_us": 0.834,
          "worst_block_us": 0.958,
          "worst_block_us_any_run": 3.834,
          "worst_block_load": 0.0003593
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5785.0,
          "mean_block_us": 1.844,
          "median_block_us": 3.125,
          "p99_block_us": 3.292,
          "worst_block_us": 3.083,
          "worst_block_us_any_run": 6.583,
          "worst_block_load": 0.000289
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3948544,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6072.0,
          "mean_block_us": 0.4392,
          "median_block_us": 0.708,
          "p99_block_us": 0.792,
          "worst_block_us": 0.916,
          "worst_block_us_any_run": 4.583,
          "worst_block_load": 0.0003435
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5861.0,
          "mean_block_us": 1.82,
          "median_block_us": 3.125,
          "p99_block_us": 3.209,
          "worst_block_us": 3.333,
          "worst_block_us_any_run": 18.62,
          "worst_block_load": 0.0003125
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 3948544,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2053.0,
          "mean_block_us": 1.299,
          "median_block_us": 1.334,
          "p99_block_us": 1.667,
          "worst_block_us": 1.959,
          "worst_block_us_any_run": 15250.0,
          "worst_block_load": 0.0007346
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2276.0,
          "mean_block_us": 4.686,
          "median_block_us": 5.458,
          "p99_block_us": 6.041,
          "worst_block_us": 5.541,
          "worst_block_us_any_run": 4163.0,
          "worst_block_load": 0.0005195
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 5111808,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 10.92,
          "mean_block_us": 244.3,
          "median_block_us": 230.1,
          "p99_block_us": 475.0,
          "worst_block_us": 489.2,
          "worst_block_us_any_run": 11190.0,
          "worst_block_load": 0.1835
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 10.83,
          "mean_block_us": 984.8,
          "median_block_us": 926.9,
          "p99_block_us": 1434.0,
          "worst_block_us": 1428.0,
          "worst_block_us_any_run": 3881.0,
          "worst_block_load": 0.1339
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 29130752,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.417,
          "mean_block_us": 1882.0,
          "median_block_us": 1375.0,
          "p99_block_us": 1449.0,
          "worst_block_us": 5333.0,
          "worst_block_us_any_run": 7331.0,
          "worst_block_load": 2.0
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.412,
          "mean_block_us": 7553.0,
          "median_block_us": 9601.0,
          "p99_block_us": 5505.0,
          "worst_block_us": 9440.0,
          "worst_block_us_any_run": 10740.0,
          "worst_block_load": 0.885
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 29261824,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 75.48,
          "mean_block_us": 35.33,
          "median_block_us": 35.25,
          "p99_block_us": 35.54,
          "worst_block_us": 47.33,
          "worst_block_us_any_run": 1214.0,
          "worst_block_load": 0.01775
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 86.63,
          "mean_block_us": 123.1,
          "median_block_us": 122.9,
          "p99_block_us": 125.4,
          "worst_block_us": 134.5,
          "worst_block_us_any_run": 14640.0,
          "worst_block_load": 0.01261
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 5013504,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1488.0,
          "mean_block_us": 1.792,
          "median_block_us": 1.792,
          "p99_block_us": 1.834,
          "worst_block_us": 2.0,
          "worst_block_us_any_run": 4.333,
          "worst_block_load": 0.00075
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1525.0,
          "mean_block_us": 6.995,
          "median_block_us": 7.0,
          "p99_block_us": 7.084,
          "worst_block_us": 7.167,
          "worst_block_us_any_run": 10790.0,
          "worst_block_load": 0.0006719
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
          "realtime_factor": 3.972,
          "mean_block_us": 671.4,
          "median_block_us": 670.8,
          "p99_block_us": 731.1,
          "worst_block_us": 732.1,
          "worst_block_us_any_run": 18940.0,
          "worst_block_load": 0.2745
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.947,
          "mean_block_us": 2702.0,
          "median_block_us": 2729.0,
          "p99_block_us": 2828.0,
          "worst_block_us": 2858.0,
          "worst_block_us_any_run": 7899.0,
          "worst_block_load": 0.268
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
      "median_us": 20260.0,
      "worst_us": 20730.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.542,
      "worst_us": 5.125
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 3.25,
      "worst_us": 44550.0
    }
  ]
}
```
