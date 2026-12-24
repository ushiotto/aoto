# 設計

## 1 つの入口

aoto の状態は `Project` (テンポ、トラック、シーン、クリップ、ノート) で、これを変える方法は 1 つしかない。

```
Command ─▶ Session::dispatch ─▶ Project
```

- `Command` (`crates/aoto-core/src/command.rs`) は「できる操作」の一覧そのもの。
- `Session` はプロジェクトと Undo/Redo の履歴を持つ。プロジェクトは外から読めるだけで (`Session::project()`)、
  書き換える手段は `dispatch` しか公開していない。GUI 専用の抜け道は、作ろうとしてもコンパイルが通らない。
- 失敗した `dispatch` は状態を一切変えない (複製に適用して、成功したときだけ差し替える)。
- 番号 (track / scene / note) はすべて 1 始まり。

GUI も CLI もこの入口を使うので、**GUI でできる操作はすべて CLI でもできる**。
CLI のサブコマンドは `Command` から自動で作られる (`clap` の flatten) ので、`Command` に variant を足せば CLI に現れる。
フロントエンドの型も `Command` と `Project` から生成する (`scripts/gen-types.sh` → `apps/desktop/src/bindings/`)。

## 層

下の層ほど、できることが少ない。矢印は「依存してよい」向き。

```
aoto-desktop (Tauri、cpal)     aoto-cli (clap)      一番上: 下の 4 つすべてを使ってよい
        └───────────┬───────────────┘
   aoto-file     aoto-ipc     aoto-engine           真ん中: それぞれ aoto-core だけに依存する
        └───────────┼───────────────┘
                aoto-core                           一番下: 何にも依存しない
```

| クレート | 持つもの | 持たないもの |
| --- | --- | --- |
| `aoto-core` | `Project`、`Command`、`Session` (Undo/Redo) | I/O、スレッド、ロック、時計、環境変数、UI |
| `aoto-engine` | `Engine::render`、音源、歪み、フィルター、`analyze` | I/O、スレッド、ロック。`render` の中ではメモリ確保も |
| `aoto-file` | `.aoto` の読み書き、`Document` (ファイルの場所と未保存の有無) | 音、通信 |
| `aoto-ipc` | Unix ソケット (1 行 1 JSON)、`Request` / `Response` | 状態 (受け取ったものを渡すだけ) |
| `aoto-cli` | `aoto` バイナリ、WAV の書き出し | 独自の操作 (サブコマンドは `Command` そのもの) |
| `aoto-desktop` (`apps/desktop/src-tauri`) | ウィンドウ、音声デバイス、CLI の待ち受け | 独自の状態変更 (`handle` がすべて `Document` に渡す) |
| `aoto-harness` | リポジトリ全体の決まりを検査するテスト | 製品のコード |

この表は 2 か所で検査される。

- **どのクレートに依存してよいか**: `crates/aoto-harness/tests/layering.rs` の `ALLOWED`。
  表にない依存を足すとテストが落ちる。テスト用の依存 (dev-dependencies) も、上の層を指すと落ちる。
  複数のクレートをまたぐテストは `aoto-harness` に置く。
- **下の 2 層が I/O などに触れないこと**: `crates/aoto-core/clippy.toml` と `crates/aoto-engine/clippy.toml` の
  `disallowed-methods` / `disallowed-types`。`std::fs`、`std::thread::spawn`、`std::sync::Mutex` などを使うと clippy が落ちる。

## 音声エンジン

`Engine::render(&Project, &mut [f32])` が、ステレオ interleaved の次のブロックを書く。

- 音声スレッドで呼ばれる。メモリ確保・ロック・I/O をしない。
  トラックごとの状態 (フィルターなど) は `MAX_TRACKS` ぶんを `Engine::new` で確保しておく。
- 同じ入力なら、ブロックをどう切っても同じ出力になる。音源は「ノート先頭からの経過時間」だけで波形を決め、
  持ち越す状態はフィルターとサンプルホールドだけ。
- 内部は 64-bit float、出力は 32-bit float。0 dBFS を超えても止めない。リミッターは入れていない。

### 音源の部品

`aoto_engine::synth` (`crates/aoto-engine/src/synth/`) は、状態を持つ音源の部品。契約はモジュール先頭のコメントが正。
(`Engine::render` は、まだこの部品を使っていない。いまの「毎フレームすべてのノートを調べる」方式から切り替えるのは別の変更。)

| 部品 | 中身 |
| --- | --- |
| `EventQueue` | フレーム位置つきのイベントを時刻順に持つ固定容量の待ち行列。`process` がブロックをイベントの位置で区切る |
| `VoicePool` | 固定の数の発音 (`Voice`) を使い回す。空きがなければ横取りし、回数を数える (`steals`) |
| `Oscillator`、`WavetableOsc` | `PolyBLEP` のノコギリ・矩形・三角とサイン、段つきの表を読むウェーブテーブル |
| `WhiteNoise`、`PinkNoise` | 種から決まる雑音 |
| `Svf`、`Ladder` | 遅れのない帰還のフィルター (2 次、4 次 + `tanh`) |
| `SubtractiveVoice`、`FmVoice` | 減算方式 (オシレーター 2 つ + 雑音 → フィルター → 音量) と、2〜4 オペレーターの FM |
| `legacy::{LegacySaw, LegacyKick, LegacyHat}` | いまの 3 つの音源を、状態を持つ発音に移したもの |

