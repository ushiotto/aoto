# 性能の基準値

<!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->

`scripts/bench.sh` が、決まったプロジェクトを 48000 Hz でオフラインに書き出して測った値。
同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。

| | |
| --- | --- |
| 日付 | 2026-12-25 |
| commit | `de6085c` |
| CPU | Apple M5 |
| OS | Darwin 25.5.0 arm64 |
| load average | 28.07 — **暫定**: ほかの処理が動いている機械で測った (load average が 4 を超えている)。時間の数値は遅いほうへ揺れている。静かな機械で `scripts/bench.sh --update` し直すこと |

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
| `demo_drop` | 6 | 32 | 128 | 1090 | 2.447 | 2.542 | 3.625 | 3.916 | 0.001469 | 3.5 |
| `demo_drop` | 6 | 32 | 512 | 1159 | 9.202 | 8.917 | 12.75 | 12.04 | 0.001129 | 3.5 |
| `demo_shaped` | 6 | 32 | 128 | 756.2 | 3.526 | 3.375 | 5.083 | 5.416 | 0.002031 | 3.5 |
| `demo_shaped` | 6 | 32 | 512 | 756.6 | 14.1 | 13.17 | 19.17 | 18.88 | 0.00177 | 3.5 |
| `solo_saw` | 1 | 1 | 128 | 6755 | 0.3947 | 0.583 | 0.667 | 1.25 | 0.0004688 | 3.6 |
| `solo_saw` | 1 | 1 | 512 | 7437 | 1.434 | 2.333 | 2.458 | 3 | 0.0002813 | 3.6 |
| `solo_kick` | 1 | 1 | 128 | 5214 | 0.5114 | 0.75 | 0.917 | 1.083 | 0.0004061 | 3.5 |
| `solo_kick` | 1 | 1 | 512 | 5724 | 1.863 | 3.125 | 3.334 | 3.541 | 0.000332 | 3.5 |
| `solo_hat` | 1 | 1 | 128 | 5383 | 0.4954 | 0.791 | 0.875 | 1 | 0.000375 | 3.5 |
| `solo_hat` | 1 | 1 | 512 | 5857 | 1.821 | 3.125 | 3.209 | 3.375 | 0.0003164 | 3.5 |
| `solo_saw_fold_bandpass` | 1 | 1 | 128 | 2112 | 1.263 | 1.5 | 1.584 | 2 | 0.00075 | 3.5 |
| `solo_saw_fold_bandpass` | 1 | 1 | 512 | 2270 | 4.699 | 5.458 | 6.083 | 6.125 | 0.0005742 | 3.5 |
| `all_tracks_busy` | 64 | 4096 | 128 | 10.83 | 246.2 | 231.8 | 464.9 | 490.1 | 0.1838 | 4.8 |
| `all_tracks_busy` | 64 | 4096 | 512 | 9.839 | 1084 | 942 | 1722 | 1697 | 0.1591 | 4.8 |
| `all_notes_sounding` | 64 | 262144 | 128 | 1.849 | 1442 | 1396 | 1401 | 1747 | 0.655 | 28.7 |
| `all_notes_sounding` | 64 | 262144 | 512 | 1.847 | 5775 | 5990 | 5560 | 5934 | 0.5563 | 28.7 |
| `all_notes_wrapping` | 64 | 262144 | 128 | 1.75 | 1524 | 1400 | 1493 | 2355 | 0.883 | 28.9 |
| `all_notes_wrapping` | 64 | 262144 | 512 | 1.747 | 6105 | 6604 | 5606 | 6557 | 0.6147 | 28.9 |
| `all_notes_resumed` | 64 | 262144 | 128 | 1.927 | 1384 | 1369 | 1370 | 1479 | 0.5546 | 29.0 |
| `all_notes_resumed` | 64 | 262144 | 512 | 1.92 | 5556 | 5614 | 5497 | 5601 | 0.5251 | 29.0 |
| `all_notes_waiting` | 64 | 262144 | 128 | 75.97 | 35.1 | 35.04 | 35.38 | 47.12 | 0.01767 | 28.8 |
| `all_notes_waiting` | 64 | 262144 | 512 | 86.95 | 122.7 | 122.5 | 125.1 | 134.2 | 0.01258 | 28.8 |
| `all_notes_unheard` | 1 | 4096 | 128 | 1226 | 2.176 | 2.167 | 2.25 | 2.375 | 0.0008906 | 4.3 |
| `all_notes_unheard` | 1 | 4096 | 512 | 1253 | 8.511 | 8.5 | 8.583 | 8.625 | 0.0008086 | 4.3 |
| `short_notes_crossing` | 1 | 4096 | 128 | 3.697 | 721.3 | 718.9 | 782 | 788.6 | 0.2957 | 4.5 |
| `short_notes_crossing` | 1 | 4096 | 512 | 3.71 | 2875 | 2896 | 3010 | 3050 | 0.2859 | 4.5 |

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
| `plan_scattered_fresh` | 64 | 262144 | 21 | 20990 | 21910 |
| `plan_scattered_gain_edit` | 64 | 262144 | 21 | 2.583 | 4.75 |
| `plan_tempo_alternating` | 64 | 262144 | 21 | 3.209 | 43150 |

