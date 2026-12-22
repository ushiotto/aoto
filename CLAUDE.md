# aoto

エレクトロニック向けの DAW。macOS 専用。GUI (Tauri 2 + React + TypeScript) と CLI (`aoto`) があり、
**GUI でできる操作はすべて CLI でもできる**ことが必須条件。

## 構成

- `crates/aoto-core` — プロジェクト状態、`Command`、Undo/Redo。I/O も UI も持たない。
- `crates/aoto-cli` — `aoto` バイナリ。サブコマンドは `Command` を flatten したもの。出力は JSON。
- `apps/desktop` — React フロントエンド。`src-tauri` が Tauri 側。

## 守るルール

- 状態を変える経路は `Session::dispatch(Command)` だけ。GUI 専用の変更経路を作らない。
  新しい操作は必ず `Command` の variant として足す (CLI には自動で現れる)。
- `Command` を変えたら `apps/desktop/src/types.ts` も合わせる。
- 番号 (track / scene) はすべて 1 始まり。
- 失敗したコマンドは状態を一切変えない。新しい variant は `crates/aoto-core/tests/properties.rs`
  の `edit()` に足して、性質テストの対象にする。
- 0 dB を超える音を勝手に止めない (リミッターは任意)。
- `unsafe` 禁止、`unwrap` 禁止 (workspace lints)。

## 変更後に必ず通すもの

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd apps/desktop && npm run build && npm test)
```

アプリの起動は `cd apps/desktop && npm run tauri dev`。

## デザイン

Blueprint テーマ: グレー寄りの青みの白 (Frost)、濃紺の線、コバルト青、等幅フォント、角丸なし。
色は `apps/desktop/src/styles.css` の CSS 変数で管理する。
