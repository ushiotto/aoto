# 設計

## 1 つの入口

アプリに頼めることは、すべて `Request` (`crates/aoto-ipc/src/lib.rs`) の variant で、実行する入口は
`aoto_app::App::execute(Request)` の 1 つしかない。画面も、`aoto --live` も、プロジェクトファイルに対する `aoto` も、ここに届く。

```
画面 (Tauri の execute) ──────────┐
aoto --live <操作> (IPC) ─────────┼─▶ App::execute(Request) ─▶ Document ─┬─▶ 音声スレッドへ渡す
aoto <操作> (execute_on_file) ────┘        (aoto-app)                    └─▶ ファイル (開く・保存)
```

| `Request` | 分類 (`Request::class`) | すること | プロジェクトファイルに対して (`aoto <操作>`) |
| --- | --- | --- | --- |
| `show` | 読むだけ | いまの状態を返す | 読んで返す |
| `dispatch` (`Command` 1 つ) | `Command` の分類 (編集 / 再生。下の節) | `Session::dispatch` に渡す | 編集は、読んで・実行して・保存する。再生は断る |
| `new`、`open`、`save` | 文書の操作 | 開いている文書 (`Document`) を入れ替える・保存する | 断る (起動中のアプリが要る) |

- **依頼の型は 1 つ。** アプリと CLI が交わす型 (`aoto_ipc::Request`) が、そのまま実行の入口が受ける型。
  画面用・CLI 用・実行用に別々の enum を持たないので、手でそろえるものがない。
  variant を足すと、分類 (`Request::class`)・実行 (`App::execute`)・CLI での書き方 (`aoto-cli/src/parity.rs` の `arguments`) を
  書くまでコンパイルが通らない (どれも「それ以外」の腕がない `match`)。
- **`Document` は外から変えられない。** `App` が見せるのは `&Document` で、変える関数はどれも `aoto-app` の中からしか呼べない
  (`aoto-app/src/lib.rs` の先頭の `compile_fail` が確かめる)。`aoto-cli` と `aoto-desktop` は `aoto-file` に依存しないので、
  文書を自分で読み書きする道もない (`layering.rs`)。
- **失敗した依頼は何も変えない。** プロジェクト、再生の状態、保存していない変更の印、ファイルの場所、世代、revision、
  ディスクのファイルのどれも (`aoto-app/tests/execute.rs` の性質テスト。読めないファイル・書けない場所、ファイルモードの保存の失敗を含む)。
  ディスクについての例外は 1 つだけ: 保存しようとした場所の隣に、排他のための `.<ファイル名>.lock` が新しくできることがある
  (テストが比較から外すのも、その依頼が排他した場所の lock ファイルだけ)。
- **音声スレッドへの受け渡しは 1 か所。** `App::new` に渡した関数が、最初の状態と、鳴らすものが変わりうる依頼
  (コマンド、新規、開く) が通るたびに、変わったあとの `Document` を 1 度受け取る。保存と読むだけの依頼、失敗した依頼では呼ばれない。
  渡すかどうかは、依頼の variant ごとに `aoto-app` の `reaches_the_sound` が決める (「それ以外」の腕がない `match`)。
  この関数は `App` を入れた `Mutex` を持ったまま呼ばれるので、`App` に戻らず、待たない (写して `ArcSwap` に置くだけ)。

プロジェクトの中身は、その内側でも入口が 1 つ。aoto の状態は 2 つある: 保存される文書 `Project` (テンポ、トラック、シーン、クリップ、ノート) と、
保存されない再生の状態 `Runtime` (どのトラックがどのクリップを鳴らしているか)。どちらも、変える方法は 1 つしかない。

```
                               ┌─▶ Project (編集。Undo の履歴に残り、保存される)
Command ─▶ Session::dispatch ──┤
                               └─▶ Runtime (再生。履歴にもファイルにも入らない)
```

