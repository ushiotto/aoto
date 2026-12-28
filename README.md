# aoto

エレクトロニック向けの DAW。macOS 専用。歪んだ音・割れた音を作ることを止めない (0 dB を超えても勝手に抑えない)。

GUI (Tauri 2 + React) と CLI (`aoto`) があり、**GUI でできる操作はすべて CLI でもできる**。
どちらも同じ依頼を同じ入口 (`aoto_app::App::execute`。プロジェクトの中身は、その中の `Session::dispatch(Command)`) に渡すだけなので、人が画面で触っても、
スクリプトや AI エージェントがコマンドで触っても、同じ結果になる。

## いまできること

開発初期 (0.1.0)。配布物はまだなく、ソースからビルドして使う。

- セッションビュー: トラック × シーンの格子にクリップを置き、クリップ単位・シーン単位で再生する
- ピアノロール: ノートの追加・移動・長さ・強さ
- オーディオクリップ: 音声ファイルの区間を、高さ・ループ・フェードつきでスロットに置いて鳴らす (いまは CLI から。画面はこれから)
- 内蔵音源: ノコギリ波シンセ、キック、ハイハット
- 音作り: 歪み (フォルド / ハードクリップ)、ビットクラッシャー、フィルター (LP / HP / BP、レゾナンス)、ゲイン (+24 dB まで)、EQ、サチュレーター、
  ディレイ (テンポ同期、左右の行き来)、リバーブ、コーラス、コンプレッサー (サイドチェイン)、リミッター。マスターにも挿せる
- ノートのデバイス: スケール、コード、アルペジエーター (クリップにも、弾いた鍵にも効く)
- Undo / Redo、プロジェクトファイル (`.aoto`) の保存と読み込み (Undo 履歴ごと)
- CLI から起動中のアプリを操作する (`aoto --live ...`)。画面と音にそのまま反映される
- WAV への書き出しと、音量の要約 (ピーク・RMS・0 dB 超えサンプル数) の JSON 出力

## ビルド