## データ

`scripts/bench.sh` が比較に使う。

```json
{
  "schema": 3,
  "mode": "full",
  "date": "2026-12-25",
  "commit": "de6085c",
  "cpu": "Apple M5",
  "os": "Darwin 25.5.0 arm64",
  "load_average": 28.07,
  "sample_rate": 48000,
  "cases": [
    {
      "name": "demo_drop",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": -1.41,
      "peak_rss_bytes": 3637248,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1090.0,
          "mean_block_us": 2.447,
          "median_block_us": 2.542,
          "p99_block_us": 3.625,
          "worst_block_us": 3.916,
          "worst_block_us_any_run": 10350.0,
          "worst_block_load": 0.001469
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1159.0,
          "mean_block_us": 9.202,
          "median_block_us": 8.917,
          "p99_block_us": 12.75,
          "worst_block_us": 12.04,
          "worst_block_us_any_run": 710.1,
          "worst_block_load": 0.001129
        }
      ]
    },
    {
      "name": "demo_shaped",
      "tracks": 6,
      "notes": 32,
      "audio_seconds": 2.048,
      "peak_db": 5.298,
      "peak_rss_bytes": 3719168,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 756.2,
          "mean_block_us": 3.526,
          "median_block_us": 3.375,
          "p99_block_us": 5.083,
          "worst_block_us": 5.416,
          "worst_block_us_any_run": 97.62,
          "worst_block_load": 0.002031
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 756.6,
          "mean_block_us": 14.1,
          "median_block_us": 13.17,
          "p99_block_us": 19.17,
          "worst_block_us": 18.88,
          "worst_block_us_any_run": 66.42,
          "worst_block_load": 0.00177
        }
      ]
    },
    {
      "name": "solo_saw",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -14.02,
      "peak_rss_bytes": 3751936,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 6755.0,
          "mean_block_us": 0.3947,
          "median_block_us": 0.583,
          "p99_block_us": 0.667,
          "worst_block_us": 1.25,
          "worst_block_us_any_run": 1415.0,
          "worst_block_load": 0.0004688
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 7437.0,
          "mean_block_us": 1.434,
          "median_block_us": 2.333,
          "p99_block_us": 2.458,
          "worst_block_us": 3.0,
          "worst_block_us_any_run": 38.75,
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
      "peak_rss_bytes": 3702784,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5214.0,
          "mean_block_us": 0.5114,
          "median_block_us": 0.75,
          "p99_block_us": 0.917,
          "worst_block_us": 1.083,
          "worst_block_us_any_run": 71.71,
          "worst_block_load": 0.0004061
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5724.0,
          "mean_block_us": 1.863,
          "median_block_us": 3.125,
          "p99_block_us": 3.334,
          "worst_block_us": 3.541,
          "worst_block_us_any_run": 18.62,
          "worst_block_load": 0.000332
        }
      ]
    },
    {
      "name": "solo_hat",
      "tracks": 1,
      "notes": 1,
      "audio_seconds": 2.048,
      "peak_db": -11.65,
      "peak_rss_bytes": 3719168,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 5383.0,
          "mean_block_us": 0.4954,
          "median_block_us": 0.791,
          "p99_block_us": 0.875,
          "worst_block_us": 1.0,
          "worst_block_us_any_run": 19.71,
          "worst_block_load": 0.000375
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 5857.0,
          "mean_block_us": 1.821,
          "median_block_us": 3.125,
          "p99_block_us": 3.209,
          "worst_block_us": 3.375,
          "worst_block_us_any_run": 108.8,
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
      "peak_rss_bytes": 3686400,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 2112.0,
          "mean_block_us": 1.263,
          "median_block_us": 1.5,
          "p99_block_us": 1.584,
          "worst_block_us": 2.0,
          "worst_block_us_any_run": 451.7,
          "worst_block_load": 0.00075
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 2270.0,
          "mean_block_us": 4.699,
          "median_block_us": 5.458,
          "p99_block_us": 6.083,
          "worst_block_us": 6.125,
          "worst_block_us_any_run": 16.29,
          "worst_block_load": 0.0005742
        }
      ]
    },
    {
      "name": "all_tracks_busy",
      "tracks": 64,
      "notes": 4096,
      "audio_seconds": 2.048,
      "peak_db": -20.74,
      "peak_rss_bytes": 4997120,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 10.83,
          "mean_block_us": 246.2,
          "median_block_us": 231.8,
          "p99_block_us": 464.9,
          "worst_block_us": 490.1,
          "worst_block_us_any_run": 10050.0,
          "worst_block_load": 0.1838
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 9.839,
          "mean_block_us": 1084.0,
          "median_block_us": 942.0,
          "p99_block_us": 1722.0,
          "worst_block_us": 1697.0,
          "worst_block_us_any_run": 8724.0,
          "worst_block_load": 0.1591
        }
      ]
    },
    {
      "name": "all_notes_sounding",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -22.07,
      "peak_rss_bytes": 30097408,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.849,
          "mean_block_us": 1442.0,
          "median_block_us": 1396.0,
          "p99_block_us": 1401.0,
          "worst_block_us": 1747.0,
          "worst_block_us_any_run": 2116.0,
          "worst_block_load": 0.655
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.847,
          "mean_block_us": 5775.0,
          "median_block_us": 5990.0,
          "p99_block_us": 5560.0,
          "worst_block_us": 5934.0,
          "worst_block_us_any_run": 8262.0,
          "worst_block_load": 0.5563
        }
      ]
    },
    {
      "name": "all_notes_wrapping",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.07,
      "peak_rss_bytes": 30277632,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.75,
          "mean_block_us": 1524.0,
          "median_block_us": 1400.0,
          "p99_block_us": 1493.0,
          "worst_block_us": 2355.0,
          "worst_block_us_any_run": 2416.0,
          "worst_block_load": 0.883
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.747,
          "mean_block_us": 6105.0,
          "median_block_us": 6604.0,
          "p99_block_us": 5606.0,
          "worst_block_us": 6557.0,
          "worst_block_us_any_run": 13160.0,
          "worst_block_load": 0.6147
        }
      ]
    },
    {
      "name": "all_notes_resumed",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.02133,
      "peak_db": -21.74,
      "peak_rss_bytes": 30457856,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1.927,
          "mean_block_us": 1384.0,
          "median_block_us": 1369.0,
          "p99_block_us": 1370.0,
          "worst_block_us": 1479.0,
          "worst_block_us_any_run": 1510.0,
          "worst_block_load": 0.5546
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1.92,
          "mean_block_us": 5556.0,
          "median_block_us": 5614.0,
          "p99_block_us": 5497.0,
          "worst_block_us": 5601.0,
          "worst_block_us_any_run": 5622.0,
          "worst_block_load": 0.5251
        }
      ]
    },
    {
      "name": "all_notes_waiting",
      "tracks": 64,
      "notes": 262144,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 30228480,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 75.97,
          "mean_block_us": 35.1,
          "median_block_us": 35.04,
          "p99_block_us": 35.38,
          "worst_block_us": 47.12,
          "worst_block_us_any_run": 49.79,
          "worst_block_load": 0.01767
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 86.95,
          "mean_block_us": 122.7,
          "median_block_us": 122.5,
          "p99_block_us": 125.1,
          "worst_block_us": 134.2,
          "worst_block_us_any_run": 137.4,
          "worst_block_load": 0.01258
        }
      ]
    },
    {
      "name": "all_notes_unheard",
      "tracks": 1,
      "notes": 4096,
      "audio_seconds": 0.6827,
      "peak_db": null,
      "peak_rss_bytes": 4554752,
      "blocks": [
        {
          "block_frames": 128,
          "deadline_us": 2666.7,
          "realtime_factor": 1226.0,
          "mean_block_us": 2.176,
          "median_block_us": 2.167,
          "p99_block_us": 2.25,
          "worst_block_us": 2.375,
          "worst_block_us_any_run": 51840.0,
          "worst_block_load": 0.0008906
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 1253.0,
          "mean_block_us": 8.511,
          "median_block_us": 8.5,
          "p99_block_us": 8.583,
          "worst_block_us": 8.625,
          "worst_block_us_any_run": 10.88,
          "worst_block_load": 0.0008086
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
          "realtime_factor": 3.697,
          "mean_block_us": 721.3,
          "median_block_us": 718.9,
          "p99_block_us": 782.0,
          "worst_block_us": 788.6,
          "worst_block_us_any_run": 11950.0,
          "worst_block_load": 0.2957
        },
        {
          "block_frames": 512,
          "deadline_us": 10666.7,
          "realtime_factor": 3.71,
          "mean_block_us": 2875.0,
          "median_block_us": 2896.0,
          "p99_block_us": 3010.0,
          "worst_block_us": 3050.0,
          "worst_block_us_any_run": 10860.0,
          "worst_block_load": 0.2859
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
      "median_us": 20990.0,
      "worst_us": 21910.0
    },
    {
      "name": "plan_scattered_gain_edit",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 2.583,
      "worst_us": 4.75
    },
    {
      "name": "plan_tempo_alternating",
      "tracks": 64,
      "notes": 262144,
      "runs": 21,
      "median_us": 3.209,
      "worst_us": 43150.0
    }
  ]
}
```