- `Command` (`crates/aoto-core/src/command.rs`) は、プロジェクトと再生について「できる操作」の一覧そのもの。
- `Session` はプロジェクトと Undo/Redo の履歴、再生の状態を持つ。どちらも外から読めるだけで
  (`Session::project()`、`Session::runtime()`)、
  書き換える手段は `dispatch` しか公開していない。GUI 専用の抜け道は、作ろうとしてもコンパイルが通らない。
- 失敗した `dispatch` は状態を一切変えない (複製に適用して、成功したときだけ差し替える)。
- 番号 (track / scene / note) はすべて 1 始まり。

## 編集と再生

どの `Command` も、編集か再生かのどちらかに決まっている (`Command::class`)。決めているのは `Command::route` の 1 つの `match` で、
「それ以外」の腕がないので、variant を足すと、どちらかを選ぶまでコンパイルが通らない。

| | 編集 (`CommandClass::Edit`) | 再生 (`CommandClass::Runtime`) |
| --- | --- | --- |
| コマンド | 下の 3 つ以外すべて。`undo` / `redo` を含む | `clip-launch`、`scene-launch`、`track-stop` |
| 変えるもの | `Project` | `Runtime` |
| Undo の履歴 | 残る | 残らない |
| プロジェクトの revision | 1 増える | 変わらない (`runtime.revision` が 1 増える) |
| 保存していない変更 (`dirty`) | なる | ならない |
| プロジェクトファイルに対して (`aoto <コマンド>`) | 実行して保存する | 断る (`--live` と `render --scene` を案内する) |

- **再生の状態は ID で持つ。** `Runtime` の中身は「トラックの ID → 鳴らしているクリップの ID」。シーンの番号ではないので、
  並びが変わっても同じクリップを指し続ける。
- **プロジェクトが変わったら、合わせ直す。** 編集・Undo・Redo のたびに、もうないトラックやクリップを指す行を消す
  (そのトラックは止まる)。行を足すことはない。だから、Undo / Redo で鳴り出すことはなく、
  `Runtime` がプロジェクトにないクリップを指すこともない (`aoto-core/tests/runtime.rs`)。
- **ファイルにも履歴にも入らない。** `Session` の `runtime` は保存されない。読んだセッションは、何も鳴っていない状態から始まる。
  新規・開くは、`Document` ごと入れ替えるので、前のプロジェクトで鳴っていたものも止まり、文書の世代 (`Generation`) が進む。
- **書き出しは、何を鳴らすかを言う。** `aoto render out.wav --scene 3` や `--clip 2 3` (何度でも) は、
  セッションを変えずに「これを起動したら」の `Runtime` を作って書き出す (`Runtime::launching`)。
  `--live` で何も指さなければ、起動中のアプリでいま鳴っているものを書き出す。
  書き出し先が、書き出すプロジェクトのファイル (`--live` ならアプリが開いているファイル) なら、何も書かずに断る。

## ID と revision

並び順 (`Vec` の位置) は表示のためのもので、「どれか」は ID が決める (`crates/aoto-core/src/ids.rs`)。

- **ID** — トラック・シーン・クリップ・ノートは、それぞれ `TrackId` / `SceneId` / `ClipId` / `NoteId` を持つ。
  種類ごとに別の型で、数から作る手段は公開していない (プロジェクトの中にあるものを受け取って使う)。
  `Session` が持つ 1 つのカウンタ (`next_id`、ファイルに保存される) から配り、履歴の外にあるので Undo しても戻らない。
  だから、消えたものの ID を別のものが使うことはない。Undo で戻ってきたものは、前と同じ ID を持つ。
