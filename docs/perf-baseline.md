# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `a50ed35` |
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
| `demo_drop` | 6 | 32 | 128 | 1137 | 2.345 | 3.417 | 3.458 | 0.001297 | 2.2 |
| `demo_drop` | 6 | 32 | 512 | 1332 | 8.005 | 12 | 11.88 | 0.001113 | 2.2 |
| `demo_shaped` | 6 | 32 | 128 | 688.1 | 3.876 | 4.958 | 4.875 | 0.001828 | 2.2 |
| `demo_shaped` | 6 | 32 | 512 | 764.1 | 13.96 | 17.88 | 17.67 | 0.001656 | 2.2 |
| `solo_saw` | 1 | 1 | 128 | 7382 | 0.3612 | 0.584 | 0.584 | 0.000219 | 2.2 |
| `solo_saw` | 1 | 1 | 512 | 9307 | 1.146 | 1.958 | 1.875 | 0.0001758 | 2.2 |
| `solo_kick` | 1 | 1 | 128 | 3848 | 0.693 | 1.291 | 1.25 | 0.0004688 | 2.2 |
| `solo_kick` | 1 | 1 | 512 | 4323 | 2.467 | 4.583 | 4.583 | 0.0004297 | 2.2 |
| `solo_hat` | 1 | 1 | 128 | 4780 | 0.5579 | 1.041 | 1 | 0.000375 | 2.1 |
| `solo_hat` | 1 | 1 | 512 | 5471 | 1.95 | 3.542 | 3.459 | 0.0003243 | 2.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 2567 | 1.039 | 1.25 | 1.25 | 0.0004688 | 2.2 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 2786 | 3.828 | 4.625 | 4.5 | 0.0004219 | 2.2 |
| `all_tracks_busy` | 64 | 4096 | 128 | 9.934 | 268.5 | 289.8 | 292.1 | 0.1095 | 2.5 |
| `all_tracks_busy` | 64 | 4096 | 512 | 10.75 | 992.7 | 1032 | 1034 | 0.09693 | 2.5 |
| `all_notes_sounding` | 64 | 262144 | 128 | 0.01248 | 213700 | 215500 | 215600 | 80.85 | 15.9 |
| `all_notes_sounding` | 64 | 262144 | 512 | 0.01204 | 885800 | 864500 | 859800 | 80.61 | 15.9 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 215600 µs で、締め切り 2666.7 µs の 80.85 倍。
- `all_notes_sounding` (512 フレーム): いちばん遅いブロックが 859800 µs で、締め切り 10666.7 µs の 80.61 倍。

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 1,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "a50ed35",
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
          "realtime_factor": 1137.0,
          "mean_block_us": 2.345,
          "p99_block_us": 3.417,
          "worst_block_us": 3.458,
          "worst_block_us_any_run": 157.2,
          "worst_block_load": 0.001297
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1332.0,
          "mean_block_us": 8.005,
          "p99_block_us": 12.0,
          "worst_block_us": 11.88,
          "worst_block_us_any_run": 39.08,
          "worst_block_load": 0.001113
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 2277376,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 688.1,
          "mean_block_us": 3.876,
          "p99_block_us": 4.958,
          "worst_block_us": 4.875,
          "worst_block_us_any_run": 19.62,
          "worst_block_load": 0.001828
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 764.1,
          "mean_block_us": 13.96,
          "p99_block_us": 17.88,
          "worst_block_us": 17.67,
          "worst_block_us_any_run": 34.21,
          "worst_block_load": 0.001656
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 2260992,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 7382.0,
          "mean_block_us": 0.3612,
          "p99_block_us": 0.584,
          "worst_block_us": 0.584,
          "worst_block_us_any_run": 37.08,
          "worst_block_load": 0.000219
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9307.0,
          "mean_block_us": 1.146,
          "p99_block_us": 1.958,
          "worst_block_us": 1.875,
          "worst_block_us_any_run": 13.46,
          "worst_block_load": 0.0001758
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 2260992,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3848.0,
          "mean_block_us": 0.693,
          "p99_block_us": 1.291,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 13.25,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4323.0,
          "mean_block_us": 2.467,
          "p99_block_us": 4.583,
          "worst_block_us": 4.583,
          "worst_block_us_any_run": 17.38,
          "worst_block_load": 0.0004297
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.56,
      "peak_rss_bytes": 2228224,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4780.0,
          "mean_block_us": 0.5579,
          "p99_block_us": 1.041,
          "worst_block_us": 1.0,
          "worst_block_us_any_run": 13.38,
          "worst_block_load": 0.000375
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5471.0,
          "mean_block_us": 1.95,
          "p99_block_us": 3.542,
          "worst_block_us": 3.459,
          "worst_block_us_any_run": 19.12,
          "worst_block_load": 0.0003243
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 2260992,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2567.0,
          "mean_block_us": 1.039,
          "p99_block_us": 1.25,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 14.17,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2786.0,
          "mean_block_us": 3.828,
          "p99_block_us": 4.625,
          "worst_block_us": 4.5,
          "worst_block_us_any_run": 17.58,
          "worst_block_load": 0.0004219
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.76,
      "peak_rss_bytes": 2621440,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 9.934,
          "mean_block_us": 268.5,
          "p99_block_us": 289.8,
          "worst_block_us": 292.1,
          "worst_block_us_any_run": 395.5,
          "worst_block_load": 0.1095
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 10.75,
          "mean_block_us": 992.7,
          "p99_block_us": 1032.0,
          "worst_block_us": 1034.0,
          "worst_block_us_any_run": 1423.0,
          "worst_block_load": 0.09693
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -14.51,
      "peak_rss_bytes": 16678912,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.01248,
          "mean_block_us": 213700.0,
          "p99_block_us": 215500.0,
          "worst_block_us": 215600.0,
          "worst_block_us_any_run": 236100.0,
          "worst_block_load": 80.85
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.01204,
          "mean_block_us": 885800.0,
          "p99_block_us": 864500.0,
          "worst_block_us": 859800.0,
          "worst_block_us_any_run": 927000.0,
          "worst_block_load": 80.61
        }
      ]
    }
  ]
}
```
