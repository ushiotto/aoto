# aoto

エレクトロニック向けの DAW。macOS 専用。GUI (Tauri 2 + React + TypeScript) と CLI (`aoto`) があり、
**GUI でできる操作はすべて CLI でもできる**ことが必須条件。

## 構成

- `crates/aoto-core` — プロジェクト状態、`Command`、Undo/Redo。I/O も UI も持たない。
- `crates/aoto-engine` — 音声エンジン。`Engine::render` がプロジェクトから音を作る。内蔵音源 (ノコギリ波・キック・ハット)、歪み (フォルド・ハードクリップ・ビットクラッシャー)、フィルター。
  トラックごとの状態 (フィルターなど) は `MAX_TRACKS` ぶんを最初に確保する。
- `crates/aoto-file` — プロジェクトファイル (`.aoto` = `Session` の JSON、Undo 履歴つき) の読み書きと、
  アプリが開いている 1 つのプロジェクト (`Document`: ファイルの場所と未保存の有無)。
- `crates/aoto-ipc` — 起動中のアプリと CLI をつなぐ Unix ソケット (1 行 1 JSON)。
  コマンドのほかに、新規・開く・保存 (`aoto --live new / open / save`) もここを通る。
- `crates/aoto-cli` — `aoto` バイナリ。サブコマンドは `Command` を flatten したもの。出力は JSON。
- `apps/desktop` — React フロントエンド。`src-tauri` が Tauri 側。

## 守るルール

- 状態を変える経路は `Session::dispatch(Command)` だけ。GUI 専用の変更経路を作らない。
  新しい操作は必ず `Command` の variant として足す (CLI には自動で現れる)。
- `Command` や `Project` の型を変えたら `scripts/gen-types.sh` を実行し、生成された
  `apps/desktop/src/bindings/` をコミットする (CI が一致を検査する)。手で書き換えない。
- 番号 (track / scene) はすべて 1 始まり。
- 失敗したコマンドは状態を一切変えない。新しい variant は `crates/aoto-core/tests/properties.rs`
  の `edit()` に足して、性質テストの対象にする。
- 0 dB を超える音を勝手に止めない (リミッターは任意)。
- `Engine::render` は音声スレッドで動く。メモリ確保・ロック・I/O をしない (`tests/realtime.rs` が検査)。
  ブロックの切り方で出力が変わってはいけない。
- 音に関わる変更は `aoto render out.wav` で書き出し、返ってくる JSON (ピーク・RMS・0 dB 超えサンプル数) で確認する。
- `unsafe` 禁止、`unwrap` 禁止 (workspace lints)。

## ブランチ運用

`main` へ直接 push しない。ブランチを切り、プルリクエストで CI を通してからマージする。
クローン直後に `git config core.hooksPath .githooks` を実行すると、直接 push が手元で止まる
(GitHub の無料プランではプライベートリポジトリにブランチ保護を掛けられないため)。

## 変更後に必ず通すもの

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd apps/desktop && npm run build && npm test)
```

`aoto --live <コマンド>` は起動中のアプリに対して実行され、画面と音にそのまま反映される
(`--live` なしはプロジェクトファイルを編集)。`--live clip-launch` などは実際にスピーカーから音が出る。

アプリの起動は `cd apps/desktop && npm run tauri dev`。

## デザイン

Blueprint テーマ: グレー寄りの青みの白 (Frost)、濃紺の線、コバルト青、等幅フォント、角丸なし。
色は `apps/desktop/src/styles.css` の CSS 変数で管理する。