- **selector** — コマンドは対象を、1 始まりの番号か ID で指す。解決は `dispatch` の中で 1 度だけ、そのときの状態に対して行う
  (`Project` の `track_index` から `clip_mut` まで)。番号は並びが変われば別のものを指し、ID は同じものを指し続け、消えたあとはエラーになる。

  | 指し方 | CLI | JSON | 型 |
  | --- | --- | --- | --- |
  | 番号 (1 始まり) | `3` | `3` | `Ref::Position` |
  | ID | `id:17` | `{"id":17}` | `Ref::Id` |
  | クリップの ID (クリップを指す `scene` に) | `clip:17` | `{"clip":17}` | `ClipRef::Clip` |

  クリップは「トラックの、どのシーンの行か」で指す (`track` と `scene`)。`scene` にクリップの ID を書くと、
  そのクリップが置き換えられたり消されたりしたあとはエラーになる。
- **revision** — `Session::revision` は、成功した編集 1 つごとに 1 増える。失敗したコマンドでは変わらない。
  Undo / Redo も成功した編集なので、中身が前と同じに戻っても revision は戻らずに増える
  (revision は「何番めに見えた状態か」で、大きいほうが必ず新しい)。ファイルに保存され、開き直しても続きから数える。
  コマンドには「この revision を見て出した」という前提を添えられる (`Session::dispatch_expecting`、
  CLI は `--expected-revision`、アプリへの依頼は `expected_revision`)。違っていれば、何も変えずに `StaleRevision` で断る。
  再生のコマンドにも添えられる (番号で指したクリップが、見ていたものと同じであることを確かめられる)。
- **再生の revision** — 再生のコマンドは、プロジェクトの revision ではなく `Runtime::revision` (`runtime.revision`) を 1 増やす。
  保存されず、新規・開くで 0 に戻る。数を 2 つに分けてあるのは、再生がプロジェクトを変えないことを数でも言うため:
  誰かが起動しても、`--expected-revision` を添えた編集は古くならず、ファイルに書く revision も変わらない。
  1 つの文書を見ているあいだ、どちらの数も減らないので、2 つの表示のどちらが新しいかは
  「`revision` が大きいほう、同じなら `runtime.revision` が大きいほう」で決まる。
- `show` とコマンドの結果は、プロジェクト (すべての `id` を含む) と `revision`、再生の状態 `runtime` を返す (`ProjectView`)。
  何が鳴っているかは `runtime.playing` (`{"track": <ID>, "clip": <ID>}` の並び) で分かる。

GUI も CLI もこの入口を使うので、**GUI でできる操作はすべて CLI でもできる**。
CLI のサブコマンドは `Command` から自動で作られる (`clap` の flatten) ので、`Command` に variant を足せば CLI に現れる。
フロントエンドの型も `Command` と `Project` から生成する (`scripts/gen-types.sh` → `apps/desktop/src/bindings/`)。

## 層

下の層ほど、できることが少ない。矢印は「依存してよい」向き。

```
aoto-desktop (Tauri、cpal)     aoto-cli (clap)      一番上: CLI は aoto-audiofile にも依存する。aoto-file には依存しない
        └───────────┬───────────────┘
                aoto-app ──────────────┐            アプリケーション層: 開いている文書と、実行の入口
        ┌───────────┤                  │
   aoto-file     aoto-ipc     aoto-engine           真ん中: それぞれ aoto-core だけに依存する (aoto-engine は一番上から使う)
        └───────────┼──────────────────┘
                aoto-core                           一番下: 何にも依存しない
```

