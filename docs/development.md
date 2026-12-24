# 開発の進め方

## 信頼のピラミッド

決まりごとは、守られる確かさの順に 4 段ある。**上の段で守れるものを、下の段に書かない。**

1. **API の形** — 間違った使い方が書けない。例: `Session` のプロジェクトは読めるだけで、変えるには `dispatch` しかない。
2. **lint と型** — 書けるが、コンパイルや clippy が通らない。例: `unwrap` 禁止、`aoto-core` で `std::fs` 禁止。
3. **テストと検証** — 通るが、実行すると落ちる。例: 性質テスト、音の指紋、層の検査。
4. **文章** — 読んだ人が守る。CLAUDE.md。最後の手段。

新しい決まりを足したくなったら、まず 1 → 2 → 3 の順に「機械に守らせられないか」を考える。
検査が失敗したときのメッセージには、**次に読む人 (AI エージェントを含む) が何をすれば直るか**を書く。
理由を説明するだけのコメントや、検査をよけるための回避策は足さない。原因を直す。

## 通すもの

```sh
scripts/check.sh              # 全部。PR を出す前に
scripts/check.sh fmt clippy   # 名前を並べると、その検査だけ
```

CI (`.github/workflows/ci.yml`) は同じスクリプトをジョブごとに呼ぶだけなので、手元で通れば CI も通る。
コンパイラの版も `rust-toolchain.toml` で同じにしてある。検査を足すときは `scripts/check.sh` に足す。

| 名前 | 中身 |
| --- | --- |
| `fmt` | `cargo fmt --all --check` |
| `clippy` | clippy (`-D warnings`)。何を止めるかは `Cargo.toml` の `[workspace.lints]` と `clippy.toml` |
| `test` | `cargo test`。性質テスト、層の検査、音の指紋を含む |
| `types` | `scripts/gen-types.sh` の結果が、コミット済みの `apps/desktop/src/bindings/` と一致するか |
| `deny` | `cargo deny check` (ライセンス・脆弱性・禁止クレート。設定は `deny.toml`)。`cargo install --locked cargo-deny` が必要 |
| `frontend` | `apps/desktop` の検査 (`npm run check` があればそれ、なければビルドとテスト) |
| `visual` | 画面のスクリーンショット・機能地図・デザインの決まり (`apps/desktop/visual`)。画像を基準と比べるのは Linux (CI) だけ |
| `desktop` | アプリ本体 (`aoto-desktop`) の clippy。macOS のみ |

フック (`git config core.hooksPath .githooks` で有効になる):

- `pre-commit` — 整形だけ (Rust は全体、フロントエンドはコミットするファイルだけ。1 秒ほど)。
- `pre-push` — `main` への直接 push を止める。それ以外のブランチでは `scripts/check.sh fmt clippy`。

## 決まりごとと、それを守らせているもの