- 確保するのは `new` だけ。1 フレームの手間は、鳴っている発音の数に比例する (クリップのノート数にはよらない)。
- 位相は毎フレーム足し込む。音程を途中で変えても波形は途切れない。
- 横取りする相手は、発音と消音の順番だけで決まる: 余韻に入っているもののうち先に離したもの、なければ先に発音したもの。
- 同じイベントを同じフレームに置けば、ブロックをどう切っても出力は 1 ビットも変わらない。
- 設定の範囲は定数 (`MIN_*` / `MAX_*`) で、外の値は端に寄せる。大きさは止めない。

アプリでは、`dispatch` のたびに最新の `Project` を `ArcSwap` に入れ、音声スレッドがそれを読む (ロックなし)。

## 時間

時間の型は `crates/aoto-core/src/time.rs` にまとめてある。契約はモジュール先頭のコメントが正。
(`Project`・`Command`・エンジンは、まだこの型を使っていない。つなぐのは別の変更。)

- **フレームと拍は別の型。** `SampleFrame` は整数のフレーム位置、`Beats` は整数の tick (1 拍 = `TICKS_PER_BEAT`)。
  単位をまたぐ演算子はなく、行き来は `TempoClock` (`TempoMap::clock(SampleRate)` で作る) の
  `beats_at` / `frame_at` だけ。浮動小数の拍を足し込んで時計にしない。
- **変換は正確。** フレーム → 拍 → フレームは元に戻る。拍 → フレーム → 拍のずれは 1 フレーム未満で、時間がたっても増えない。
  テンポの変更は、その拍に届いた最初のフレームちょうどで起きる。
- **イベントは、その拍を含むフレームで起きる。** ブロック `[s, e)` が受け持つ拍は `[beats_at(s), beats_at(e))`。
  隣のブロックとすき間なくつながるので、ブロックをどう切っても、同じイベントが同じフレームで起きる (`TempoClock::events_in`)。
- **ループと頭出しは、ブロックを区間に切る。** `LoopRegion::split` / `Seek::split` が返す区間を順に処理する。
  ループの終わりちょうどのイベントは鳴らず、始まりちょうどのイベントは折り返したフレームで鳴る。
- **格子へそろえる。** `Grid` (1 小節・1/4・1/8・1/16・なし) と `TimeSignature` から次の境界を求める
  (`Grid::at_or_after`、フレームなら `TempoClock::next_grid_frame`)。

## プロジェクトファイル

`.aoto` は、版つきの封筒に入った `Session` (プロジェクト + Undo/Redo 履歴) の JSON。履歴ごと保存するので、開き直しても Undo できる。

```json
{"format":"aoto-project","version":1,"payload":{"project":{…},"undo":[…],"redo":[…]}}
```

CLI のファイルモードもアプリも、読むときは `aoto_file::load`、書くときは `aoto_file::save` だけを通る。

読み込みは次の順に進み、どこで断っても、開いているプロジェクトもファイルも変わらない。

1. **封筒を開く** (`aoto-file/src/format.rs`) — `format` のない JSON は、封筒ができる前の裸の `Session` (版 0) として読む。
   いまの aoto より新しい版は、ここで断る。読める部分だけで開くと、保存したときに新しい版の中身を壊すため。
2. **いまの版まで上げる** (`aoto-file/src/migrations/`) — 版 N を版 N+1 にする手順を順に通す。
   手順は型のない JSON を書き換えるので、古い版の形を Rust の型として残さなくてよい。
3. **型つきで読む** — いまの版が知らない項目、足りない項目、2 度書かれた項目があれば断る。
   知らない項目を読み飛ばすと、次の保存で黙って消えるため。足りない項目を既定値で補うのは、古い版からの手順だけ。
4. **値を検査する** (`aoto-file/src/validation.rs`) — 読み込みは `Command` を通らないので、いまのプロジェクトと履歴のすべてを検査する。
   コマンドでは作れない中身 (範囲外の値、シーン数と合わないスロット、長すぎる履歴、大きすぎるファイル) は、場所つきのエラーで断る。
   値の範囲は `aoto-core` の `check_*` が唯一の定義で、コマンドと `Project::validate` の両方がそれを呼ぶ。

保存はいつもいまの版で書く。隣に書いてから置き換えるので、途中で失敗しても元のファイルは残る。

ファイルの形を変える (項目を足す・消す・意味を変える) ときは版を上げる: 手順を 1 つと、新しい版で保存した見本を 1 つ足す
(`aoto-file/src/migrations/mod.rs`、`aoto-file/tests/fixtures/README.md`)。
見本はそれぞれの版の aoto が実際に保存したファイルで、すべての見本が「読める・上げた結果がいつも同じ・検査を通る・保存し直しても同じ」ことを
`aoto-file/tests/format.rs` が確かめる。版を上げずに `Project` の項目を変えると、いまの版の見本が読めなくなって落ちる。

## 起動中のアプリと CLI

`aoto --live <コマンド>` は、アプリが待ち受けている Unix ソケット (既定は一時フォルダの `aoto.sock`、`AOTO_SOCKET` で変更) に
`Request` を 1 行の JSON で送る。アプリは GUI からの操作と同じ `handle` に渡し、結果を画面にも知らせる (`external_change` イベント)。
コマンドのほかに、新規・開く・保存 (`aoto --live new / open / save`) もここを通る。