| クレート | 持つもの | 持たないもの |
| --- | --- | --- |
| `aoto-core` | `Project`、`Runtime`、`Command`、`Session` (Undo/Redo) | I/O、スレッド、ロック、時計、環境変数、UI |
| `aoto-engine` | `Engine::render`、音源、歪み、フィルター、`analyze` | I/O、スレッド、ロック。`render` の中ではメモリ確保も |
| `aoto-file` | `.aoto` の読み書き (版の封筒、古い版からの手順、検査、排他) | 音、通信、開いている文書の状態 |
| `aoto-audiofile` | WAV の逐次読み書き、オフラインのレート変換 | ワークスペース内の依存、プロジェクトの知識 |
| `aoto-midifile` | SMF 形式 0・1 の読み書き、ノートの対応づけ、PPQ 変換 | ワークスペース内の依存、プロジェクトの知識 |
| `aoto-ipc` | Unix ソケット (1 行 1 JSON)、`Request` / `Response`、サーバーの上限 (`Limits`) | 状態 (受け取ったものを渡すだけ)。上限のない読み込み・接続・待ち時間 |
| `aoto-app` | `App` (開いている `Document`: ファイルの場所、未保存の有無、世代)、`App::execute`、`execute_on_file` | スレッド、ロック、音声デバイス、ウィンドウ |
| `aoto-cli` | `aoto` バイナリ、WAV の書き出し | 独自の操作 (サブコマンドは `Command` そのもの)、ファイルの読み書き (`aoto-app` に頼む) |
| `aoto-desktop` (`apps/desktop/src-tauri`) | ウィンドウ、音声デバイス、CLI の待ち受け、`App` を入れる `Mutex` | 独自の状態変更 (`handle` がすべて `App::execute` に渡す) |
| `aoto-harness` | リポジトリ全体の決まりを検査するテスト、性能の計測 (`scripts/bench.sh`) | 製品のコード |

この表は 2 か所で検査される。

- **どのクレートに依存してよいか**: `crates/aoto-harness/tests/layering.rs` の `ALLOWED`。
  表にない依存を足すとテストが落ちる。テスト用の依存 (dev-dependencies) も、上の層を指すと落ちる。
  複数のクレートをまたぐテストは `aoto-harness` に置く。
- **下の 2 層が I/O などに触れないこと**: `crates/aoto-core/clippy.toml` と `crates/aoto-engine/clippy.toml` の
  `disallowed-methods` / `disallowed-types`。`std::fs`、`std::thread::spawn`、`std::sync::Mutex` などを使うと clippy が落ちる。
  `crates/aoto-app/clippy.toml` は、スレッドとロックを止める (ファイルは読み書きしてよい)。

## 音声エンジン

`Engine::render(Generation, &Project, &Runtime, &mut [f32])` が、ステレオ interleaved の次のブロックを書く。
どう鳴るかは `Project`、何を鳴らすかは `Runtime` が決める。どちらも読むだけ。

- 音声スレッドで呼ばれる。メモリ確保・ロック・I/O をしない。
  トラックごとの状態 (フィルターなど) は `MAX_TRACKS` ぶんを `Engine::new` で確保しておく。
- トラックごとの状態は、並び順ではなく `TrackId` に結びつく。トラックを消しても、残ったトラックは自分の状態を使い続ける
  (ブロックの先頭で、いなくなったトラックの置き場を空け、新しいトラックにまっさらな状態を割り当てる)。
- ID は 1 つのプロジェクトの中でしか一意でない。別のプロジェクト (新規・開く) には同じ数の `TrackId` があるので、
  プロジェクトと一緒に「どの文書か」(`Generation`) を受け取り、前のブロックと違えば、トラックごとの状態をすべて捨てる。
- 同じ入力なら、ブロックをどう切っても同じ出力になる。音源は「ノート先頭からの経過時間」だけで波形を決め、
  持ち越す状態はフィルターとサンプルホールドだけ。
- 内部は 64-bit float、出力は 32-bit float。0 dBFS を超えても止めない。リミッターは入れていない。

アプリでは、`App::execute` が通るたびに (上の「音声スレッドへの受け渡しは 1 か所」)、最新の `Project` と `Runtime`、
その文書の世代 (`Document::generation`。新規・開くのたびに変わる) を 1 組にして `ArcSwap` に入れ、音声スレッドがそれを読む (ロックなし)。

### WAV 書き出し

`aoto render` は `render_blocks` が渡すステレオ 2,048 フレーム以下のブロックを順に書く。
ピーク、二乗和、0 dB 超のサンプル数は量子化前に集計する。既定の `--format f32` は 0 dB 超も保持する。
`i24` と `i16` は PCM の表現範囲に収める。TPDF ディザーはライブラリで明示的に有効化できる。
RIFF の長さは `finish` で確定し、4 GiB を超える書き込みは `Error::TooLarge` で断る。