| 決まり | 守らせているもの | 段 |
| --- | --- | --- |
| 状態を変える経路は `Session::dispatch(Command)` だけ | `Session` のプロジェクトは非公開で、読み取りの `project()` しかない | 1 |
| 新しい操作は CLI にも現れる | CLI のサブコマンドは `Command` を flatten したもの | 1 |
| `unsafe` 禁止 | `unsafe_code = "forbid"` | 2 |
| `unwrap` / `expect` / `panic!` / 添字アクセス / `todo!` / `dbg!` / `println!` 禁止 (テストは除く) | `[workspace.lints.clippy]` | 2 |
| lint の例外には理由を書く | `allow_attributes` と `allow_attributes_without_reason` (`#[expect(..., reason = "...")]` だけが通る) | 2 |
| `aoto-core` と `aoto-engine` は I/O・スレッド・ロック・時計・環境変数に触れない | 各クレートの `clippy.toml` | 2 |
| クレートの層 (何が何に依存してよいか) | `aoto-harness/tests/layering.rs` | 3 |
| 下の層のテストが上の層を使わない (クレートをまたぐテストは `aoto-harness`) | `layering.rs` の `tests_do_not_reach_up_the_layers` | 3 |
| コマンドで作れる状態は、保存して開き直せて、鳴らせる | `aoto-harness/tests/commands_to_file.rs` | 3 |
| どのクレートもワークスペースの lint を使う | `layering.rs` の `every_crate_inherits_the_workspace_lints` | 3 |
| `Command` の variant はすべて性質テストの対象 | `aoto-core/tests/properties.rs` の `edit_generates_every_command` | 3 |
| 失敗したコマンドは状態を一切変えない | 同 `state_stays_consistent_and_failures_change_nothing` | 3 |
| Undo で前の状態に戻る / JSON を往復できる | 同 `undo_restores_every_previous_state` / `commands_and_sessions_survive_json` | 3 |
| 番号は 1 始まり | 同 `numbers_are_one_based_so_zero_is_never_valid` / `number_one_is_the_first_and_the_count_is_the_last` | 3 |
| ファイルの形を変えたら版を上げる (手順と見本を足す)。古いファイルは開け続ける | `aoto-file/tests/format.rs` (見本が読めなくなる / `every_version_has_a_fixture`) | 3 |
| 手順は版 0 から抜けなく並ぶ | `aoto-file/src/migrations/mod.rs` の `the_chain_has_no_gap` | 3 |
| 新しい版のファイルを開かない。知らない項目を読み飛ばさない | `aoto-file/tests/format.rs` | 3 |
| `Engine::render` はメモリ確保をしない | `aoto-engine/tests/realtime.rs` | 3 |
| フレームと拍を混ぜて計算しない | `SampleFrame` / `Beats` は別の型で、単位をまたぐ演算子がない (`aoto-core/src/time.rs`) | 1 |
| 範囲の外のテンポ・サンプルレート・拍子、順序の乱れたテンポ変更は作れない (JSON からも) | `Bpm::new` などが `Result` を返し、中身は非公開。`aoto-core/tests/time.rs` の `json_cannot_smuggle_in_invalid_values` | 1 |
| 1 フレームは 1 tick 以上 (フレーム → 拍 → フレームが元に戻る前提) | `time.rs` の `const` の `assert!` (コンパイルが通らない) | 2 |
| フレーム ⇄ 拍の変換は正確で単調、誤差は時間がたっても増えない | `aoto-core/tests/time.rs` の `frames_to_beats_to_frames_is_exact` / `conversions_are_monotonic_and_mutually_inverse` / `a_constant_tempo_never_drifts` ほか | 3 |
| ブロックをどう切っても、同じイベントが同じフレームで起きる | 同 `block_partitions_yield_the_same_events_at_the_same_frames` | 3 |
| ループと頭出しの分割は、どのフレームもちょうど 1 度ずつ覆う | 同 `loop_splitting_covers_every_frame_exactly_once` / `seek_splitting_jumps_once_at_the_exact_frame` | 3 |
| 格子へそろえた位置は格子の上にあり、元の位置より前にならない | 同 `quantised_positions_are_on_the_grid_and_never_earlier` | 3 |
| 時間の変換・分割・反復はメモリ確保をしない | `aoto-engine/tests/time_realtime.rs` | 3 |
| ブロックの切り方で出力が変わらない | `aoto-engine/tests/render.rs` の `output_does_not_depend_on_block_size` | 3 |
| 0 dB を超える音を勝手に止めない | 同 `gain_can_push_past_0db_and_nothing_limits_it` ほか | 3 |
| 音が意図せず変わらない | `aoto-harness/tests/golden_audio.rs` (音の指紋) | 3 |
| 生成した TypeScript の型が Rust と一致 | `scripts/check.sh types` | 3 |
| 依存のライセンス・脆弱性 | `scripts/check.sh deny` | 3 |
| `main` へ直接 push しない | `.githooks/pre-push`、`.claude/settings.json` の deny | 3 |
| PR に検証を書く | CI の `PR / body` (`scripts/check-pr-body.sh`) | 3 |
| 画面の見た目が意図せず変わらない | `apps/desktop/visual/tour.spec.ts` (基準の画像 `visual/baseline/` との比較。CI だけ) | 3 |
| 描かれた要素に角丸が無い・フォントは UI のフォントだけ・色は `:root` の変数だけ | `apps/desktop/visual/designGuard.ts` (computed style) | 3 |
| 画面の部品と、それが送る `Command` の一覧 (`docs/feature-map.md`) が画面と一致 | `apps/desktop/visual/featureMap.spec.ts`、`tour.spec.ts` | 3 |
| スクリーンショット用の台本が、モデルの結果と一致 | `aoto-harness/tests/gui_scripts.rs` | 3 |
| スクリーンショットを撮るブラウザの版が CI と `package.json` で同じ | `apps/desktop/src/test/visual.test.ts` | 3 |
| デザイン (Blueprint テーマ) の、機械で見られない部分 | CLAUDE.md | 4 |

