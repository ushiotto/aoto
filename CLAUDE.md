# aoto

エレクトロニック向けの DAW。macOS 専用。GUI (Tauri 2 + React + TypeScript) と CLI (`aoto`) があり、
**GUI でできる操作はすべて CLI でもできる**ことが必須条件。

設計は [docs/architecture.md](docs/architecture.md)、進め方は [docs/development.md](docs/development.md)。

## 変更後に必ず通すもの

```sh
scripts/check.sh
```

CI も同じスクリプトを呼ぶ。決まりごとの大半はここで検査され、落ちたときのメッセージに直し方が書いてある。
検査をよける (`#[allow]`、`--no-verify`、テストを消す) のではなく、原因を直す。

## 検査が守っている決まり (覚えなくてよいが、知っておく)

| 決まり | 落ちる検査 |
| --- | --- |
| 状態を変える経路は `aoto_app::App::execute(Request)` だけ (プロジェクトと再生は、その中の `Session::dispatch(Command)`)。新しい操作は `Command` か `Request` の variant として足す。失敗した依頼は何も変えない | コンパイル (文書もプロジェクトも外から書き換えられない)、`aoto-app/tests/execute.rs`、`aoto-cli/src/parity.rs` (どの variant も CLI から実行できる) |
| `Command` の variant はすべて、編集か再生かを選ぶ (`Command::route`)。再生 (起動・停止) は Undo・revision・保存の対象外で、再生の状態はプロジェクトにもファイルにも入れない | コンパイル、`aoto-core/tests/runtime.rs` |
| `Command` の variant はすべて性質テスト (`crates/aoto-core/src/strategies.rs` の `edit()` か `runtime()`) の対象にする | `the_strategies_generate_every_command_in_its_own_class` |
| 失敗したコマンドは状態を一切変えない。番号 (track / scene / note) はすべて 1 始まり | 同じファイルの性質テスト |
| 編集の `Command` はすべて、取り消せる変更 (`Project::plan` が返す `Change`) にする。プロジェクトの写しを履歴に持たない。Undo → Redo は ID まで同じ状態に戻り、まとめて実行 (`batch`) はどこで失敗しても何も変えない | コンパイル (`plan` に「それ以外」の腕がない)、`aoto-core/tests/history.rs` |
| `Command` や `Project`、アプリと画面の間の型 (`aoto-ipc` の `Request` / `View`) を変えたら `scripts/gen-types.sh` を実行し、`apps/desktop/src/bindings/` をコミットする (手で書き換えない) | `check.sh types` |
| `aoto-core` と `aoto-engine` は I/O・スレッド・ロックを持たない。依存してよいクレートは層で決まる | clippy (`crates/*/clippy.toml`)、`aoto-harness/tests/layering.rs` |
| フロントエンドの置き場所: Tauri に触るのは `src/api.ts` だけ、effect・タイマーは `src/hooks/` だけ、計算・整形・Command の組み立ては `src/logic/` (単体テストつき)、コンポーネントは薄く | `check.sh frontend` (oxlint、`apps/desktop/lint/aoto-plugin.ts`、`src/test/structure.test.ts`) |
| フロントエンドで型の抜け道を使わない (`any`・`as`・`!`・`@ts-ignore`・理由のない disable)。Rust から生成された型と同じ名前の型を手で書かない (`src/types.ts` から import する) | `check.sh frontend` (oxlint、`aoto/no-handwritten-binding-type`、`tsc`) |
| 色は `src/styles.css` の `:root` の CSS 変数だけ。角丸なし。フォントは UI のフォントだけ | `check.sh frontend` (stylelint、`aoto/no-color-outside-css`)、`check.sh visual` (描かれた結果を見る `visual/designGuard.ts`) |
| 画面の見た目を意図せず変えない。意図して変えたら `scripts/update-visual.sh` (基準の画像は CI が撮る: `--from-ci`) | `check.sh visual` (CI の frontend。画像は artifact `visual`) |
| 画面の部品を足した・消した・名前を変えたら `scripts/update-visual.sh` で `docs/feature-map.md` を作り直す (手で書き換えない) | `check.sh visual` (`visual/featureMap.spec.ts`) |
| スクリーンショット用の台本 (`apps/desktop/visual/scripts/`) は Rust のモデルから作る (手で書き換えない) | `aoto-harness/tests/gui_scripts.rs`、音声の台本は `apps/desktop/src-tauri/src/audio_tests.rs` |
| `Command` と `Request` はすべて、画面から実行できるか `src/cliOnly.ts` に理由つきで載っている | `check.sh frontend` (`src/test/parity.test.ts`) |
| 画面の下に出る CLI の行は、実行すると画面の操作と同じ依頼になる (`aoto --live ...`) | `src/logic/cli.test.ts` と `aoto-cli` の `every_line_the_gui_shows_reproduces_its_request` |
| 途中のもの (ドラッグ・打ちかけ・確認) は `src/hooks/useBound.ts` で持ち、文字を打つ欄は `src/components/TextFields.tsx` のものを使う。いまの値から決まる Command は `Intent` で作る。フォーカスを行き場のないままにしない。タイマー・リスナー・購読を片づけ忘れない | `check.sh frontend` (`aoto/no-raw-input`、`tsc`、`src/test/unfinished.test.tsx`、`focus.test.tsx`、`leaks.ts`) |
| フロントエンドの整形 (Prettier) | `check.sh frontend`、`.githooks/pre-commit` |
| 音声スレッドの経路 (`Engine::render`、計画の受け取り、アプリのコールバックの中身 `audio::Renderer::fill` / `Faults::record`) は、メモリの確保も解放も I/O もしない。ブロックの切り方でも、中身が同じ計画への取り替えでも出力が変わらない。仕事は、鳴っている発音 (トラックごとに上限つき) とイベントの数で決まり、発音は鳴りっぱなしにならない。計画を解放するのは制御側だけ | `aoto-engine/tests/realtime.rs`、`tests/render.rs`、`tests/plan.rs`、`tests/voices.rs`、`tests/scheduler.rs`、`tests/exchange.rs`、`aoto-harness/tests/plan_exchange.rs`、`apps/desktop/src-tauri/src/tests.rs` |
| 音声の設定 (出力デバイス・レート・バッファ) は、プロジェクトにも Undo にも入れない (アプリの設定ファイル)。音声の流れは 1 つまでで、開く・止める・立て直すを決めるのは `audio_control::Controller` だけ。テストは本物のデバイスを開かない (`audio_devices::mock`) | `apps/desktop/src-tauri/src/audio_tests.rs`、`aoto-app/tests/execute.rs` |
| 音声ファイルの中身を読み書きする依頼は、仕事にする (`aoto-app/src/jobs.rs`): `App::execute` の中では中身に触らず、長い準備は錠なしで進め、確定は 1 度だけ・頼まれた文書にだけ。やめても書きかけも参照も残さない | コンパイル (`jobs.rs` の `compile_fail`)、`aoto-app/tests/assets/jobs.rs`、`reachable.rs` |
| 音作りの値は、デバイスのパラメータ (`ParamId`)。範囲・単位・既定値を書くのは `ParamId::descriptor` の表だけで、コマンドの検査・CLI のヘルプ・`show`・画面の表 (`bindings/PARAMETERS.ts`) はそこから作る。設定する経路は `device-set-param` だけ | `aoto-core/tests/devices.rs`、`aoto-file/tests/devices.rs`、`aoto-cli` の `the_help_validation_and_show_agree_on_every_parameter`、`check.sh types` |
| 版 4 までのトラックと同じ並びのデバイスチェーンは、同じ入力に、前のエンジンの加工と 1 ビットも違わない音を出す。エンジンのデバイスの状態は `DeviceId` についていく (動かしても消えず、抜けば残らない) | `aoto-engine/src/chain.rs` のテスト、`aoto-engine/tests/devices.rs` |
| 0 dB を超える音を勝手に止めない (リミッターは任意) | `aoto-engine/tests/render.rs` |
| 音を意図せず変えない。意図して変えたら `scripts/update-golden.sh` | `aoto-harness/tests/golden_audio.rs` |
| `unsafe`・`unwrap`・`expect`・`panic!`・添字アクセス・`println!` 禁止 (テストは除く)。例外は `#[expect(..., reason = "...")]` | clippy (`Cargo.toml` の `[workspace.lints]`) |
| `main` へ直接 push しない。ブランチを切り、プルリクエストで CI (`ci-ok`) を通す | `.githooks/pre-push` (`git config core.hooksPath .githooks` で有効) |
| PR は `scripts/merge-pr.sh <番号>` でマージする (いまの `main` を含む先頭の commit で `ci-ok` が通っているときだけマージされる) | `scripts/merge-pr.sh` |
| PR の本文に「検証」(実行したコマンドと結果) を書く | CI の `PR / body` |