### エフェクトの部品

`aoto_engine::dsp` (`crates/aoto-engine/src/dsp/`) は、これから作るエフェクトの部品。契約はモジュール先頭のコメントが正。
(`Engine::render` は、まだこの部品を使っていない。デバイスとしてつなぐのは別の変更。)

| 部品 | 中身 |
| --- | --- |
| `Smoother` | 設定の変更をならす (1 次の遅れ / 直線) |
| `Biquad`、`Eq` | RBJ の 2 次フィルター (ピーキング・シェルフ・ローパス・ハイパス・ノッチ) と、4 バンドのイコライザー |
| `DelayLine`、`Delay` | 長さの上限を先に決める遅延線 (直線 / 3 次の補間) と、フィードバックつきのディレイ |
| `EnvelopeFollower`、`Compressor`、`Limiter` | 音量の検出、コンプレッサー (サイドチェイン・先読み)、ブリックウォールリミッター |
| `Adsr` | エンベロープ (ゲートはサンプル単位) |
| `Reverb`、`Chorus` | 8 本の遅延線の FDN リバーブ、ステレオのコーラス |
| `Saturator` | tanh / ソフトクリップ。任意で 2 倍のオーバーサンプリング (32 フレーム遅れる) |

- 確保するのは `new` だけ。`process`・`tick`・`set_*` は確保・ロック・I/O をしない。
- 状態は 1 フレームずつ進む。設定の変更は次のフレームから効き、同じ値の再設定は何も変えないので、ブロックをどう切っても同じ出力になる。
- 設定の範囲は定数 (`MIN_*` / `MAX_*`) で、外の値は端に寄せる。入力が有限なら出力も有限。
- 大きさを止めるのは `Limiter` と `Saturator` だけ。どちらも、ユーザーが挿したときだけ動く部品。
- 遅れは `Processor::latency_frames` で分かる。拍からフレームへの変換は、呼ぶ側が `TempoClock` で行う。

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

`.aoto` は、版つきの封筒に入った `Session` (プロジェクト + Undo/Redo 履歴 + revision + 次に配る ID) の JSON。履歴ごと保存するので、開き直しても Undo できる。
再生の状態は入らない (開いた直後は何も鳴っておらず、Undo / Redo で鳴り出すこともない)。

```json
{"format":"aoto-project","version":3,"payload":{"project":{…},"undo":[…],"redo":[…],"revision":12,"next_id":40}}
```

読み書きするのは `aoto-app` だけで、読むときは `aoto_file::load`、書くときは `aoto_file::save` だけを通る。
読んで・変えて・書く (CLI のファイルモードの編集。`aoto_app::execute_on_file`) は `aoto_file::edit` を通る。

読み込みは次の順に進み、どこで断っても、開いているプロジェクトもファイルも変わらない。

1. **封筒を開く** (`aoto-file/src/format.rs`) — `format` のない JSON は、封筒ができる前の裸の `Session` (版 0) として読む。
   いまの aoto より新しい版は、ここで断る。読める部分だけで開くと、保存したときに新しい版の中身を壊すため。
2. **いまの版まで上げる** (`aoto-file/src/migrations/`) — 版 N を版 N+1 にする手順を順に通す。
   手順は型のない JSON を書き換えるので、古い版の形を Rust の型として残さなくてよい。
3. **型つきで読む** — いまの版が知らない項目、足りない項目、2 度書かれた項目があれば断る。
   知らない項目を読み飛ばすと、次の保存で黙って消えるため。足りない項目を既定値で補うのは、古い版からの手順だけ。