## lint で止まったら

- まずコードを直す。`unwrap` なら `?` か `ok_or`、添字なら `get` / イテレータ、`as` なら `From` / `try_from`。
- 本当に例外が要るときは、その 1 か所に `#[expect(clippy::名前, reason = "なぜここでは正しいか")]` を書く。
  `#[allow]` と、理由のない例外は通らない。`expect` は、例外が要らなくなったときにも知らせてくれる。
- pedantic のうちワークスペース全体で採らないものは、ルートの `Cargo.toml` に理由つきで並べてある。増やすのは最後の手段。
- テストのコードでは `unwrap` / `expect` / `panic!` / 添字が使える (`clippy.toml`)。
  `tests/*.rs` は先頭に `#![cfg(test)]` を書くと、ファイル全体がテストとして扱われる。

## Command を足す

例: トラックのパンを設定する `TrackSetPan`。

1. **状態** — `crates/aoto-core/src/project.rs` の `Track` に項目を足し、`Track::new` に既定値を書く。
   保存したファイルの形が変わるので、ファイルの版を上げる: `crates/aoto-file/src/migrations/` に、
   古いファイルへその項目を既定値で書き込む手順を足し、新しい版の見本を `crates/aoto-file/tests/fixtures/` に足す
   (やり方は `migrations/mod.rs` の先頭。足さないと、いまの版の見本が「項目が足りない」で読めなくなり、テストが落ちる)。
2. **Command** — `crates/aoto-core/src/command.rs` の `Command` に variant を足す。
   上に書いた `///` が CLI のヘルプになる。番号は 1 始まり。
3. **適用** — `Project::apply` に腕を足す (足さないとコンパイルが通らない)。
   値の範囲を検査し、だめなら `CommandError` を返す。失敗するなら、何も変える前に返す。
4. **性質テスト** — `crates/aoto-core/src/strategies.rs` の `edit()` に、通る値と通らない値の両方を作る行を足す
   (足さないと `edit_generates_every_command` が落ちる)。不変条件があれば `assert_consistent` に足す。
5. **音** — 音に関わるなら `crates/aoto-engine/src/lib.rs` で使う。`render` の中で確保・ロック・I/O をしない。
   効果を確かめるテストを `crates/aoto-engine/tests/render.rs` に、指紋を取るプロジェクトを
   `crates/aoto-harness/tests/golden_audio.rs` の `cases()` に足し、`scripts/update-golden.sh` を実行する。
6. **型** — `scripts/gen-types.sh` を実行し、`apps/desktop/src/bindings/` の差分をコミットする。
7. **画面** — `apps/desktop` に操作を足す。フロントエンドは `dispatch` に `Command` を渡すだけ。
8. **確かめる** — `scripts/check.sh`。CLI には何もしなくても現れている:

   ```sh
   cargo run -p aoto-cli -- track-set-pan --help
   ```

## 音を確かめる

耳ではなく数値で確かめる。

```sh
aoto render out.wav --bars 4
```

```json
{
  "frames": 96000,
  "seconds": 2.0,
  "peak_db": -0.00002019107875887899,
  "rms_db": -8.475428565457712,
  "samples_over_0db": 0
}
```

- `peak_db` が 0 を超えていれば割れている (`samples_over_0db` がその数)。aoto では、割れること自体は不具合ではない。
  意図どおりかを見る。
- 変更の前後で同じプロジェクトを書き出し、JSON を PR の「検証」に貼る。
- `aoto --live clip-launch` などは実際にスピーカーから音が出る。確認には `render` を使う。

