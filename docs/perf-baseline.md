# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-24 |
| commit | `31dae56` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |

## 読み方

- **realtime factor** — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。
- **mean / p99 / worst (µs)** — 1 ブロックの `Engine::render` にかかった時間。worst は、繰り返した回ごとの
  最大のうち最小のもの (割り込みなどの外乱を除いた、処理そのものの最悪値)。
- **load** — worst を、そのブロックの締め切り (128 フレームで 2666.7 µs、512 フレームで 10666.7 µs) で割ったもの。
  1 を超えると音が途切れる。
- **peak RSS (MiB)** — プロジェクトを組み立てて書き出し終えるまでの、プロセスの最大メモリ。
  `render` の中ではメモリを確保しない (`aoto-engine/tests/realtime.rs`) ので、ほぼ `Project` とエンジンの大きさ。
- `all_` で始まらないものは、音の指紋 (`aoto-harness/tests/golden_audio.rs`) と同じプロジェクト。`all_tracks_busy` は上限の数の
  トラックがすべて 4 和音を鳴らし続けるもの、`all_notes_sounding` はコマンドが許す上限いっぱい
  (全トラックで上限の数のノートが同時に鳴る) のもの (`aoto-harness/src/projects.rs`)。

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

| プロジェクト | トラック | ノート | ブロック | realtime factor | mean µs | p99 µs | worst µs | load | peak RSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `demo_drop` | 6 | 32 | 128 | 582.8 | 4.575 | 6.166 | 6.125 | 0.002297 | 2.0 |
| `demo_drop` | 6 | 32 | 512 | 591.3 | 18.04 | 24.29 | 24.04 | 0.002254 | 2.0 |
| `demo_shaped` | 6 | 32 | 128 | 523.7 | 5.092 | 6.667 | 6.625 | 0.002484 | 2.0 |
| `demo_shaped` | 6 | 32 | 512 | 530.4 | 20.11 | 26.46 | 26.08 | 0.002445 | 2.0 |
| `solo_saw` | 1 | 1 | 128 | 4406 | 0.6052 | 0.958 | 0.958 | 0.0003593 | 2.0 |
| `solo_saw` | 1 | 1 | 512 | 4506 | 2.367 | 3.75 | 3.75 | 0.0003516 | 2.0 |
| `solo_kick` | 1 | 1 | 128 | 2586 | 1.031 | 1.834 | 1.875 | 0.0007031 | 2.0 |
| `solo_kick` | 1 | 1 | 512 | 2624 | 4.065 | 7.292 | 7.125 | 0.000668 | 2.0 |
| `solo_hat` | 1 | 1 | 128 | 3227 | 0.8265 | 1.333 | 1.334 | 0.0005003 | 2.0 |
| `solo_hat` | 1 | 1 | 512 | 3260 | 3.272 | 5.291 | 5.125 | 0.0004805 | 2.0 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 2790 | 0.9556 | 1.209 | 1.209 | 0.0004534 | 2.0 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 2795 | 3.816 | 4.833 | 4.709 | 0.0004415 | 2.0 |
| `all_tracks_busy` | 64 | 4096 | 128 | 5.036 | 529.5 | 577.1 | 584.9 | 0.2193 | 1.9 |
| `all_tracks_busy` | 64 | 4096 | 512 | 5.069 | 2104 | 2272 | 2273 | 0.2131 | 1.9 |
| `all_notes_sounding` | 64 | 262144 | 128 | 0.009186 | 290300 | 294600 | 289400 | 108.5 | 7.8 |
| `all_notes_sounding` | 64 | 262144 | 512 | 0.009323 | 1144000 | 1133000 | 1152000 | 108 | 7.8 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 289400 µs で、締め切り 2666.7 µs の 108.5 倍。
- `all_notes_sounding` (512 フレーム): いちばん遅いブロックが 1152000 µs で、締め切り 10666.7 µs の 108 倍。

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 1,
  "mode": "full",
  "date": "2026-12-24",
  "commit": "31dae56",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.39,
      "peak_rss_bytes": 2080768,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 582.8,
          "mean_block_us": 4.575,
          "p99_block_us": 6.166,
          "worst_block_us": 6.125,
          "worst_block_us_any_run": 40.62,
          "worst_block_load": 0.002297
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 591.3,
          "mean_block_us": 18.04,
          "p99_block_us": 24.29,
          "worst_block_us": 24.04,
          "worst_block_us_any_run": 78.88,
          "worst_block_load": 0.002254
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 2064384,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 523.7,
          "mean_block_us": 5.092,
          "p99_block_us": 6.667,
          "worst_block_us": 6.625,
          "worst_block_us_any_run": 24.04,
          "worst_block_load": 0.002484
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 530.4,
          "mean_block_us": 20.11,
          "p99_block_us": 26.46,
          "worst_block_us": 26.08,
          "worst_block_us_any_run": 106.2,
          "worst_block_load": 0.002445
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 2064384,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4406.0,
          "mean_block_us": 0.6052,
          "p99_block_us": 0.958,
          "worst_block_us": 0.958,
          "worst_block_us_any_run": 25.46,
          "worst_block_load": 0.0003593
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4506.0,
          "mean_block_us": 2.367,
          "p99_block_us": 3.75,
          "worst_block_us": 3.75,
          "worst_block_us_any_run": 17.42,
          "worst_block_load": 0.0003516
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 2064384,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2586.0,
          "mean_block_us": 1.031,
          "p99_block_us": 1.834,
          "worst_block_us": 1.875,
          "worst_block_us_any_run": 796.2,
          "worst_block_load": 0.0007031
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2624.0,
          "mean_block_us": 4.065,
          "p99_block_us": 7.292,
          "worst_block_us": 7.125,
          "worst_block_us_any_run": 20.79,
          "worst_block_load": 0.000668
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.56,
      "peak_rss_bytes": 2064384,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3227.0,
          "mean_block_us": 0.8265,
          "p99_block_us": 1.333,
          "worst_block_us": 1.334,
          "worst_block_us_any_run": 16.67,
          "worst_block_load": 0.0005003
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3260.0,
          "mean_block_us": 3.272,
          "p99_block_us": 5.291,
          "worst_block_us": 5.125,
          "worst_block_us_any_run": 19.96,
          "worst_block_load": 0.0004805
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 2048000,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2790.0,
          "mean_block_us": 0.9556,
          "p99_block_us": 1.209,
          "worst_block_us": 1.209,
          "worst_block_us_any_run": 17.71,
          "worst_block_load": 0.0004534
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2795.0,
          "mean_block_us": 3.816,
          "p99_block_us": 4.833,
          "worst_block_us": 4.709,
          "worst_block_us_any_run": 21.46,
          "worst_block_load": 0.0004415
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.75,
      "peak_rss_bytes": 2015232,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5.036,
          "mean_block_us": 529.5,
          "p99_block_us": 577.1,
          "worst_block_us": 584.9,
          "worst_block_us_any_run": 2113.0,
          "worst_block_load": 0.2193
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5.069,
          "mean_block_us": 2104.0,
          "p99_block_us": 2272.0,
          "worst_block_us": 2273.0,
          "worst_block_us_any_run": 3246.0,
          "worst_block_load": 0.2131
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -14.51,
      "peak_rss_bytes": 8159232,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.009186,
          "mean_block_us": 290300.0,
          "p99_block_us": 294600.0,
          "worst_block_us": 289400.0,
          "worst_block_us_any_run": 741800.0,
          "worst_block_load": 108.5
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.009323,
          "mean_block_us": 1144000.0,
          "p99_block_us": 1133000.0,
          "worst_block_us": 1152000.0,
          "worst_block_us_any_run": 1744000.0,
          "worst_block_load": 108.0
        }
      ]
    }
  ]
}
```