## 検査できない決まり

- **GUI でできる操作はすべて CLI でもできる。** 画面に操作を足すときは、それが `Request` 1 つ
  (`Command` 1 つか、`new` / `open` / `save`) で表せることを確かめる。フロントエンドだけで完結する状態変更を作らない。
- **決まりを足すなら、文章より先に機械。** API の形 > lint・型 > テスト > 文章の順に考える (docs/development.md)。
  このファイルに行を足すのは最後の手段。
- **音は数値で確かめる。** 音に関わる変更は `aoto render out.wav --scene <SCENE>` で書き出し、返ってくる JSON
  (ピーク・RMS・0 dB 超えサンプル数) を PR の「検証」に貼る。
- **音を鳴らすコマンドに注意。** `aoto --live <コマンド>` は起動中のアプリに対して実行され、画面と音にそのまま反映される
  (`--live` なしはプロジェクトファイルを編集)。`--live clip-launch` などは実際にスピーカーから音が出る。
- コードのコメントとドキュメントは日本語、コミットメッセージと PR の題は英語。

アプリの起動は `cd apps/desktop && npm run tauri dev`。

## デザイン

Blueprint テーマ: グレー寄りの青みの白 (Frost)、濃紺の線、コバルト青、等幅フォント、角丸なし。
色は `apps/desktop/src/styles.css` の CSS 変数で管理する。
