# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `84196ec` |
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
| `demo_drop` | 6 | 32 | 128 | 1557 | 1.713 | 1.833 | 2.5 | 2.459 | 0.0009221 | 2.4 |
| `demo_drop` | 6 | 32 | 512 | 1991 | 5.357 | 5.833 | 8.167 | 8.125 | 0.0007617 | 2.4 |
| `demo_shaped` | 6 | 32 | 128 | 975.4 | 2.734 | 2.833 | 3.5 | 3.459 | 0.001297 | 2.4 |
| `demo_shaped` | 6 | 32 | 512 | 1118 | 9.538 | 9.833 | 12.33 | 11.96 | 0.001121 | 2.4 |
| `solo_saw` | 1 | 1 | 128 | 11790 | 0.2261 | 0.291 | 0.375 | 0.375 | 0.0001406 | 2.3 |
| `solo_saw` | 1 | 1 | 512 | 17250 | 0.6185 | 0.916 | 1.041 | 1 | 0.00009375 | 2.3 |
| `solo_kick` | 1 | 1 | 128 | 4648 | 0.5737 | 0.958 | 1.042 | 1.084 | 0.0004065 | 2.3 |
| `solo_kick` | 1 | 1 | 512 | 5364 | 1.989 | 3.5 | 3.75 | 3.708 | 0.0003476 | 2.3 |
| `solo_hat` | 1 | 1 | 128 | 6318 | 0.4221 | 0.666 | 0.75 | 0.791 | 0.0002966 | 2.3 |
| `solo_hat` | 1 | 1 | 512 | 7535 | 1.416 | 2.458 | 2.542 | 2.542 | 0.0002383 | 2.3 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 4110 | 0.6488 | 0.708 | 0.792 | 0.833 | 0.0003124 | 2.3 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 4513 | 2.363 | 2.666 | 2.75 | 2.791 | 0.0002617 | 2.3 |
| `all_tracks_busy` | 64 | 4096 | 128 | 13.97 | 190.9 | 189.2 | 210.5 | 217.1 | 0.08142 | 3.5 |
| `all_tracks_busy` | 64 | 4096 | 512 | 14.66 | 727.5 | 726.2 | 765.2 | 767.2 | 0.07193 | 3.5 |
| `all_notes_sounding` | 64 | 262144 | 128 | 0.01683 | 158400 | 158700 | 159000 | 159100 | 59.66 | 26.4 |
| `all_notes_sounding` | 64 | 262144 | 512 | 0.0172 | 620000 | 622600 | 616800 | 620700 | 58.19 | 26.4 |
| `all_notes_waiting` | 64 | 262144 | 128 | 62.35 | 42.77 | 42.67 | 48.58 | 51.25 | 0.01922 | 26.4 |
| `all_notes_waiting` | 64 | 262144 | 512 | 69.66 | 153.1 | 152 | 163.8 | 158 | 0.01482 | 26.4 |
| `all_notes_unheard` | 1 | 4096 | 128 | 2378 | 1.122 | 1.125 | 1.167 | 1.25 | 0.0004688 | 3.1 |
| `all_notes_unheard` | 1 | 4096 | 512 | 2423 | 4.402 | 4.416 | 4.459 | 4.458 | 0.0004179 | 3.1 |
| `all_notes_resumed` | 64 | 262144 | 128 | 0.01753 | 152100 | 152100 | 152300 | 152400 | 57.15 | 26.4 |
| `all_notes_resumed` | 64 | 262144 | 512 | 0.01832 | 582300 | 582500 | 582000 | 582000 | 54.56 | 26.4 |
| `short_notes_crossing` | 1 | 4096 | 128 | 0.728 | 3663 | 3666 | 3960 | 3976 | 1.491 | 3.8 |
| `short_notes_crossing` | 1 | 4096 | 512 | 0.7269 | 14670 | 14920 | 15290 | 15320 | 1.436 | 3.8 |