必要なもの: macOS、[rustup](https://rustup.rs) (コンパイラの版は `rust-toolchain.toml` が決め、自動で入る)、Node.js 24。

```sh
git clone https://github.com/ushiotto/aoto.git
cd aoto
git config core.hooksPath .githooks   # main への直接 push と、整形漏れのコミットを手元で止める
(cd apps/desktop && npm ci)
```

## 使ってみる

### GUI

```sh
cd apps/desktop && npm run tauri dev
```

デモのプロジェクトが開いた状態で起動する。

### CLI

CLI はプロジェクトファイルを直接編集する (既定は `./project.aoto`。なければ空のプロジェクトから始まる)。出力は常に JSON。

```sh
cargo install --path crates/aoto-cli    # `aoto` が入る。入れずに試すなら cargo run -p aoto-cli -- <コマンド>

aoto track-add Bass
aoto scene-add Drop
aoto clip-set 1 1 Riff                  # トラック 1 / シーン 1 にクリップを置く (番号はすべて 1 始まり)
aoto note-add 1 1 41 0 2                # 高さ 41 (F1) を先頭から 2 拍
aoto device-set-param 1 2 drive_db 24   # 歪ませる (トラック 1 の 2 番めのデバイス = 歪み。一覧は aoto device-set-param --help)
aoto render out.wav --bars 1 --clip 1 1 # クリップを鳴らして書き出し、音量の要約を返す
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

失敗したコマンドは何も変えず、エラーを JSON で標準エラーに出して終了コード 1 で終わる
(終了コードの一覧は `aoto --help`)。

```sh
$ aoto track-remove 9
{"error":"track 9 does not exist"}
```

`--live` を付けると、ファイルではなく起動中のアプリに対して実行する。画面が動き、スピーカーから音が出る。

```sh
aoto --live scene-launch 3
aoto --live save song.aoto
```

`show` とコマンドの結果には、いまの文書の名前 (`document`) と `revision` が入っている。
見たものを次のコマンドに添えると、そのあいだに誰かが変えていたら、何も変えずに失敗する
(`--live` では、アプリが別のプロジェクトに替わっていたときも)。

```sh
aoto --live show                        # … "revision": 12, "document": "9f3c2a1b00e4d571.2", "sequence": 41
aoto --live --expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 track-remove 2
```

`--live` のコマンドは、アプリと版 (IPC protocol) が合っているときだけ実行される。実行されうるのは、最初に送った 1 通だけ。
応答を受け取る前に接続が切れたら、CLI は同じ依頼に「送り直し」の印を付けて 1 度だけ尋ね直す (アプリは、印の付いた依頼を実行しない)。
それでも結果が分からなければ (アプリが起動し直した、つなぎ直せない、など)、当てずっぽうで決めずに、そう言って終わる。

```sh
$ aoto --live track-add Sub; echo $?
{"error":"the request was sent, but whether it was carried out is unknown: … Look at the current state (`aoto --live show`) before repeating it","kind":"outcome_unknown"}
3
```

| 終了コード | 意味 |
| --- | --- |
| 0 | 通った。結果の JSON が標準出力に出る |
| 1 | 通らなかった。何も変わっていない |
| 2 | コマンドラインの書き方が違う。何も実行していない |
| 3 | (`--live`) 結果が分からない (`"kind":"outcome_unknown"`)。実行されたかもしれない。もう 1 度は実行していない。`aoto --live show` で確かめる |
| 4 | (`--live`) もう実行してある (`"kind":"already_done"`)。今回は何も実行していない。標準エラーに `succeeded` と、通っていれば `document`・`revision`・`sequence` |

プロジェクトファイルの `document` が表すのは、ファイルの場所だけ (その場所のファイルが別のプロジェクトに置き換えられたことは分からない)。

コマンドの一覧は `aoto --help`、引数は `aoto <コマンド> --help`。

## しくみ

```
apps/desktop (React)  ──┐
                        ├─▶ Request ─▶ App::execute ─▶ Session::dispatch(Command) ─▶ Project ─▶ Engine::render ─▶ 音
aoto (CLI)  ────────────┘
```

| 場所 | 役割 |
| --- | --- |
| `crates/aoto-core` | プロジェクトの状態、`Command`、Undo/Redo。I/O も UI も持たない |
| `crates/aoto-engine` | 音声エンジン。プロジェクトから前もって作った計画 (`RenderPlan`) を、`Engine::render` が音にする |
| `crates/aoto-file` | プロジェクトファイル (`.aoto`) の読み書き |
| `crates/aoto-ipc` | 起動中のアプリと CLI をつなぐ Unix ソケット、依頼の型 (`Request`) |
| `crates/aoto-app` | 開いている文書と、状態を変える唯一の入口 (`App::execute`) |
| `crates/aoto-cli` | `aoto` コマンド |
| `apps/desktop` | GUI (React)。`src-tauri` が Tauri 側 |
| `crates/aoto-harness` | リポジトリ全体の決まりを検査するテスト (層の依存関係、音の回帰) |

くわしくは [docs/architecture.md](docs/architecture.md)。

## 開発に参加する

```sh
scripts/check.sh    # 変更後に通すもの全部。CI も同じスクリプトを呼ぶ
```

- `main` へは直接 push しない。ブランチを切り、プルリクエストで CI (`ci-ok`) を通す。
- PR の本文には「検証」(実行したコマンドと結果) を必ず書く。
- 決まりごとは、できるかぎり文章ではなく型・lint・テストにしてある。何がどこで検査されるかは
  [docs/development.md](docs/development.md) にまとめてある。

### AI エージェントと開発する

このリポジトリは、AI エージェント (Claude Code、Codex など) が書いたコードがそのまま正しくなるように作ってある。

- エージェントは [CLAUDE.md](CLAUDE.md) を最初に読む (`AGENTS.md` は同じファイルを指す)。
- 守るべきことの大半は `scripts/check.sh` が検査する。エージェントには「`scripts/check.sh` が通るまで直す」と頼めばよい。
  失敗したときのメッセージには、どう直すかが書いてある。
- `.claude/settings.json` に、よく使うコマンドの許可、`main` への push と強制 push の禁止、編集後の自動整形が入っている。
- 音は耳ではなく数値で確かめる: `aoto render out.wav --scene 1` の JSON と、音の指紋のテスト。
