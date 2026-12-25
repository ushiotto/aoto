# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `45ffcdd` |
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
| `demo_drop` | 6 | 32 | 128 | 1169 | 2.281 | 2.25 | 4 | 3.834 | 0.001438 | 3.6 |
| `demo_drop` | 6 | 32 | 512 | 1316 | 8.108 | 8.292 | 11.58 | 11.96 | 0.001121 | 3.6 |
| `demo_shaped` | 6 | 32 | 128 | 636.3 | 4.191 | 3.917 | 6.125 | 6.375 | 0.002391 | 3.8 |
| `demo_shaped` | 6 | 32 | 512 | 635.6 | 16.78 | 15.33 | 22.96 | 22.96 | 0.002152 | 3.8 |
| `solo_saw` | 1 | 1 | 128 | 6732 | 0.3961 | 0.583 | 0.667 | 1.167 | 0.0004376 | 3.7 |
| `solo_saw` | 1 | 1 | 512 | 7424 | 1.437 | 2.333 | 2.458 | 3 | 0.0002813 | 3.7 |
| `solo_kick` | 1 | 1 | 128 | 5294 | 0.5037 | 0.75 | 0.916 | 1 | 0.000375 | 3.7 |
| `solo_kick` | 1 | 1 | 512 | 5772 | 1.848 | 3.125 | 3.292 | 3.458 | 0.0003242 | 3.7 |
| `solo_hat` | 1 | 1 | 128 | 5397 | 0.4941 | 0.791 | 0.875 | 1 | 0.000375 | 3.6 |
| `solo_hat` | 1 | 1 | 512 | 5870 | 1.817 | 3.125 | 3.209 | 3.333 | 0.0003125 | 3.6 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 1658 | 1.609 | 1.833 | 1.959 | 2.459 | 0.0009221 | 3.5 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 1676 | 6.366 | 7.417 | 7.625 | 8.083 | 0.0007578 | 3.5 |
| `all_tracks_busy` | 64 | 4096 | 128 | 9.672 | 275.7 | 261.8 | 505.7 | 510.6 | 0.1915 | 4.8 |
| `all_tracks_busy` | 64 | 4096 | 512 | 9.502 | 1123 | 1057 | 1565 | 1583 | 0.1484 | 4.8 |
| `all_notes_sounding` | 64 | 262144 | 128 | 1.396 | 1910 | 1406 | 1474 | 5374 | 2.015 | 27.7 |
| `all_notes_sounding` | 64 | 262144 | 512 | 1.29 | 8267 | 10860 | 5672 | 9643 | 0.9041 | 27.7 |
| `all_notes_waiting` | 64 | 262144 | 128 | 73.2 | 36.43 | 36.38 | 36.67 | 48.67 | 0.01825 | 28.2 |
| `all_notes_waiting` | 64 | 262144 | 512 | 84.49 | 126.3 | 126 | 128.1 | 138 | 0.01294 | 28.2 |
| `all_notes_unheard` | 1 | 4096 | 128 | 1476 | 1.807 | 1.792 | 1.875 | 2.042 | 0.0007658 | 4.8 |
| `all_notes_unheard` | 1 | 4096 | 512 | 1541 | 6.923 | 6.917 | 7 | 7.084 | 0.0006641 | 4.8 |
| `short_notes_crossing` | 1 | 4096 | 128 | 3.936 | 677.5 | 676.2 | 736.1 | 738.3 | 0.2769 | 4.9 |
| `short_notes_crossing` | 1 | 4096 | 512 | 3.965 | 2690 | 2709 | 2816 | 2860 | 0.2681 | 4.9 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 5374 µs で、締め切り 2666.7 µs の 2.015 倍。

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 20380 | 20910 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 2.5 | 5.334 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 3.25 | 43740 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "45ffcdd",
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
      "peak_rss_bytes": 3751936,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1169.0,
          "mean_block_us": 2.281,
          "median_block_us": 2.25,
          "p99_block_us": 4.0,
          "worst_block_us": 3.834,
          "worst_block_us_any_run": 2698.0,
          "worst_block_load": 0.001438
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1316.0,
          "mean_block_us": 8.108,
          "median_block_us": 8.292,
          "p99_block_us": 11.58,
          "worst_block_us": 11.96,
          "worst_block_us_any_run": 5979.0,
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
      "peak_rss_bytes": 3948544,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 636.3,
          "mean_block_us": 4.191,
          "median_block_us": 3.917,
          "p99_block_us": 6.125,
          "worst_block_us": 6.375,
          "worst_block_us_any_run": 37.12,
          "worst_block_load": 0.002391
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 635.6,
          "mean_block_us": 16.78,
          "median_block_us": 15.33,
          "p99_block_us": 22.96,
          "worst_block_us": 22.96,
          "worst_block_us_any_run": 162.5,
          "worst_block_load": 0.002152
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 3899392,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6732.0,
          "mean_block_us": 0.3961,
          "median_block_us": 0.583,
          "p99_block_us": 0.667,
          "worst_block_us": 1.167,
          "worst_block_us_any_run": 1775.0,
          "worst_block_load": 0.0004376
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 7424.0,
          "mean_block_us": 1.437,
          "median_block_us": 2.333,
          "p99_block_us": 2.458,
          "worst_block_us": 3.0,
          "worst_block_us_any_run": 7.416,
          "worst_block_load": 0.0002813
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
          "realtime_factor": 5294.0,
          "mean_block_us": 0.5037,
          "median_block_us": 0.75,
          "p99_block_us": 0.916,
          "worst_block_us": 1.0,
          "worst_block_us_any_run": 9.167,
          "worst_block_load": 0.000375
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5772.0,
          "mean_block_us": 1.848,
          "median_block_us": 3.125,
          "p99_block_us": 3.292,
          "worst_block_us": 3.458,
          "worst_block_us_any_run": 99.0,
          "worst_block_load": 0.0003242
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3735552,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5397.0,
          "mean_block_us": 0.4941,
          "median_block_us": 0.791,
          "p99_block_us": 0.875,
          "worst_block_us": 1.0,
          "worst_block_us_any_run": 42.46,
          "worst_block_load": 0.000375
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5870.0,
          "mean_block_us": 1.817,
          "median_block_us": 3.125,
          "p99_block_us": 3.209,
          "worst_block_us": 3.333,
          "worst_block_us_any_run": 344.6,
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
      "peak_rss_bytes": 3702784,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1658.0,
          "mean_block_us": 1.609,
          "median_block_us": 1.833,
          "p99_block_us": 1.959,
          "worst_block_us": 2.459,
          "worst_block_us_any_run": 346.6,
          "worst_block_load": 0.0009221
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1676.0,
          "mean_block_us": 6.366,
          "median_block_us": 7.417,
          "p99_block_us": 7.625,
          "worst_block_us": 8.083,
          "worst_block_us_any_run": 206.2,
          "worst_block_load": 0.0007578
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 5079040,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 9.672,
          "mean_block_us": 275.7,
          "median_block_us": 261.8,
          "p99_block_us": 505.7,
          "worst_block_us": 510.6,
          "worst_block_us_any_run": 8648.0,
          "worst_block_load": 0.1915
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9.502,
          "mean_block_us": 1123.0,
          "median_block_us": 1057.0,
          "p99_block_us": 1565.0,
          "worst_block_us": 1583.0,
          "worst_block_us_any_run": 18970.0,
          "worst_block_load": 0.1484
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 29081600,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.396,
          "mean_block_us": 1910.0,
          "median_block_us": 1406.0,
          "p99_block_us": 1474.0,
          "worst_block_us": 5374.0,
          "worst_block_us_any_run": 5492.0,
          "worst_block_load": 2.015
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.29,
          "mean_block_us": 8267.0,
          "median_block_us": 10860.0,
          "p99_block_us": 5672.0,
          "worst_block_us": 9643.0,
          "worst_block_us_any_run": 11790.0,
          "worst_block_load": 0.9041
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 29622272,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 73.2,
          "mean_block_us": 36.43,
          "median_block_us": 36.38,
          "p99_block_us": 36.67,
          "worst_block_us": 48.67,
          "worst_block_us_any_run": 135.9,
          "worst_block_load": 0.01825
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 84.49,
          "mean_block_us": 126.3,
          "median_block_us": 126.0,
          "p99_block_us": 128.1,
          "worst_block_us": 138.0,
          "worst_block_us_any_run": 149.0,
          "worst_block_load": 0.01294
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 4980736,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1476.0,
          "mean_block_us": 1.807,
          "median_block_us": 1.792,
          "p99_block_us": 1.875,
          "worst_block_us": 2.042,
          "worst_block_us_any_run": 4.375,
          "worst_block_load": 0.0007658
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1541.0,
          "mean_block_us": 6.923,
          "median_block_us": 6.917,
          "p99_block_us": 7.0,
          "worst_block_us": 7.084,
          "worst_block_us_any_run": 55.83,
          "worst_block_load": 0.0006641
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": -71.38,
      "peak_rss_bytes": 5128192,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.936,
          "mean_block_us": 677.5,
          "median_block_us": 676.2,
          "p99_block_us": 736.1,
          "worst_block_us": 738.3,
          "worst_block_us_any_run": 1227.0,
          "worst_block_load": 0.2769
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.965,
          "mean_block_us": 2690.0,
          "median_block_us": 2709.0,
          "p99_block_us": 2816.0,
          "worst_block_us": 2860.0,
          "worst_block_us_any_run": 5407.0,
          "worst_block_load": 0.2681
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
      "median_us": 20380.0,
      "worst_us": 20910.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.5,
      "worst_us": 5.334
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 3.25,
      "worst_us": 43740.0
    }
  ]
}
```
