# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `0ae6976` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |

## 読み方

- **realtime factor** — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。
- **mean / median / p99 / worst (µs)** — 1 ブロックの `Engine::render` にかかった時間。worst は、繰り返した回ごとの
  最大のうち最小のもの (割り込みなどの外乱を除いた、処理そのものの最悪値)。
- **load** — worst を、そのブロックの締め切り (128 フレームで 2666.7 µs、512 フレームで 10666.7 µs) で割ったもの。
  1 を超えると音が途切れる。
- **peak RSS (MiB)** — プロジェクトを組み立てて書き出し終えるまでの、プロセスの最大メモリ。
  `render` の中ではメモリを確保しない (`aoto-engine/tests/realtime.rs`) ので、ほぼ `Project` とエンジンの大きさ。
- `all_` で始まらないものは、音の指紋 (`aoto-harness/tests/golden_audio.rs`) と同じプロジェクト。`all_tracks_busy` は上限の数の
  トラックがすべて 4 和音を鳴らし続けるもの、`all_notes_sounding` はコマンドが許す上限いっぱい
  (全トラックで上限の数のノートが同時に鳴る) のもの (`aoto-harness/src/projects.rs`)。
- `all_notes_waiting` と `all_notes_unheard` は、1 音も鳴らないのに仕事がある状態。前者は上限の数のノートが
  全トラックで 3 拍めを待っている無音の区間、後者は 999 BPM・1/480 拍のループで上限の数のノートが
  同じフレームの中で始まって終わるもの (1 トラック)。この 2 つは基準と比べるだけでなく、ブロックの時間の
  **中央値 (median)** が締め切りを超えると `scripts/bench.sh` が失敗する (`--smoke` は時間を見ない)。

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
| `demo_drop` | 6 | 32 | 128 | 1168 | 2.283 | 2.458 | 3.375 | 3.375 | 0.001266 | 2.2 |
| `demo_drop` | 6 | 32 | 512 | 1362 | 7.832 | 8.5 | 11.79 | 11.54 | 0.001082 | 2.2 |
| `demo_shaped` | 6 | 32 | 128 | 704.4 | 3.786 | 3.958 | 4.833 | 4.667 | 0.00175 | 2.2 |
| `demo_shaped` | 6 | 32 | 512 | 781.9 | 13.64 | 14.08 | 18.04 | 17.04 | 0.001598 | 2.2 |
| `solo_saw` | 1 | 1 | 128 | 7655 | 0.3484 | 0.5 | 0.584 | 0.584 | 0.000219 | 2.2 |
| `solo_saw` | 1 | 1 | 512 | 9639 | 1.107 | 1.791 | 1.834 | 1.834 | 0.0001719 | 2.2 |
| `solo_kick` | 1 | 1 | 128 | 3883 | 0.6868 | 1.166 | 1.25 | 1.209 | 0.0004534 | 2.2 |
| `solo_kick` | 1 | 1 | 512 | 4383 | 2.433 | 4.25 | 4.541 | 4.417 | 0.0004141 | 2.2 |
| `solo_hat` | 1 | 1 | 128 | 4819 | 0.5533 | 0.916 | 0.959 | 0.959 | 0.0003596 | 2.2 |
| `solo_hat` | 1 | 1 | 512 | 5507 | 1.937 | 3.292 | 3.459 | 3.375 | 0.0003164 | 2.2 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 2647 | 1.007 | 1.166 | 1.209 | 1.25 | 0.0004688 | 2.2 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 2854 | 3.737 | 4.375 | 4.459 | 4.459 | 0.000418 | 2.2 |
| `all_tracks_busy` | 64 | 4096 | 128 | 10.11 | 263.7 | 262 | 298.5 | 307.5 | 0.1153 | 2.6 |
| `all_tracks_busy` | 64 | 4096 | 512 | 10.78 | 989 | 986.2 | 1036 | 1032 | 0.0967 | 2.6 |
| `all_notes_sounding` | 64 | 262144 | 128 | 0.0124 | 215000 | 215000 | 216300 | 216800 | 81.28 | 16.2 |
| `all_notes_sounding` | 64 | 262144 | 512 | 0.01278 | 834600 | 837600 | 831700 | 833300 | 78.12 | 16.2 |
| `all_notes_waiting` | 64 | 262144 | 128 | 3.652 | 730.2 | 727 | 748.1 | 746.8 | 0.28 | 16.2 |
| `all_notes_waiting` | 64 | 262144 | 512 | 12.16 | 877.2 | 874.2 | 893.2 | 894.5 | 0.08386 | 16.2 |
| `all_notes_unheard` | 1 | 4096 | 128 | 10.19 | 261.6 | 259.4 | 278.7 | 279.4 | 0.1048 | 2.5 |
| `all_notes_unheard` | 1 | 4096 | 512 | 10.53 | 1013 | 1012 | 1036 | 1039 | 0.09743 | 2.5 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 216800 µs で、締め切り 2666.7 µs の 81.28 倍。
- `all_notes_sounding` (512 フレーム): いちばん遅いブロックが 833300 µs で、締め切り 10666.7 µs の 78.12 倍。

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 2,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "0ae6976",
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
      "peak_rss_bytes": 2277376,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1168.0,
          "mean_block_us": 2.283,
          "median_block_us": 2.458,
          "p99_block_us": 3.375,
          "worst_block_us": 3.375,
          "worst_block_us_any_run": 19.46,
          "worst_block_load": 0.001266
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1362.0,
          "mean_block_us": 7.832,
          "median_block_us": 8.5,
          "p99_block_us": 11.79,
          "worst_block_us": 11.54,
          "worst_block_us_any_run": 27.38,
          "worst_block_load": 0.001082
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 2293760,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 704.4,
          "mean_block_us": 3.786,
          "median_block_us": 3.958,
          "p99_block_us": 4.833,
          "worst_block_us": 4.667,
          "worst_block_us_any_run": 35.71,
          "worst_block_load": 0.00175
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 781.9,
          "mean_block_us": 13.64,
          "median_block_us": 14.08,
          "p99_block_us": 18.04,
          "worst_block_us": 17.04,
          "worst_block_us_any_run": 35.92,
          "worst_block_load": 0.001598
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 2277376,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 7655.0,
          "mean_block_us": 0.3484,
          "median_block_us": 0.5,
          "p99_block_us": 0.584,
          "worst_block_us": 0.584,
          "worst_block_us_any_run": 14.25,
          "worst_block_load": 0.000219
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9639.0,
          "mean_block_us": 1.107,
          "median_block_us": 1.791,
          "p99_block_us": 1.834,
          "worst_block_us": 1.834,
          "worst_block_us_any_run": 16.29,
          "worst_block_load": 0.0001719
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 2277376,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3883.0,
          "mean_block_us": 0.6868,
          "median_block_us": 1.166,
          "p99_block_us": 1.25,
          "worst_block_us": 1.209,
          "worst_block_us_any_run": 19.75,
          "worst_block_load": 0.0004534
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4383.0,
          "mean_block_us": 2.433,
          "median_block_us": 4.25,
          "p99_block_us": 4.541,
          "worst_block_us": 4.417,
          "worst_block_us_any_run": 20.42,
          "worst_block_load": 0.0004141
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.56,
      "peak_rss_bytes": 2277376,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4819.0,
          "mean_block_us": 0.5533,
          "median_block_us": 0.916,
          "p99_block_us": 0.959,
          "worst_block_us": 0.959,
          "worst_block_us_any_run": 19.29,
          "worst_block_load": 0.0003596
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5507.0,
          "mean_block_us": 1.937,
          "median_block_us": 3.292,
          "p99_block_us": 3.459,
          "worst_block_us": 3.375,
          "worst_block_us_any_run": 19.0,
          "worst_block_load": 0.0003164
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 2277376,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2647.0,
          "mean_block_us": 1.007,
          "median_block_us": 1.166,
          "p99_block_us": 1.209,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 17.58,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2854.0,
          "mean_block_us": 3.737,
          "median_block_us": 4.375,
          "p99_block_us": 4.459,
          "worst_block_us": 4.459,
          "worst_block_us_any_run": 20.0,
          "worst_block_load": 0.000418
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.76,
      "peak_rss_bytes": 2719744,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 10.11,
          "mean_block_us": 263.7,
          "median_block_us": 262.0,
          "p99_block_us": 298.5,
          "worst_block_us": 307.5,
          "worst_block_us_any_run": 408.6,
          "worst_block_load": 0.1153
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 10.78,
          "mean_block_us": 989.0,
          "median_block_us": 986.2,
          "p99_block_us": 1036.0,
          "worst_block_us": 1032.0,
          "worst_block_us_any_run": 1467.0,
          "worst_block_load": 0.0967
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -14.51,
      "peak_rss_bytes": 16990208,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.0124,
          "mean_block_us": 215000.0,
          "median_block_us": 215000.0,
          "p99_block_us": 216300.0,
          "worst_block_us": 216800.0,
          "worst_block_us_any_run": 238100.0,
          "worst_block_load": 81.28
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.01278,
          "mean_block_us": 834600.0,
          "median_block_us": 837600.0,
          "p99_block_us": 831700.0,
          "worst_block_us": 833300.0,
          "worst_block_us_any_run": 1034000.0,
          "worst_block_load": 78.12
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 17039360,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.652,
          "mean_block_us": 730.2,
          "median_block_us": 727.0,
          "p99_block_us": 748.1,
          "worst_block_us": 746.8,
          "worst_block_us_any_run": 822.3,
          "worst_block_load": 0.28
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 12.16,
          "mean_block_us": 877.2,
          "median_block_us": 874.2,
          "p99_block_us": 893.2,
          "worst_block_us": 894.5,
          "worst_block_us_any_run": 1279.0,
          "worst_block_load": 0.08386
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 2654208,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 10.19,
          "mean_block_us": 261.6,
          "median_block_us": 259.4,
          "p99_block_us": 278.7,
          "worst_block_us": 279.4,
          "worst_block_us_any_run": 334.1,
          "worst_block_load": 0.1048
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 10.53,
          "mean_block_us": 1013.0,
          "median_block_us": 1012.0,
          "p99_block_us": 1036.0,
          "worst_block_us": 1039.0,
          "worst_block_us_any_run": 1117.0,
          "worst_block_load": 0.09743
        }
      ]
    }
  ]
}
```
