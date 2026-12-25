# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `349ed30` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |
| load average | 7.84 — **暫定**: ほかの処理が動いている機械で測った (load average が 4 を超えている)。時間の数値は遅いほうへ揺れている。静かな機械で `scripts/bench.sh --update` し直すこと |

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
| `demo_drop` | 6 | 32 | 128 | 1101 | 2.423 | 2.375 | 3.292 | 3.167 | 0.001188 | 3.6 |
| `demo_drop` | 6 | 32 | 512 | 1145 | 9.312 | 9.25 | 11.83 | 10.29 | 0.0009649 | 3.6 |
| `demo_shaped` | 6 | 32 | 128 | 749.6 | 3.558 | 3.375 | 4.75 | 4.459 | 0.001672 | 3.6 |
| `demo_shaped` | 6 | 32 | 512 | 775.9 | 13.75 | 12.88 | 18.54 | 16.42 | 0.001539 | 3.6 |
| `solo_saw` | 1 | 1 | 128 | 5115 | 0.5213 | 0.625 | 0.708 | 1 | 0.000375 | 3.5 |
| `solo_saw` | 1 | 1 | 512 | 5160 | 2.067 | 2.5 | 3.875 | 2.917 | 0.0002735 | 3.5 |
| `solo_kick` | 1 | 1 | 128 | 4532 | 0.5884 | 0.75 | 0.834 | 0.917 | 0.0003439 | 3.5 |
| `solo_kick` | 1 | 1 | 512 | 4709 | 2.265 | 2.958 | 3.125 | 3.167 | 0.0002969 | 3.5 |
| `solo_hat` | 1 | 1 | 128 | 4607 | 0.5788 | 0.75 | 0.792 | 0.875 | 0.0003281 | 3.5 |
| `solo_hat` | 1 | 1 | 512 | 4765 | 2.238 | 2.917 | 3.083 | 3.083 | 0.000289 | 3.5 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 1915 | 1.393 | 1.417 | 1.708 | 1.75 | 0.0006563 | 3.5 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 1931 | 5.524 | 5.583 | 6.125 | 5.834 | 0.0005469 | 3.5 |
| `all_tracks_busy` | 64 | 4096 | 128 | 15.18 | 175.7 | 165.2 | 306 | 316.8 | 0.1188 | 4.7 |
| `all_tracks_busy` | 64 | 4096 | 512 | 15.04 | 709.5 | 666.2 | 965.5 | 968.5 | 0.0908 | 4.7 |
| `all_notes_sounding` | 64 | 262144 | 128 | 3.001 | 888.6 | 856.5 | 940.8 | 1096 | 0.4112 | 32.1 |
| `all_notes_sounding` | 64 | 262144 | 512 | 2.9 | 3678 | 3998 | 3358 | 3979 | 0.373 | 32.1 |
| `all_notes_wrapping` | 64 | 262144 | 128 | 2.897 | 920.5 | 847.7 | 937.4 | 1408 | 0.528 | 32.1 |
| `all_notes_wrapping` | 64 | 262144 | 512 | 2.888 | 3693 | 4005 | 3394 | 3940 | 0.3693 | 32.1 |
| `all_notes_resumed` | 64 | 262144 | 128 | 3.173 | 840.4 | 829.2 | 842.2 | 886.7 | 0.3325 | 32.1 |
| `all_notes_resumed` | 64 | 262144 | 512 | 3.188 | 3346 | 3378 | 3314 | 3377 | 0.3166 | 32.1 |
| `all_notes_waiting` | 64 | 262144 | 128 | 61.5 | 43.36 | 43.04 | 49.38 | 52.04 | 0.01952 | 32.2 |
| `all_notes_waiting` | 64 | 262144 | 512 | 64.69 | 164.9 | 164.2 | 175.8 | 172.3 | 0.01616 | 32.2 |
| `all_notes_unheard` | 1 | 4096 | 128 | 1560 | 1.71 | 1.708 | 1.75 | 1.875 | 0.0007031 | 4.4 |
| `all_notes_unheard` | 1 | 4096 | 512 | 1586 | 6.724 | 6.709 | 6.792 | 6.875 | 0.0006445 | 4.4 |
| `short_notes_crossing` | 1 | 4096 | 128 | 5.982 | 445.8 | 443.2 | 492.9 | 486.8 | 0.1825 | 4.5 |
| `short_notes_crossing` | 1 | 4096 | 512 | 5.938 | 1796 | 1789 | 1909 | 1876 | 0.1758 | 4.5 |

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 12790 | 13870 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 2 | 3.417 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 2.334 | 28380 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "349ed30",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "load_average": 7.84,
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 3735552,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1101.0,
          "mean_block_us": 2.423,
          "median_block_us": 2.375,
          "p99_block_us": 3.292,
          "worst_block_us": 3.167,
          "worst_block_us_any_run": 18.71,
          "worst_block_load": 0.001188
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1145.0,
          "mean_block_us": 9.312,
          "median_block_us": 9.25,
          "p99_block_us": 11.83,
          "worst_block_us": 10.29,
          "worst_block_us_any_run": 26.71,
          "worst_block_load": 0.0009649
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 3751936,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 749.6,
          "mean_block_us": 3.558,
          "median_block_us": 3.375,
          "p99_block_us": 4.75,
          "worst_block_us": 4.459,
          "worst_block_us_any_run": 21.04,
          "worst_block_load": 0.001672
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 775.9,
          "mean_block_us": 13.75,
          "median_block_us": 12.88,
          "p99_block_us": 18.54,
          "worst_block_us": 16.42,
          "worst_block_us_any_run": 36.04,
          "worst_block_load": 0.001539
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 3670016,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5115.0,
          "mean_block_us": 0.5213,
          "median_block_us": 0.625,
          "p99_block_us": 0.708,
          "worst_block_us": 1.0,
          "worst_block_us_any_run": 15.29,
          "worst_block_load": 0.000375
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5160.0,
          "mean_block_us": 2.067,
          "median_block_us": 2.5,
          "p99_block_us": 3.875,
          "worst_block_us": 2.917,
          "worst_block_us_any_run": 18.17,
          "worst_block_load": 0.0002735
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 3670016,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4532.0,
          "mean_block_us": 0.5884,
          "median_block_us": 0.75,
          "p99_block_us": 0.834,
          "worst_block_us": 0.917,
          "worst_block_us_any_run": 15.0,
          "worst_block_load": 0.0003439
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4709.0,
          "mean_block_us": 2.265,
          "median_block_us": 2.958,
          "p99_block_us": 3.125,
          "worst_block_us": 3.167,
          "worst_block_us_any_run": 18.12,
          "worst_block_load": 0.0002969
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3670016,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 4607.0,
          "mean_block_us": 0.5788,
          "median_block_us": 0.75,
          "p99_block_us": 0.792,
          "worst_block_us": 0.875,
          "worst_block_us_any_run": 16.12,
          "worst_block_load": 0.0003281
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 4765.0,
          "mean_block_us": 2.238,
          "median_block_us": 2.917,
          "p99_block_us": 3.083,
          "worst_block_us": 3.083,
          "worst_block_us_any_run": 21.38,
          "worst_block_load": 0.000289
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 3686400,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1915.0,
          "mean_block_us": 1.393,
          "median_block_us": 1.417,
          "p99_block_us": 1.708,
          "worst_block_us": 1.75,
          "worst_block_us_any_run": 17.0,
          "worst_block_load": 0.0006563
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1931.0,
          "mean_block_us": 5.524,
          "median_block_us": 5.583,
          "p99_block_us": 6.125,
          "worst_block_us": 5.834,
          "worst_block_us_any_run": 23.25,
          "worst_block_load": 0.0005469
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 4898816,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 15.18,
          "mean_block_us": 175.7,
          "median_block_us": 165.2,
          "p99_block_us": 306.0,
          "worst_block_us": 316.8,
          "worst_block_us_any_run": 360.1,
          "worst_block_load": 0.1188
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 15.04,
          "mean_block_us": 709.5,
          "median_block_us": 666.2,
          "p99_block_us": 965.5,
          "worst_block_us": 968.5,
          "worst_block_us_any_run": 1054.0,
          "worst_block_load": 0.0908
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 33669120,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.001,
          "mean_block_us": 888.6,
          "median_block_us": 856.5,
          "p99_block_us": 940.8,
          "worst_block_us": 1096.0,
          "worst_block_us_any_run": 1136.0,
          "worst_block_load": 0.4112
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.9,
          "mean_block_us": 3678.0,
          "median_block_us": 3998.0,
          "p99_block_us": 3358.0,
          "worst_block_us": 3979.0,
          "worst_block_us_any_run": 4855.0,
          "worst_block_load": 0.373
        }
      ]
    },
    {
      "name": "all_notes_wrapping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.07,
      "peak_rss_bytes": 33669120,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.897,
          "mean_block_us": 920.5,
          "median_block_us": 847.7,
          "p99_block_us": 937.4,
          "worst_block_us": 1408.0,
          "worst_block_us_any_run": 1604.0,
          "worst_block_load": 0.528
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.888,
          "mean_block_us": 3693.0,
          "median_block_us": 4005.0,
          "p99_block_us": 3394.0,
          "worst_block_us": 3940.0,
          "worst_block_us_any_run": 5317.0,
          "worst_block_load": 0.3693
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.74,
      "peak_rss_bytes": 33669120,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.173,
          "mean_block_us": 840.4,
          "median_block_us": 829.2,
          "p99_block_us": 842.2,
          "worst_block_us": 886.7,
          "worst_block_us_any_run": 1124.0,
          "worst_block_load": 0.3325
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.188,
          "mean_block_us": 3346.0,
          "median_block_us": 3378.0,
          "p99_block_us": 3314.0,
          "worst_block_us": 3377.0,
          "worst_block_us_any_run": 4186.0,
          "worst_block_load": 0.3166
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 33718272,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 61.5,
          "mean_block_us": 43.36,
          "median_block_us": 43.04,
          "p99_block_us": 49.38,
          "worst_block_us": 52.04,
          "worst_block_us_any_run": 80.17,
          "worst_block_load": 0.01952
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 64.69,
          "mean_block_us": 164.9,
          "median_block_us": 164.2,
          "p99_block_us": 175.8,
          "worst_block_us": 172.3,
          "worst_block_us_any_run": 230.8,
          "worst_block_load": 0.01616
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 4636672,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1560.0,
          "mean_block_us": 1.71,
          "median_block_us": 1.708,
          "p99_block_us": 1.75,
          "worst_block_us": 1.875,
          "worst_block_us_any_run": 9.041,
          "worst_block_load": 0.0007031
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1586.0,
          "mean_block_us": 6.724,
          "median_block_us": 6.709,
          "p99_block_us": 6.792,
          "worst_block_us": 6.875,
          "worst_block_us_any_run": 11.04,
          "worst_block_load": 0.0006445
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": -71.38,
      "peak_rss_bytes": 4718592,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5.982,
          "mean_block_us": 445.8,
          "median_block_us": 443.2,
          "p99_block_us": 492.9,
          "worst_block_us": 486.8,
          "worst_block_us_any_run": 633.8,
          "worst_block_load": 0.1825
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5.938,
          "mean_block_us": 1796.0,
          "median_block_us": 1789.0,
          "p99_block_us": 1909.0,
          "worst_block_us": 1876.0,
          "worst_block_us_any_run": 2485.0,
          "worst_block_load": 0.1758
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
      "median_us": 12790.0,
      "worst_us": 13870.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.0,
      "worst_us": 3.417
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.334,
      "worst_us": 28380.0
    }
  ]
}
```
