# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `108e7fb-dirty` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |
| load average | 8.45 — **暫定**: ほかの処理が動いている機械で測った (load average が 4 を超えている)。時間の数値は遅いほうへ揺れている。静かな機械で `scripts/bench.sh --update` し直すこと |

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
- `all_notes_looping` は `all_notes_sounding` に、いちばん短いトランスポートのループ (曲の頭から 1/4 拍) を入れて、
  折り返しの少し手前から書き出すもの: 書き出すあいだに 1 度、すべてのトラックで、押さえている発音をすべて離し、
  鳴っているはずのノートを途中から鳴らし直す (`aoto-engine/src/transport.rs`)。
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
| `demo_drop` | 6 | 32 | 128 | 2032 | 1.312 | 1.292 | 2.084 | 2.208 | 0.000828 | 3.5 |
| `demo_drop` | 6 | 32 | 512 | 2215 | 4.816 | 4.833 | 7.542 | 6.958 | 0.0006523 | 3.5 |
| `demo_shaped` | 6 | 32 | 128 | 1271 | 2.098 | 1.959 | 3.042 | 3.125 | 0.001172 | 3.5 |
| `demo_shaped` | 6 | 32 | 512 | 1315 | 8.11 | 7.625 | 11.12 | 10.88 | 0.00102 | 3.5 |
| `solo_saw` | 1 | 1 | 128 | 11490 | 0.2322 | 0.333 | 0.416 | 0.708 | 0.0002655 | 3.5 |
| `solo_saw` | 1 | 1 | 512 | 12590 | 0.8472 | 1.375 | 1.75 | 1.75 | 0.0001641 | 3.5 |
| `solo_kick` | 1 | 1 | 128 | 8882 | 0.3002 | 0.458 | 0.542 | 0.625 | 0.0002344 | 3.5 |
| `solo_kick` | 1 | 1 | 512 | 9854 | 1.082 | 1.833 | 1.958 | 2.041 | 0.0001913 | 3.5 |
| `solo_hat` | 1 | 1 | 128 | 9167 | 0.2909 | 0.458 | 0.5 | 0.583 | 0.0002186 | 3.5 |
| `solo_hat` | 1 | 1 | 512 | 10090 | 1.057 | 1.791 | 1.875 | 1.958 | 0.0001836 | 3.5 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 3856 | 0.6915 | 0.791 | 0.875 | 1.166 | 0.0004372 | 3.5 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 3922 | 2.72 | 3.166 | 3.334 | 3.5 | 0.0003281 | 3.5 |
| `all_tracks_busy` | 64 | 4096 | 128 | 18.56 | 143.7 | 134.8 | 278.2 | 291.5 | 0.1093 | 4.8 |
| `all_tracks_busy` | 64 | 4096 | 512 | 18.52 | 575.8 | 542.7 | 809.5 | 821.3 | 0.077 | 4.8 |
| `all_notes_sounding` | 64 | 262144 | 128 | 3.155 | 845.2 | 810 | 830.7 | 1021 | 0.3828 | 32.1 |
| `all_notes_sounding` | 64 | 262144 | 512 | 3.07 | 3475 | 3682 | 3268 | 3460 | 0.3244 | 32.1 |
| `all_notes_wrapping` | 64 | 262144 | 128 | 3.007 | 886.8 | 810.8 | 869.2 | 1369 | 0.5135 | 32.2 |
| `all_notes_wrapping` | 64 | 262144 | 512 | 2.998 | 3557 | 3847 | 3259 | 3802 | 0.3564 | 32.2 |
| `all_notes_looping` | 64 | 262144 | 128 | 3.015 | 884.4 | 820.9 | 957.6 | 1215 | 0.4555 | 32.1 |
| `all_notes_looping` | 64 | 262144 | 512 | 2.809 | 3797 | 4243 | 3317 | 3813 | 0.3575 | 32.1 |
| `all_notes_resumed` | 64 | 262144 | 128 | 3.317 | 803.9 | 795.1 | 800.8 | 868.2 | 0.3256 | 32.1 |
| `all_notes_resumed` | 64 | 262144 | 512 | 3.306 | 3227 | 3262 | 3193 | 3261 | 0.3057 | 32.1 |
| `all_notes_waiting` | 64 | 262144 | 128 | 129.2 | 20.64 | 20.5 | 23.58 | 27.58 | 0.01034 | 32.2 |
| `all_notes_waiting` | 64 | 262144 | 512 | 149.3 | 71.43 | 71.04 | 77.83 | 77.96 | 0.007309 | 32.2 |
| `all_notes_unheard` | 1 | 4096 | 128 | 2079 | 1.282 | 1.291 | 1.292 | 1.416 | 0.000531 | 4.4 |
| `all_notes_unheard` | 1 | 4096 | 512 | 2147 | 4.968 | 4.959 | 5 | 5.083 | 0.0004765 | 4.4 |
| `short_notes_crossing` | 1 | 4096 | 128 | 6.264 | 425.7 | 423 | 464.5 | 464.2 | 0.1741 | 4.5 |
| `short_notes_crossing` | 1 | 4096 | 512 | 6.256 | 1705 | 1722 | 1777 | 1796 | 0.1684 | 4.5 |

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 12160 | 12450 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 1.708 | 3.542 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 2.25 | 25270 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "108e7fb-dirty",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "load_average": 8.45,
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 3686400,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2032.0,
          "mean_block_us": 1.312,
          "median_block_us": 1.292,
          "p99_block_us": 2.084,
          "worst_block_us": 2.208,
          "worst_block_us_any_run": 33.0,
          "worst_block_load": 0.000828
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2215.0,
          "mean_block_us": 4.816,
          "median_block_us": 4.833,
          "p99_block_us": 7.542,
          "worst_block_us": 6.958,
          "worst_block_us_any_run": 24.42,
          "worst_block_load": 0.0006523
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 3686400,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1271.0,
          "mean_block_us": 2.098,
          "median_block_us": 1.959,
          "p99_block_us": 3.042,
          "worst_block_us": 3.125,
          "worst_block_us_any_run": 18.83,
          "worst_block_load": 0.001172
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1315.0,
          "mean_block_us": 8.11,
          "median_block_us": 7.625,
          "p99_block_us": 11.12,
          "worst_block_us": 10.88,
          "worst_block_us_any_run": 28.75,
          "worst_block_load": 0.00102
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
          "realtime_factor": 11490.0,
          "mean_block_us": 0.2322,
          "median_block_us": 0.333,
          "p99_block_us": 0.416,
          "worst_block_us": 0.708,
          "worst_block_us_any_run": 18.79,
          "worst_block_load": 0.0002655
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 12590.0,
          "mean_block_us": 0.8472,
          "median_block_us": 1.375,
          "p99_block_us": 1.75,
          "worst_block_us": 1.75,
          "worst_block_us_any_run": 15.71,
          "worst_block_load": 0.0001641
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
          "realtime_factor": 8882.0,
          "mean_block_us": 0.3002,
          "median_block_us": 0.458,
          "p99_block_us": 0.542,
          "worst_block_us": 0.625,
          "worst_block_us_any_run": 15.58,
          "worst_block_load": 0.0002344
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9854.0,
          "mean_block_us": 1.082,
          "median_block_us": 1.833,
          "p99_block_us": 1.958,
          "worst_block_us": 2.041,
          "worst_block_us_any_run": 17.88,
          "worst_block_load": 0.0001913
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3637248,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 9167.0,
          "mean_block_us": 0.2909,
          "median_block_us": 0.458,
          "p99_block_us": 0.5,
          "worst_block_us": 0.583,
          "worst_block_us_any_run": 11.54,
          "worst_block_load": 0.0002186
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 10090.0,
          "mean_block_us": 1.057,
          "median_block_us": 1.791,
          "p99_block_us": 1.875,
          "worst_block_us": 1.958,
          "worst_block_us_any_run": 18.58,
          "worst_block_load": 0.0001836
        }
      ]
    },
    {
      "name": "solo_saw_fold_bandpass",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": 20.88,
      "peak_rss_bytes": 3637248,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3856.0,
          "mean_block_us": 0.6915,
          "median_block_us": 0.791,
          "p99_block_us": 0.875,
          "worst_block_us": 1.166,
          "worst_block_us_any_run": 15.92,
          "worst_block_load": 0.0004372
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3922.0,
          "mean_block_us": 2.72,
          "median_block_us": 3.166,
          "p99_block_us": 3.334,
          "worst_block_us": 3.5,
          "worst_block_us_any_run": 17.33,
          "worst_block_load": 0.0003281
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 4980736,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 18.56,
          "mean_block_us": 143.7,
          "median_block_us": 134.8,
          "p99_block_us": 278.2,
          "worst_block_us": 291.5,
          "worst_block_us_any_run": 314.3,
          "worst_block_load": 0.1093
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 18.52,
          "mean_block_us": 575.8,
          "median_block_us": 542.7,
          "p99_block_us": 809.5,
          "worst_block_us": 821.3,
          "worst_block_us_any_run": 902.1,
          "worst_block_load": 0.077
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 33701888,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.155,
          "mean_block_us": 845.2,
          "median_block_us": 810.0,
          "p99_block_us": 830.7,
          "worst_block_us": 1021.0,
          "worst_block_us_any_run": 1082.0,
          "worst_block_load": 0.3828
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.07,
          "mean_block_us": 3475.0,
          "median_block_us": 3682.0,
          "p99_block_us": 3268.0,
          "worst_block_us": 3460.0,
          "worst_block_us_any_run": 4320.0,
          "worst_block_load": 0.3244
        }
      ]
    },
    {
      "name": "all_notes_wrapping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.07,
      "peak_rss_bytes": 33718272,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.007,
          "mean_block_us": 886.8,
          "median_block_us": 810.8,
          "p99_block_us": 869.2,
          "worst_block_us": 1369.0,
          "worst_block_us_any_run": 1432.0,
          "worst_block_load": 0.5135
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.998,
          "mean_block_us": 3557.0,
          "median_block_us": 3847.0,
          "p99_block_us": 3259.0,
          "worst_block_us": 3802.0,
          "worst_block_us_any_run": 3921.0,
          "worst_block_load": 0.3564
        }
      ]
    },
    {
      "name": "all_notes_looping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.64,
      "peak_rss_bytes": 33685504,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.015,
          "mean_block_us": 884.4,
          "median_block_us": 820.9,
          "p99_block_us": 957.6,
          "worst_block_us": 1215.0,
          "worst_block_us_any_run": 1366.0,
          "worst_block_load": 0.4555
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2.809,
          "mean_block_us": 3797.0,
          "median_block_us": 4243.0,
          "p99_block_us": 3317.0,
          "worst_block_us": 3813.0,
          "worst_block_us_any_run": 4540.0,
          "worst_block_load": 0.3575
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.74,
      "peak_rss_bytes": 33701888,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 3.317,
          "mean_block_us": 803.9,
          "median_block_us": 795.1,
          "p99_block_us": 800.8,
          "worst_block_us": 868.2,
          "worst_block_us_any_run": 882.9,
          "worst_block_load": 0.3256
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.306,
          "mean_block_us": 3227.0,
          "median_block_us": 3262.0,
          "p99_block_us": 3193.0,
          "worst_block_us": 3261.0,
          "worst_block_us_any_run": 3305.0,
          "worst_block_load": 0.3057
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 33751040,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 129.2,
          "mean_block_us": 20.64,
          "median_block_us": 20.5,
          "p99_block_us": 23.58,
          "worst_block_us": 27.58,
          "worst_block_us_any_run": 41.46,
          "worst_block_load": 0.01034
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 149.3,
          "mean_block_us": 71.43,
          "median_block_us": 71.04,
          "p99_block_us": 77.83,
          "worst_block_us": 77.96,
          "worst_block_us_any_run": 91.12,
          "worst_block_load": 0.007309
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 4571136,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2079.0,
          "mean_block_us": 1.282,
          "median_block_us": 1.291,
          "p99_block_us": 1.292,
          "worst_block_us": 1.416,
          "worst_block_us_any_run": 8.25,
          "worst_block_load": 0.000531
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2147.0,
          "mean_block_us": 4.968,
          "median_block_us": 4.959,
          "p99_block_us": 5.0,
          "worst_block_us": 5.083,
          "worst_block_us_any_run": 8.75,
          "worst_block_load": 0.0004765
        }
      ]
    },
    {
      "name": "short_notes_crossing",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.1707,
      "peak_db": -71.38,
      "peak_rss_bytes": 4702208,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6.264,
          "mean_block_us": 425.7,
          "median_block_us": 423.0,
          "p99_block_us": 464.5,
          "worst_block_us": 464.2,
          "worst_block_us_any_run": 492.5,
          "worst_block_load": 0.1741
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 6.256,
          "mean_block_us": 1705.0,
          "median_block_us": 1722.0,
          "p99_block_us": 1777.0,
          "worst_block_us": 1796.0,
          "worst_block_us_any_run": 2524.0,
          "worst_block_load": 0.1684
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
      "median_us": 12160.0,
      "worst_us": 12450.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 1.708,
      "worst_us": 3.542
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.25,
      "worst_us": 25270.0
    }
  ]
}
```