4. **値を検査する** (`aoto-file/src/validation.rs`) — 読み込みは `Command` を通らないので、いまのプロジェクトと履歴のすべてを検査する。
   コマンドでは作れない中身 (範囲外の値、シーン数と合わないスロット、長すぎる履歴、大きすぎるファイル、
   2 度使われている ID、まだ配っていない ID) は、場所つきのエラーで断る。
   履歴は古い順にも通して見る: 消えた ID がまた現れる、ID の種類や入っている先 (親) が途中で変わるファイルも断る。
   値の範囲は `aoto-core` の `check_*` が唯一の定義で、コマンドと `Project::validate` の両方がそれを呼ぶ。

保存はいつもいまの版で書く。隣に新しく作ったファイル (`.<ファイル名>.<pid>.tmp`) に書いてから置き換えるので、途中で失敗しても元のファイルは残る。
その名前にすでにファイルがあれば、触らずに別の名前 (`.<ファイル名>.<pid>.<n>.tmp`) を試す。失敗したときに消すのは、その保存が作ったファイルだけ。
`aoto render` の書き出し先 (WAV) は、置き換えではなく、その場所に直に書く (プロジェクトファイルには書かない)。

書き換えは、ファイルごとに 1 つずつ。`save` と `edit` は、隣の `.<ファイル名>.lock` を排他してから進む
(プロジェクトファイルそのものは保存のたびに置き換わるので、排他の相手にできない。lock ファイルは消さない)。
`edit` は読む前から書き終えるまで排他を持つので、同じ revision を前提にした書き換え (`--expected-revision`) が重なっても、
成功するのは 1 つで、ほかは保存後の中身を読んで `StaleRevision` で断られる。読むだけ (`show`、`render`) は排他を待たない。

版 1 までのファイルには ID がないので、上げるときに振る (`migrations/v1_to_v2.rs`)。履歴の中の同じものには同じ ID を振るが、
同じだと証明できない遷移 (同じ名前でのクリップの置き換え、中身が等しいものの片方を消したあと) では、引き継がずに新しい ID を振る。

版 2 までのファイルには、トラックごとの `playing` (再生中のシーン番号) がプロジェクトにも履歴にも入っていた。
上げるときに値を見ずに消し、それで同じ中身になった隣り合う履歴 (起動・停止だけを記録していたもの) を 1 つにまとめる
(`migrations/v2_to_v3.rs`)。revision は減らさない。

ファイルの形を変える (項目を足す・消す・意味を変える) ときは版を上げる: 手順を 1 つと、新しい版で保存した見本を 1 つ足す
(`aoto-file/src/migrations/mod.rs`、`aoto-file/tests/fixtures/README.md`)。
見本はそれぞれの版の aoto が実際に保存したファイルで、すべての見本が「読める・上げた結果がいつも同じ・検査を通る・保存し直しても同じ」ことを
`aoto-file/tests/format.rs` が確かめる。版を上げずに `Project` の項目を変えると、いまの版の見本が読めなくなって落ちる。

## 起動中のアプリと CLI

`aoto --live <コマンド>` は、アプリが待ち受けている Unix ソケット (既定は一時フォルダの `aoto-v<版>.sock`、`AOTO_SOCKET` で変更) に
`Request` を 1 行の JSON で送る。アプリは GUI からの操作と同じ `handle` (その先は `App::execute`) に渡し、
結果を画面にも知らせる (`external_change` イベント)。コマンドのほかに、新規・開く・保存 (`aoto --live new / open / save`) もここを通る。

ソケットの名前には、やりとりする JSON の形の版 (`aoto_ipc::PROTOCOL_VERSION`) が入る。版の違う CLI とアプリは互いを見つけられないので、
読めない応答で失敗するのは、依頼が実行されたあとではなく、何も変わる前になる。形を変えたら版を上げる
(上げ忘れると `aoto-ipc/tests/protocol.rs` が落ちる。指紋の書き直しは `scripts/update-protocol.sh`)。
`AOTO_SOCKET` で場所を指したときは、版を確かめない。
