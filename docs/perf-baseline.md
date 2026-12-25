# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `b8bc479` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |
| load average | 2.71 |

## 読み方

- **realtime factor** — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。
- **mean / median / p99 / worst (µs)** — 1 ブロックの `Engine::render` にかかった時間。worst は、繰り返した回ごとの
  最大のうち最小のもの (割り込みなどの外乱を除いた、処理そのものの最悪値)。
- **load** — worst を、そのブロックの締め切り (128 フレームで 2666.7 µs、512 フレームで 10666.7 µs) で割ったもの。
  1 を超えると音が途切れる。
- **peak RSS (MiB)** — プロジェクトを組み立てて書き出し終えるまでの、プロセスの最大メモリ。
  `render` の中ではメモリを確保しない (`aoto-engine/tests/realtime.rs`) ので、ほぼ `Project` と計画とエンジンの大きさ。
- `all_` で始まらないものは、音の指紋 (`aoto-harness/tests/golden_audio.rs`) と同じプロジェクト。`all_tracks_busy` は上限の数の
  トラックがすべて 4 和音を鳴らし続けるもの、`all_tracks_eq_saturator` はその全トラックに EQ (6 バンド) とサチュレーターを足したもの、`all_notes_sounding` はコマンドが許す上限いっぱい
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
| `demo_drop` | 6 | 32 | 128 | 1073 | 2.484 | 2.667 | 3.375 | 3.416 | 0.001281 | 3.7 |
| `demo_drop` | 6 | 32 | 512 | 1121 | 9.52 | 10.25 | 12.92 | 10.67 | 0.0009999 | 3.7 |
| `demo_shaped` | 6 | 32 | 128 | 771 | 3.459 | 3.25 | 4.834 | 4.667 | 0.00175 | 3.6 |
| `demo_shaped` | 6 | 32 | 512 | 791.6 | 13.48 | 12.67 | 18.92 | 16.83 | 0.001578 | 3.6 |
| `solo_saw` | 1 | 1 | 128 | 5868 | 0.4545 | 0.666 | 0.792 | 1.333 | 0.0004999 | 3.6 |
| `solo_saw` | 1 | 1 | 512 | 6319 | 1.688 | 2.666 | 2.75 | 3.416 | 0.0003203 | 3.6 |
| `solo_kick` | 1 | 1 | 128 | 5143 | 0.5185 | 0.75 | 0.875 | 1.292 | 0.0004845 | 3.6 |
| `solo_kick` | 1 | 1 | 512 | 5537 | 1.926 | 3.125 | 3.25 | 3.666 | 0.0003437 | 3.6 |
| `solo_hat` | 1 | 1 | 128 | 5229 | 0.5099 | 0.791 | 0.834 | 1.291 | 0.0004841 | 3.6 |
| `solo_hat` | 1 | 1 | 512 | 5608 | 1.902 | 3.083 | 3.167 | 3.584 | 0.000336 | 3.6 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 1886 | 1.414 | 1.458 | 1.75 | 2.041 | 0.0007654 | 3.6 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 1922 | 5.549 | 5.709 | 6.542 | 6.417 | 0.0006016 | 3.6 |
| `all_tracks_busy` | 64 | 4096 | 128 | 14.99 | 177.9 | 167.1 | 308 | 313.6 | 0.1176 | 4.7 |
| `all_tracks_busy` | 64 | 4096 | 512 | 14.87 | 717.3 | 683 | 963 | 982 | 0.09207 | 4.7 |
| `all_notes_sounding` | 64 | 262144 | 128 | 3.003 | 888 | 853 | 866 | 1064 | 0.3991 | 32.1 |
| `all_notes_sounding` | 64 | 262144 | 512 | 2.87 | 3716 | 4053 | 3387 | 3818 | 0.3579 | 32.1 |
| `all_notes_wrapping` | 64 | 262144 | 128 | 2.899 | 919.8 | 847.2 | 905.4 | 1401 | 0.5254 | 32.1 |
| `all_notes_wrapping` | 64 | 262144 | 512 | 2.876 | 3709 | 4003 | 3398 | 3956 | 0.3709 | 32.1 |
| `all_notes_resumed` | 64 | 262144 | 128 | 3.188 | 836.5 | 827.2 | 843.8 | 898.4 | 0.3369 | 32.1 |
| `all_notes_resumed` | 64 | 262144 | 512 | 3.155 | 3381 | 3422 | 3339 | 3407 | 0.3194 | 32.1 |
| `all_notes_waiting` | 64 | 262144 | 128 | 104.4 | 25.55 | 25.42 | 28.29 | 33.33 | 0.0125 | 32.2 |
| `all_notes_waiting` | 64 | 262144 | 512 | 117.7 | 90.64 | 89.88 | 97.58 | 96.96 | 0.00909 | 32.2 |
| `all_notes_unheard` | 1 | 4096 | 128 | 1802 | 1.48 | 1.459 | 1.542 | 1.958 | 0.0007343 | 4.4 |
| `all_notes_unheard` | 1 | 4096 | 512 | 1858 | 5.742 | 5.75 | 5.833 | 6.208 | 0.000582 | 4.4 |
| `short_notes_crossing` | 1 | 4096 | 128 | 6.204 | 429.8 | 427.2 | 469.9 | 470.6 | 0.1765 | 4.6 |
| `short_notes_crossing` | 1 | 4096 | 512 | 6.289 | 1696 | 1703 | 1769 | 1756 | 0.1646 | 4.6 |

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 12350 | 12590 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 1.583 | 2.75 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 2.125 | 25160 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "b8bc479",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "load_average": 2.71,
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 3899392,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1073.0,
          "mean_block_us": 2.484,
          "median_block_us": 2.667,
          "p99_block_us": 3.375,
          "worst_block_us": 3.416,
          "worst_block_us_any_run": 396.7,
          "worst_block_load": 0.001281
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1121.0,
          "mean_block_us": 9.52,
          "median_block_us": 10.25,
          "p99_block_us": 12.92,
          "worst_block_us": 10.67,
          "worst_block_us_any_run": 27.54,
          "worst_block_load": 0.0009999
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 3801088,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 771.0,
          "mean_block_us": 3.459,
          "median_block_us": 3.25,
          "p99_block_us": 4.834,
          "worst_block_us": 4.667,
          "worst_block_us_any_run": 23.12,
          "worst_block_load": 0.00175
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 791.6,
          "mean_block_us": 13.48,
          "median_block_us": 12.67,
          "p99_block_us": 18.92,
          "worst_block_us": 16.83,
          "worst_block_us_any_run": 35.42,
          "worst_block_load": 0.001578
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 3817472,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5868.0,
          "mean_block_us": 0.4545,
          "median_block_us": 0.666,
          "p99_block_us": 0.792,
          "worst_block_us": 1.333,
          "worst_block_us_any_run": 17.12,
          "worst_block_load": 0.0004999
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6319.0,
          "mean_block_us": 1.688,
          "median_block_us": 2.666,
          "p99_block_us": 2.75,
          "worst_block_us": 3.416,
          "worst_block_us_any_run": 15.54,
          "worst_block_load": 0.0003203
        }
      ]
    },
    {
      "name": "solo_kick",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -1.983,
      "peak_rss_bytes": 3735552,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5143.0,
          "mean_block_us": 0.5185,
          "median_block_us": 0.75,
          "p99_block_us": 0.875,
          "worst_block_us": 1.292,
          "worst_block_us_any_run": 15.92,
          "worst_block_load": 0.0004845
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5537.0,
          "mean_block_us": 1.926,
          "median_block_us": 3.125,
          "p99_block_us": 3.25,
          "worst_block_us": 3.666,
          "worst_block_us_any_run": 17.54,
          "worst_block_load": 0.0003437
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3817472,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5229.0,
          "mean_block_us": 0.5099,
          "median_block_us": 0.791,
          "p99_block_us": 0.834,
          "worst_block_us": 1.291,
          "worst_block_us_any_run": 16.92,
          "worst_block_load": 0.0004841
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5608.0,
          "mean_block_us": 1.902,
          "median_block_us": 3.083,
          "p99_block_us": 3.167,
          "worst_block_us": 3.584,
          "worst_block_us_any_run": 18.54,
          "worst_block_load": 0.000336
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 3817472,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1886.0,
          "mean_block_us": 1.414,
          "median_block_us": 1.458,
          "p99_block_us": 1.75,
          "worst_block_us": 2.041,
          "worst_block_us_any_run": 18.75,
          "worst_block_load": 0.0007654
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1922.0,
          "mean_block_us": 5.549,
          "median_block_us": 5.709,
          "p99_block_us": 6.542,
          "worst_block_us": 6.417,
          "worst_block_us_any_run": 23.67,
          "worst_block_load": 0.0006016
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 4964352,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 14.99,
          "mean_block_us": 177.9,
          "median_block_us": 167.1,
          "p99_block_us": 308.0,
          "worst_block_us": 313.6,
          "worst_block_us_any_run": 358.7,
          "worst_block_load": 0.1176
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 14.87,
          "mean_block_us": 717.3,
          "median_block_us": 683.0,
          "p99_block_us": 963.0,
          "worst_block_us": 982.0,
          "worst_block_us_any_run": 2572.0,
          "worst_block_load": 0.09207
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 33652736,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.003,
          "mean_block_us": 888.0,
          "median_block_us": 853.0,
          "p99_block_us": 866.0,
          "worst_block_us": 1064.0,
          "worst_block_us_any_run": 1120.0,
          "worst_block_load": 0.3991
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.87,
          "mean_block_us": 3716.0,
          "median_block_us": 4053.0,
          "p99_block_us": 3387.0,
          "worst_block_us": 3818.0,
          "worst_block_us_any_run": 4352.0,
          "worst_block_load": 0.3579
        }
      ]
    },
    {
      "name": "all_notes_wrapping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.07,
      "peak_rss_bytes": 33701888,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2.899,
          "mean_block_us": 919.8,
          "median_block_us": 847.2,
          "p99_block_us": 905.4,
          "worst_block_us": 1401.0,
          "worst_block_us_any_run": 1499.0,
          "worst_block_load": 0.5254
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.876,
          "mean_block_us": 3709.0,
          "median_block_us": 4003.0,
          "p99_block_us": 3398.0,
          "worst_block_us": 3956.0,
          "worst_block_us_any_run": 4694.0,
          "worst_block_load": 0.3709
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.74,
      "peak_rss_bytes": 33652736,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.188,
          "mean_block_us": 836.5,
          "median_block_us": 827.2,
          "p99_block_us": 843.8,
          "worst_block_us": 898.4,
          "worst_block_us_any_run": 1041.0,
          "worst_block_load": 0.3369
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.155,
          "mean_block_us": 3381.0,
          "median_block_us": 3422.0,
          "p99_block_us": 3339.0,
          "worst_block_us": 3407.0,
          "worst_block_us_any_run": 3709.0,
          "worst_block_load": 0.3194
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
          "realtime_factor": 104.4,
          "mean_block_us": 25.55,
          "median_block_us": 25.42,
          "p99_block_us": 28.29,
          "worst_block_us": 33.33,
          "worst_block_us_any_run": 47.12,
          "worst_block_load": 0.0125
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 117.7,
          "mean_block_us": 90.64,
          "median_block_us": 89.88,
          "p99_block_us": 97.58,
          "worst_block_us": 96.96,
          "worst_block_us_any_run": 110.0,
          "worst_block_load": 0.00909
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
          "realtime_factor": 1802.0,
          "mean_block_us": 1.48,
          "median_block_us": 1.459,
          "p99_block_us": 1.542,
          "worst_block_us": 1.958,
          "worst_block_us_any_run": 6.875,
          "worst_block_load": 0.0007343
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1858.0,
          "mean_block_us": 5.742,
          "median_block_us": 5.75,
          "p99_block_us": 5.833,
          "worst_block_us": 6.208,
          "worst_block_us_any_run": 16.46,
          "worst_block_load": 0.000582
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": -71.38,
      "peak_rss_bytes": 4816896,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6.204,
          "mean_block_us": 429.8,
          "median_block_us": 427.2,
          "p99_block_us": 469.9,
          "worst_block_us": 470.6,
          "worst_block_us_any_run": 518.2,
          "worst_block_load": 0.1765
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6.289,
          "mean_block_us": 1696.0,
          "median_block_us": 1703.0,
          "p99_block_us": 1769.0,
          "worst_block_us": 1756.0,
          "worst_block_us_any_run": 1967.0,
          "worst_block_load": 0.1646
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
      "median_us": 12350.0,
      "worst_us": 12590.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 1.583,
      "worst_us": 2.75
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.125,
      "worst_us": 25160.0
    }
  ]
}
```