### 音の指紋

`crates/aoto-harness/tests/golden_audio.rs` は、決まったプロジェクトを書き出し、ブロックごとの
ピーク / RMS / 平均 / 隣り合うサンプルの差の RMS を、コミット済みの `tests/golden/*.txt` と比べる。
音が少しでも変わるとテストが落ち、どのプロジェクトの何秒めがどう変わったかが出る。

- 変えるつもりがなかった → いまの変更が音を変えている。直す。
- 意図して変えた、または指紋を取るプロジェクトを足した → 指紋を書き直してコミットする:

  ```sh
  scripts/update-golden.sh
  ```

  指紋の差分は PR に現れるので、音が変わったことがレビューで見える。

## 画面を確かめる

アプリを起動しなくても、画面は画像で見られる。レビューでは差分より先に画像を見る。

```sh
scripts/check.sh visual        # 画像を作り、検査する。画像は apps/desktop/visual/out/<窓の大きさ>/<状態>.png
```

`apps/desktop/visual/` が、本物の画面のコードをブラウザ (Playwright の Chromium、画面なし) で動かす。
Tauri との境界 (`src/api.ts`) だけを偽物 (`visual/fakeApi.ts`) に差し替えてあり、偽物は**台本**どおりに答える。
台本 (`visual/scripts/*.ts`) は「この `Command` を送るとプロジェクトがこうなる」の並びで、Rust のモデルが作る
(`crates/aoto-harness/tests/gui_scripts.rs`)。TypeScript でモデルを作り直してはいない。

| 見るもの | 場所 |
| --- | --- |
| 撮る状態の一覧 (デモ、ピアノロール、再生中、未保存、エラー、あふれ、長い名前、空) | `apps/desktop/visual/shots.ts` |
| 手元で撮った画像 | `apps/desktop/visual/out/` |
| 基準の画像 (CI の環境で撮ったもの) | `apps/desktop/visual/baseline/` |
| CI が撮った画像と、基準との差 (expected / actual / diff) | CI の frontend ジョブの artifact `visual` (`out/`、`report/index.html`) |
| 画面の部品・アクセシブルな名前・送る `Command` の表 | [feature-map.md](feature-map.md) (生成物) |

- **画像の比較は CI だけ。** 文字の描き方が OS で違うので、基準の画像は CI のコンテナ
  (`mcr.microsoft.com/playwright`、版は `@playwright/test` と同じ) で撮ったものだけをコミットする。
  macOS では画像を作るだけで比べない (その旨が出る)。機能地図とデザインの決まりは、どの OS でも検査する。
- **意図して見た目や部品を変えたら** `scripts/update-visual.sh`。台本と機能地図を作り直す。
  基準の画像は、push して CI が撮ったあとに `scripts/update-visual.sh --from-ci` で置き換え、画像を見てからコミットする
  (Linux のコンテナの中なら、最初の 1 回で画像も更新される)。画像の差分は PR に現れる。
- **状態を足す**: `gui_scripts.rs` の `scripts()` に台本を、`visual/shots.ts` に撮る状態を足し、`scripts/update-visual.sh`。
- **部品を足した**: `scripts/update-visual.sh` が機能地図を作り直す。ボタン・選択・スライダー以外の操作 (ドラッグ、キー) は
  `visual/featureMap.spec.ts` の `gesturesOf` / `otherRows` に足す (足さないと、その `Command` が地図に無いと言って落ちる)。
- 待つときは画面の状態を待つ (`expect(...).toHaveText` など)。時間で待たない。

## AI エージェントに頼むとき

- エージェントは CLAUDE.md (`AGENTS.md` も同じファイル) を読む。そこにあるのは、機械で検査できない決まりと、検査の入口だけ。
- 終わりの条件を「`scripts/check.sh` が通ること」にする。
- Claude Code では `.claude/settings.json` が効く: よく使うコマンドは確認なしで動き、`main` への push と強制 push は拒否され、
  Rust のファイルは編集のたびに整形される (`.claude/hooks/format.sh`)。
- 音を鳴らすコマンド (`aoto --live ...`) は許可の一覧に入れていない。実行する前に確認が入る。
