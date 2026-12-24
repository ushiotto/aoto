# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `e5ebe14` |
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
| `demo_drop` | 6 | 32 | 128 | 523.9 | 5.09 | 6.792 | 6.75 | 0.002531 | 2.1 |
| `demo_drop` | 6 | 32 | 512 | 541.4 | 19.7 | 26.33 | 24.75 | 0.00232 | 2.1 |
| `demo_shaped` | 6 | 32 | 128 | 474.4 | 5.621 | 7.375 | 6.959 | 0.00261 | 2.1 |
| `demo_shaped` | 6 | 32 | 512 | 517.6 | 20.61 | 26.88 | 26.58 | 0.002492 | 2.1 |
| `solo_saw` | 1 | 1 | 128 | 3999 | 0.6668 | 1.041 | 1.042 | 0.0003908 | 2.1 |
| `solo_saw` | 1 | 1 | 512 | 4055 | 2.63 | 4.125 | 3.917 | 0.0003672 | 2.1 |
| `solo_kick` | 1 | 1 | 128 | 2462 | 1.083 | 1.916 | 1.917 | 0.0007189 | 2.1 |
| `solo_kick` | 1 | 1 | 512 | 2266 | 4.708 | 8.25 | 7.916 | 0.0007421 | 2.1 |
| `solo_hat` | 1 | 1 | 128 | 2966 | 0.8992 | 1.417 | 1.417 | 0.0005314 | 2.1 |
| `solo_hat` | 1 | 1 | 512 | 2963 | 3.601 | 5.792 | 5.625 | 0.0005273 | 2.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 2627 | 1.015 | 1.292 | 1.292 | 0.0004845 | 2.1 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 2697 | 3.955 | 5.083 | 5.041 | 0.0004726 | 2.1 |
| `all_tracks_busy` | 64 | 4096 | 128 | 4.833 | 551.8 | 634.8 | 629.8 | 0.2362 | 2.5 |
| `all_tracks_busy` | 64 | 4096 | 512 | 4.801 | 2222 | 2439 | 2421 | 0.2269 | 2.5 |
| `all_notes_sounding` | 64 | 262144 | 128 | 0.008418 | 316800 | 325500 | 310600 | 116.5 | 15.7 |
| `all_notes_sounding` | 64 | 262144 | 512 | 0.008577 | 1244000 | 1231000 | 1253000 | 117.5 | 15.7 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 310600 µs で、締め切り 2666.7 µs の 116.5 倍。
- `all_notes_sounding` (512 フレーム): いちばん遅いブロックが 1253000 µs で、締め切り 10666.7 µs の 117.5 倍。

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 1,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "e5ebe14",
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
      "peak_rss_bytes": 2179072,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 523.9,
          "mean_block_us": 5.09,
          "p99_block_us": 6.792,
          "worst_block_us": 6.75,
          "worst_block_us_any_run": 3742.0,
          "worst_block_load": 0.002531
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 541.4,
          "mean_block_us": 19.7,
          "p99_block_us": 26.33,
          "worst_block_us": 24.75,
          "worst_block_us_any_run": 13460.0,
          "worst_block_load": 0.00232
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 2162688,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 474.4,
          "mean_block_us": 5.621,
          "p99_block_us": 7.375,
          "worst_block_us": 6.959,
          "worst_block_us_any_run": 27.79,
          "worst_block_load": 0.00261
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 517.6,
          "mean_block_us": 20.61,
          "p99_block_us": 26.88,
          "worst_block_us": 26.58,
          "worst_block_us_any_run": 1322.0,
          "worst_block_load": 0.002492
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 2162688,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3999.0,
          "mean_block_us": 0.6668,
          "p99_block_us": 1.041,
          "worst_block_us": 1.042,
          "worst_block_us_any_run": 12.21,
          "worst_block_load": 0.0003908
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4055.0,
          "mean_block_us": 2.63,
          "p99_block_us": 4.125,
          "worst_block_us": 3.917,
          "worst_block_us_any_run": 17.04,
          "worst_block_load": 0.0003672
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 2162688,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2462.0,
          "mean_block_us": 1.083,
          "p99_block_us": 1.916,
          "worst_block_us": 1.917,
          "worst_block_us_any_run": 23.21,
          "worst_block_load": 0.0007189
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2266.0,
          "mean_block_us": 4.708,
          "p99_block_us": 8.25,
          "worst_block_us": 7.916,
          "worst_block_us_any_run": 17.42,
          "worst_block_load": 0.0007421
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.56,
      "peak_rss_bytes": 2162688,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2966.0,
          "mean_block_us": 0.8992,
          "p99_block_us": 1.417,
          "worst_block_us": 1.417,
          "worst_block_us_any_run": 15.08,
          "worst_block_load": 0.0005314
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2963.0,
          "mean_block_us": 3.601,
          "p99_block_us": 5.792,
          "worst_block_us": 5.625,
          "worst_block_us_any_run": 75.42,
          "worst_block_load": 0.0005273
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 2179072,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2627.0,
          "mean_block_us": 1.015,
          "p99_block_us": 1.292,
          "worst_block_us": 1.292,
          "worst_block_us_any_run": 16.38,
          "worst_block_load": 0.0004845
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2697.0,
          "mean_block_us": 3.955,
          "p99_block_us": 5.083,
          "worst_block_us": 5.041,
          "worst_block_us_any_run": 16.29,
          "worst_block_load": 0.0004726
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.75,
      "peak_rss_bytes": 2572288,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4.833,
          "mean_block_us": 551.8,
          "p99_block_us": 634.8,
          "worst_block_us": 629.8,
          "worst_block_us_any_run": 11530.0,
          "worst_block_load": 0.2362
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4.801,
          "mean_block_us": 2222.0,
          "p99_block_us": 2439.0,
          "worst_block_us": 2421.0,
          "worst_block_us_any_run": 5354.0,
          "worst_block_load": 0.2269
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -14.51,
      "peak_rss_bytes": 16482304,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.008418,
          "mean_block_us": 316800.0,
          "p99_block_us": 325500.0,
          "worst_block_us": 310600.0,
          "worst_block_us_any_run": 584000.0,
          "worst_block_load": 116.5
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.008577,
          "mean_block_us": 1244000.0,
          "p99_block_us": 1231000.0,
          "worst_block_us": 1253000.0,
          "worst_block_us_any_run": 1387000.0,
          "worst_block_load": 117.5
        }
      ]
    }
  ]
}
```