## 締め切りに間に合わないもの

- `all_notes_sounding` (128 フレーム): いちばん遅いブロックが 159100 µs で、締め切り 2666.7 µs の 59.66 倍。
- `all_notes_sounding` (512 フレーム): いちばん遅いブロックが 620700 µs で、締め切り 10666.7 µs の 58.19 倍。
- `all_notes_resumed` (128 フレーム): いちばん遅いブロックが 152400 µs で、締め切り 2666.7 µs の 57.15 倍。
- `all_notes_resumed` (512 フレーム): いちばん遅いブロックが 582000 µs で、締め切り 10666.7 µs の 54.56 倍。
- `short_notes_crossing` (128 フレーム): いちばん遅いブロックが 3976 µs で、締め切り 2666.7 µs の 1.491 倍。
- `short_notes_crossing` (512 フレーム): いちばん遅いブロックが 15320 µs で、締め切り 10666.7 µs の 1.436 倍。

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 35880 | 36630 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 1.458 | 3.083 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 1.875 | 24870 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "84196ec",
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
      "peak_rss_bytes": 2490368,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1557.0,
          "mean_block_us": 1.713,
          "median_block_us": 1.833,
          "p99_block_us": 2.5,
          "worst_block_us": 2.459,
          "worst_block_us_any_run": 33.0,
          "worst_block_load": 0.0009221
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1991.0,
          "mean_block_us": 5.357,
          "median_block_us": 5.833,
          "p99_block_us": 8.167,
          "worst_block_us": 8.125,
          "worst_block_us_any_run": 103.2,
          "worst_block_load": 0.0007617
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 2490368,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 975.4,
          "mean_block_us": 2.734,
          "median_block_us": 2.833,
          "p99_block_us": 3.5,
          "worst_block_us": 3.459,
          "worst_block_us_any_run": 20.29,
          "worst_block_load": 0.001297
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1118.0,
          "mean_block_us": 9.538,
          "median_block_us": 9.833,
          "p99_block_us": 12.33,
          "worst_block_us": 11.96,
          "worst_block_us_any_run": 2084.0,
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
      "peak_rss_bytes": 2424832,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 11790.0,
          "mean_block_us": 0.2261,
          "median_block_us": 0.291,
          "p99_block_us": 0.375,
          "worst_block_us": 0.375,
          "worst_block_us_any_run": 14.04,
          "worst_block_load": 0.0001406
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 17250.0,
          "mean_block_us": 0.6185,
          "median_block_us": 0.916,
          "p99_block_us": 1.041,
          "worst_block_us": 1.0,
          "worst_block_us_any_run": 11.5,
          "worst_block_load": 0.00009375
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 2408448,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4648.0,
          "mean_block_us": 0.5737,
          "median_block_us": 0.958,
          "p99_block_us": 1.042,
          "worst_block_us": 1.084,
          "worst_block_us_any_run": 16.42,
          "worst_block_load": 0.0004065
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5364.0,
          "mean_block_us": 1.989,
          "median_block_us": 3.5,
          "p99_block_us": 3.75,
          "worst_block_us": 3.708,
          "worst_block_us_any_run": 19.62,
          "worst_block_load": 0.0003476
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.56,
      "peak_rss_bytes": 2424832,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6318.0,
          "mean_block_us": 0.4221,
          "median_block_us": 0.666,
          "p99_block_us": 0.75,
          "worst_block_us": 0.791,
          "worst_block_us_any_run": 38.96,
          "worst_block_load": 0.0002966
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 7535.0,
          "mean_block_us": 1.416,
          "median_block_us": 2.458,
          "p99_block_us": 2.542,
          "worst_block_us": 2.542,
          "worst_block_us_any_run": 16.5,
          "worst_block_load": 0.0002383
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 2424832,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4110.0,
          "mean_block_us": 0.6488,
          "median_block_us": 0.708,
          "p99_block_us": 0.792,
          "worst_block_us": 0.833,
          "worst_block_us_any_run": 15.46,
          "worst_block_load": 0.0003124
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4513.0,
          "mean_block_us": 2.363,
          "median_block_us": 2.666,
          "p99_block_us": 2.75,
          "worst_block_us": 2.791,
          "worst_block_us_any_run": 18.5,
          "worst_block_load": 0.0002617
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -19.76,
      "peak_rss_bytes": 3686400,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 13.97,
          "mean_block_us": 190.9,
          "median_block_us": 189.2,
          "p99_block_us": 210.5,
          "worst_block_us": 217.1,
          "worst_block_us_any_run": 7390.0,
          "worst_block_load": 0.08142
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 14.66,
          "mean_block_us": 727.5,
          "median_block_us": 726.2,
          "p99_block_us": 765.2,
          "worst_block_us": 767.2,
          "worst_block_us_any_run": 3192.0,
          "worst_block_load": 0.07193
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -14.51,
      "peak_rss_bytes": 27639808,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.01683,
          "mean_block_us": 158400.0,
          "median_block_us": 158700.0,
          "p99_block_us": 159000.0,
          "worst_block_us": 159100.0,
          "worst_block_us_any_run": 166500.0,
          "worst_block_load": 59.66
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.0172,
          "mean_block_us": 620000.0,
          "median_block_us": 622600.0,
          "p99_block_us": 616800.0,
          "worst_block_us": 620700.0,
          "worst_block_us_any_run": 646600.0,
          "worst_block_load": 58.19
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 27639808,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 62.35,
          "mean_block_us": 42.77,
          "median_block_us": 42.67,
          "p99_block_us": 48.58,
          "worst_block_us": 51.25,
          "worst_block_us_any_run": 65.04,
          "worst_block_load": 0.01922
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 69.66,
          "mean_block_us": 153.1,
          "median_block_us": 152.0,
          "p99_block_us": 163.8,
          "worst_block_us": 158.0,
          "worst_block_us_any_run": 196.6,
          "worst_block_load": 0.01482
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 3211264,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2378.0,
          "mean_block_us": 1.122,
          "median_block_us": 1.125,
          "p99_block_us": 1.167,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 4.792,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2423.0,
          "mean_block_us": 4.402,
          "median_block_us": 4.416,
          "p99_block_us": 4.459,
          "worst_block_us": 4.458,
          "worst_block_us_any_run": 11.17,
          "worst_block_load": 0.0004179
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -13.66,
      "peak_rss_bytes": 27639808,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.01753,
          "mean_block_us": 152100.0,
          "median_block_us": 152100.0,
          "p99_block_us": 152300.0,
          "worst_block_us": 152400.0,
          "worst_block_us_any_run": 154500.0,
          "worst_block_load": 57.15
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.01832,
          "mean_block_us": 582300.0,
          "median_block_us": 582500.0,
          "p99_block_us": 582000.0,
          "worst_block_us": 582000.0,
          "worst_block_us_any_run": 583200.0,
          "worst_block_load": 54.56
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": null,
      "peak_rss_bytes": 4030464,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 0.728,
          "mean_block_us": 3663.0,
          "median_block_us": 3666.0,
          "p99_block_us": 3960.0,
          "worst_block_us": 3976.0,
          "worst_block_us_any_run": 4256.0,
          "worst_block_load": 1.491
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 0.7269,
          "mean_block_us": 14670.0,
          "median_block_us": 14920.0,
          "p99_block_us": 15290.0,
          "worst_block_us": 15320.0,
          "worst_block_us_any_run": 16510.0,
          "worst_block_load": 1.436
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
      "median_us": 35880.0,
      "worst_us": 36630.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 1.458,
      "worst_us": 3.083
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 1.875,
      "worst_us": 24870.0
    }
  ]
}
```
