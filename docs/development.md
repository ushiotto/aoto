# 開発の進め方

## 信頼のピラミッド

決まりごとは、守られる確かさの順に 4 段ある。**上の段で守れるものを、下の段に書かない。**

1. **API の形** — 間違った使い方が書けない。例: `App` の文書も `Session` のプロジェクトも読めるだけで、変えるには `App::execute` しかない。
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
scripts/check.sh lint          # 画面を書いているあいだ。整形・lint・型だけ (テストは動かない。frontend に含まれる)
scripts/check.sh map           # 画面の部品を足した・消した・名前や送るものを変えたとき、push の前に。機能地図だけ (1〜2 分)
scripts/check.sh fast -p aoto-engine chain::   # 書いているあいだ。最適化つきで速い。引数は cargo nextest run と同じ
```

`fast` は途中の確認用 (文書のテストは動かない)。PR の前には `scripts/check.sh` を通す。

始めにディスクの空きを見る (`scripts/check-disk.sh`)。15 GB に足りなければ、何を消せばよいかを言って止まる。`target/` は、
勝手には消さない。自分たちのクレートの古いビルドは `scripts/trim-target.py` で消せる (最後に取り込んだ `main` より前に作ったものだけ。
そのままでは、どれだけ空くかを言うだけで、`--remove` を付けると消す)。

macOS では、リンクの前のオブジェクトファイル (`*.rcgu.o`) を残さない (`Cargo.toml` の `split-debuginfo = "off"`)。残すと、cargo は
古いものを消さないので、`aoto-core` を 1 行変えるたびに 1 GB 増える。代わりに、バックトレースの途中の行が出ない (パニックの場所は出る)。
見たいときは: `CARGO_PROFILE_FAST_SPLIT_DEBUGINFO=packed RUST_BACKTRACE=1 scripts/check.sh fast -p aoto-core <テスト>`
(`fast` でないビルドは `CARGO_PROFILE_DEV_SPLIT_DEBUGINFO`)。この決まりより前のビルドが残したものは、ビルドしていないときに 1 度消してよい:
`find target/*/build -name '*.rcgu.o' -delete`。

CI (`.github/workflows/ci.yml`) は同じスクリプトをジョブごとに呼ぶだけなので、手元で通れば CI も通る。
コンパイラの版も `rust-toolchain.toml` で同じにしてある。検査を足すときは `scripts/check.sh` に足す。

| 名前 | 中身 |
| --- | --- |
| `ci` | CI の定義 (`.github/workflows/ci.yml`) と、その判定のスクリプト (`scripts/ci-*`) のテスト。ネットワークは使わない |
| `fmt` | `cargo fmt --all --check` |
| `clippy` | clippy (`-D warnings`)。何を止めるかは `Cargo.toml` の `[workspace.lints]` と `clippy.toml` |
| `test` | Rust のテスト全部 (アプリ本体以外)。性質テスト、層の検査、音の指紋、文書のテスト (`compile_fail`) を含む。`cargo-nextest` があれば使う (なければ `cargo test`。動くテストは同じ)。`test:2/4` は、4 組に分けた 2 組めだけ |
| `types` | `scripts/gen-types.sh` の結果が、コミット済みの `apps/desktop/src/bindings/` と一致するか |
| `deny` | `cargo deny check` (ライセンス・脆弱性・禁止クレート。設定は `deny.toml`)。`cargo install --locked cargo-deny` が必要 |
| `frontend` | `apps/desktop` の検査 (`npm run check` があればそれ、なければビルドとテスト) |
| `lint` | `frontend` のはじめの部分だけ: Prettier、oxlint、stylelint、`tsc`。テストは動かさないので、書いているあいだに使う |
| `visual` | 画面のスクリーンショット・機能地図・デザインの決まり (`apps/desktop/visual`)。画像を基準と比べるのは Linux (CI) だけ |
| `map` | `visual` のうち、機能地図だけ。画面の部品を足した・消した・名前や送るものを変えたら、push の前に (落ちたら `scripts/update-visual.sh`) |
| `desktop` | アプリ本体 (`aoto-desktop`) の clippy とテスト (依頼の処理がドキュメントと音声スレッドに届くこと)。音のフォルダのテストのうち、macOS のボリュームでしか起きないもの。macOS のみ |
| `bench` | 性能の計測が動くこと (`scripts/bench.sh --smoke`)。時間は検査しない |

### テストを組に分けて動かす (CI)

CI の `test` は、Rust のテストを組に分けて、別々のマシンで並べて動かす (`scripts/check.sh test:1/4` など)。

- 確保を見張る単体テスト (`crates/*/src`) は、`no_alloc` という名前のモジュールに置く (`mod no_alloc;` の 1 行)。名前で選ぶので、
  一覧は変えない。ほかの場所に書くと、`check.sh ci` が、書き方を言って落ちる。
- 1 組めは、確保を見張るテスト (`.config/nextest.toml` の `profile.watch`) と文書のテスト。最適化は使わない `Box` の確保を
  消すので (#247)、どの動かし方でも最適化しない。スタックの大きさを決めて動かすテスト (名前が `_in_a_small_stack` で終わる) も、
  最適化すると、あふれるのが見えなくなるので、ここに入る。残りの組が、ほかの全部を、音の計算をするクレートだけ
  最適化して (`Cargo.toml` の `profile.shard`) 動かす。
- 残りは、テストのファイル (`crates/*/tests/<名前>`) ごとに分け、組は**自分のものだけをビルドする**。同じ名前のファイルは、クレートが
  違っても同じ組に入る (`cargo --test 名前` がまとめてビルドする)。`src/` の中のテストは、全部で 1 つ。前に測った重さ
  (`scripts/ci-seconds.json`。テストの秒と、ビルドの秒) がそろうように `scripts/ci-tests.py split` が計算するので、どのファイルを
  どの組に、という一覧は書かない。載っていないファイルは中央値とみなす。同じ commit なら、いつも同じ分け方になる。組の数は
  `ci.yml` の `test` の `matrix` だけが決める。組の時間が大きくずれてきたら `scripts/ci-tests.py renew` でテストの秒を書き直す
  (`main` で最後に通った CI のものになる)。古くても、遅くなるだけで、漏れはしない。
- **1 つのテストは、CI で 240 秒まで** (`scripts/ci-tests.py` の `LIMIT`)。1 つは分けて動かせないので、超えると CI の全部が待つ。
  超えたら組が落ちて、名前と直し方を言う。調べることや、ランダムなテストの数の合計は減らさない。
  画面のテストは、同じわけで **1 つのファイルが 180 秒まで** (`apps/desktop/lint/slowFiles.ts`)。`src/logic/` と `lint/` のテストは
  画面 (jsdom) なしで動く。
- **漏れは `test-complete` が見つける** (`scripts/ci-tests.py`)。組ごとに、実際に動いたテストを書き留め、
  合わせたものが、全部をビルドする 1 組めの `cargo nextest list` と同じでなければ落ちる (足りなくても、2 度動いても)。`ci-ok` は `test` と `test-complete` の両方を見る。
- 途中で落ちても最後まで動かすので、1 度の実行で、落ちるテストがすべて見える。やり直し (retry) はしない。
- nextest は、テストを 1 つずつ別のプロセスで動かす。時間を見るテストは、ほかのテストと重ねない
  (`.config/nextest.toml`。載せ忘れると `check.sh ci` が落ちる)。
- Rust のキャッシュを保存するのは `main` だけ。PR のものは、その PR でしか使えないのに、上限 (10 GB) を使って
  `main` のキャッシュを追い出す。

### テストのフォルダと音声ファイル

- フォルダは `aoto_cases::Folder` で作る (ファイル 1 つだけなら `Folder::new(名前).holding("song.aoto")`)。名前は毎回違い、テストが
  途中で落ちても消える。`std::env::temp_dir` は clippy が止める。
- 落ちたテストが何を書いたかを見るときは `AOTO_KEEP_FOLDERS=1` を付ける。一時フォルダの `aoto-<名前>-…` に残るので、見たら消す。
- 音声ファイルの中身は `aoto_cases::wav`、ディスクの身代わりは `aoto_props::Over` で作る。

### ランダムなテストの数

ランダムなテスト (`proptest`) を何通り回すかは、`aoto_cases::usual(普段の数)` だけが決める。`with_cases(96)` や `cases: 96` と
直に書いたり、設定のない `proptest!` を書いたりすると、`check.sh ci` が落ちる。

- 普段は、書いた数のまま。`AOTO_CASES_TIMES=50` を付けると、どのテストも 50 倍になる (`AOTO_CASES_TIMES=50 scripts/check.sh fast -p
  aoto-harness knob_writing`)。めったに起きない例を探すときと、ランダムなテストを足した・直したときに使う。
- まれな例が見つかったら、出てきた `cc …` の行を `proptest-regressions` のファイルに足し、直しと一緒に、それだけの PR にする。
  次からは、普段の CI が必ずその例を試す。
- 例が見たい場面に何度当たったかは、`aoto_cases::met([(場面, 回数, 下限)])` で確かめる (`TestRunner::new` のあとで、自分で比べると
  `check.sh ci` が落ちる)。「性質は、どの例でも成り立った」と言って落ちたら、壊れたのではなく、当たりが足りない。下限を下げる前に、
  作る例を、その場面に当たりやすくする。
- 種は、テストのファイルの場所で探される。`proptest!` を別のファイルへ動かしたら、種も一緒に `git mv` する
  (忘れると `aoto-harness/tests/stored_failures.rs` が落ちる)。

### 夜の実行 (ランダムなテストだけ)

毎晩、`main` のランダムなテストだけを、1 つにつき 5 分まで、普段の何十倍もの数で回す (`.github/workflows/nightly.yml`、
`scripts/nightly.py`)。めったに起きない例を、関係のない PR ではなく、ここで見つける。`ci-ok` にもマージにも関わらない。

- 落ちる例を見つけたら、issue「Nightly random tests」に、テストの名前・`cc …` の行・縮めた例を書く。同じ例なら `cc …` を足すだけで、
  新しいものだけを知らせる。直し方は、上の「まれな例が見つかったら」。
- どれがランダムなテストかの一覧は、書かない。`usual` が呼ばれたことを書き残すので、足したテストは、その夜から入る。
- 数は 1、4、16…倍と増やし、時間で切った回は数えない。テストごとに「普段の何倍の数を見た」と言う (実行の Summary)。
- 赤いのは、落ちる例を見つけたとき (issue に書いてから赤くなる) と、ビルドできない・結果の足りないテストがあるなど、動かせなかったとき。
  緑なら、どのテストも動いて、何も見つからなかった。
- 手元で: `scripts/nightly.py plan plan.json --package aoto-core --minutes 1` のあと `scripts/nightly.py run plan.json 1 result-1.json`。
  GitHub で: `gh workflow run nightly.yml --ref <ブランチ> -f minutes=1`。

### Apple シリコンの検査 (マージのあと)

GitHub の Apple シリコンの実行機が足りず、3 回に 1 回は、15 分待って取れないまま終わる (2026 年 12 月)。そこで、どこで何を確かめるかを分けている:

| いつ | どこで | 何を | 落ちたら |
| --- | --- | --- | --- |
| PR | Intel の macOS (`ci.yml` の `desktop`) | アプリ本体の clippy とテスト、音のビット、計測が動くこと | マージできない |
| マージのあと (`main`) | Apple シリコンの macOS (`desktop-arm64.yml`) | 同じ手順のすべてと、アプリ本体のコメントのリンク | 直るまで、次のマージができない |

- **引き換えに失うもの**: Apple シリコンでだけ壊れる変更は、マージのあとに見つかる。そのあいだ `main` は壊れている。
- **本当に落ちたら**、`scripts/merge-pr.sh` がマージを断り、落ちた実行を示す。直す PR は、いまの `main` を含めてから
  `gh workflow run desktop-arm64.yml --ref <ブランチ>` で先に確かめる。先頭の commit で通っていれば、マージできる。
  同じ中身 (tree) の結果は `main` でも使うので、マージすれば、ほかの PR もすぐ通る。
- **実行機が取れなかっただけなら**、マージのときにそう表示して、止めない。ただし、結果のない commit が 10 個続いたら断る。
  3 回に 1 回取れないとしても、10 回続けて取れないことはまずないので、届いたら、確かめられない状態が続いている。
  10 個までなら、壊れていても、二分探索の 4 回で、どの commit かが分かる。
- **取り直す**: `scripts/ci-arm64.py rerun` (番号を渡せば、`ci.yml` の実行も)。実行機が取れなかったジョブだけを、5 分ずつ空けて 5 回まで
  走らせ直す。本当に落ちたものと、人が止めたものは、走らせ直さない。`main` が先へ進んでいたら、古い commit のものも走らせ直さない
  (待っている新しい commit の検査が、取り消されてしまう)。そのときは、失敗ではなく、新しいほうが代わりに確かめると言って終わる。
- Intel は `macos-15-intel` を使う。2026-12-28 に数時間おきに試して、7 本すべてが最後まで動いた (キャッシュがあれば 12〜16 分)。
  `macos-26-intel` は 9 本中 3 本で、検査の途中に実行機との通信が切れ、気づくまでに 50 分ほどかかった (原因は分かっていない)。
- Intel の音のビットは `migrated/bits.txt` に別の行で持つ。値は、いまはすべて Apple シリコンと同じ。
- **Apple シリコンに戻すとき** (実行機が足りるようになったら): `ci.yml` の `desktop` の `runs-on` を `macos-latest` にする (1 行)。
  マージのあとの検査は、残しても害はない。

### main で macOS のジョブを省くとき

ここの `desktop` は、`ci.yml` の Intel のもの。Apple シリコンの検査は PR で動かないので、`main` で省かない。


PR を squash マージした commit の中身 (git の tree) は、PR の `desktop` が検査したものと同じになる。
そこで `main` への push では、`desktop-proof` ジョブ (`scripts/ci-desktop-proof.sh`) が
「同じ tree の `desktop` がもう成功している」と確かめられたときだけ、`desktop` を省く。
確かめられないとき (直接の push、API の失敗、成功以外の結果、fork の実行) は実行する。PR では必ず実行する。

- 証拠と、根拠にした commit・実行・ジョブの番号は、`desktop-proof` と `ci-ok` のログに出る。
- ブランチが使えるのは `main` が保存したキャッシュだけなので、`main` で最後に `desktop` が通ったときから
  依存かツールの版 (`Cargo.lock`・`Cargo.toml`・`rust-toolchain.toml`・`ci.yml`) が変わったか、
  7 日が過ぎたか、キャッシュが消えていたら、証拠があっても実行する。
- **`main` で全部を実行させる**: `gh workflow run ci.yml --ref main` (手動の実行では省かない。実行中の `main` の CI は打ち切られる)。
- 過去の commit で判定を試す方法は、`scripts/ci-desktop-proof.sh` の先頭にある。

フック (`git config core.hooksPath .githooks` で有効になる):

- `pre-commit` — 整形だけ (Rust は全体、フロントエンドはコミットするファイルだけ。1 秒ほど)。
- `pre-push` — `main` への直接 push を止める。それ以外のブランチでは `scripts/check.sh fmt clippy desktop-types`。
  `desktop-types` は、Rust を変えたブランチでだけ、アプリ本体がテストまで clippy を通るかを見る (`clippy` はアプリ本体を見ない。2 回めからは 3 秒ほど、はじめは 1 分半ほど)。

## 決まりごとと、それを守らせているもの

| 決まり | 守らせているもの | 段 |
| --- | --- | --- |
| 状態を変える経路は `aoto_app::App::execute(Request)` だけ | `App` の `Document` は `&` でしか見えず、変える関数は `aoto-app` の中からしか呼べない (`aoto-app/src/lib.rs` の `compile_fail`)。`aoto-cli` と `aoto-desktop` は `aoto-file` に依存できない (`layering.rs`) | 1 / 3 |
| プロジェクトと再生を変える経路は、その中の `Session::dispatch(Command)` だけ | `Session` のプロジェクトは非公開で、読み取りの `project()` しかない | 1 |
| `Request` の variant はすべて、分類され、実行され、CLI での書き方を持つ | `Request::class`・`App::execute`・`aoto-cli/src/parity/words.rs` の `arguments` の `match` に「それ以外」の腕がない | 2 |
| 失敗した依頼は何も変えない (プロジェクト、再生、未保存の印、ファイルの場所、世代、revision、ディスクのファイル。増えてよいのは、排他した場所の lock ファイルだけ)。成功した依頼は、分類が許すものだけを変える | `aoto-app/tests/execute.rs` の `a_failed_request_changes_nothing_and_a_successful_one_only_what_its_class_may` (読めないファイル・書けない場所・書きかけの名前にもとからあるファイルを含む)、ファイルモードは `on_a_file_a_failed_request_changes_nothing_and_an_edit_writes_only_that_file` | 3 |
| 保存は、書きかけを置く名前にもとからあるファイルに触らない | `aoto-file` の `writing_never_touches_a_file_that_already_has_the_temporary_name`、`aoto-app/tests/execute.rs` の `a_failed_save_as_never_writes_through_a_file_that_has_the_temporary_name` | 3 |
| 音を鳴らす側に渡るのは、鳴らすものが変わりうる依頼が通ったときに、ちょうど 1 度。渡すかどうかは variant ごとに選ぶ | `aoto-app` の `reaches_the_sound` (「それ以外」の腕がない `match`)、`aoto-app/tests/execute.rs` の `the_sound_hears_every_successful_change_exactly_once_and_nothing_else` | 2 |
| 音声スレッドには、鳴らすものが変わりうる依頼のたびに、変わったあとの文書がちょうど 1 度渡る | 同上、`apps/desktop/src-tauri/src/tests.rs` | 3 |
| `Request` の variant はすべて性質テストの対象 | `aoto-ipc/tests/strategies.rs` の `the_strategies_generate_every_request_in_every_class` | 3 |
| どの依頼も CLI から実行できる: CLI が読むと元の依頼に戻り、`--live` は `App::execute` と同じ結果、ファイルモードは `--live` と同じ結果 (再生と文書の操作は、何も変えずに断る) | `aoto-cli/src/parity/sweep.rs` の `every_variant_runs_at_least_once_from_the_cli_with_the_same_bytes_on_disk` (どの variant も 1 度は通る決まった表) と `every_request_runs_from_the_cli_like_the_executor_and_file_mode_agrees_with_the_running_app` (ランダムな並び)。どちらも、依頼 1 つごとにディスクの中身をバイトで比べる | 3 |
| `Command` と `Request` はすべて、画面から実行できるか `src/cliOnly.ts` に理由つきで載っている | `apps/desktop/src/test/parity.test.ts` | 3 |
| 新しい操作は CLI にも現れる | CLI のサブコマンドは `Command` を flatten したもの | 1 |
| `unsafe` 禁止 | `unsafe_code = "forbid"` | 2 |
| `unwrap` / `expect` / `panic!` / 添字アクセス / `todo!` / `dbg!` / `println!` 禁止 (テストは除く) | `[workspace.lints.clippy]` | 2 |
| lint の例外には理由を書く | `allow_attributes` と `allow_attributes_without_reason` (`#[expect(..., reason = "...")]` だけが通る) | 2 |
| `aoto-core` と `aoto-engine` は I/O・スレッド・ロック・時計・環境変数に触れない | 各クレートの `clippy.toml` | 2 |
| クレートの層 (何が何に依存してよいか) | `aoto-harness/tests/layering.rs` | 3 |
| 下の層のテストが上の層を使わない (クレートをまたぐテストは `aoto-harness`) | `layering.rs` の `tests_do_not_reach_up_the_layers` | 3 |
| コマンドで作れる状態は、保存して開き直せて、鳴らせる | `aoto-harness/tests/commands_to_file.rs` | 3 |
| 音声のファイルを消すかどうかを決めるのは `aoto-file/src/removal.rs` だけ | `Files::unlink` は `removal::Permit` がないと呼べず、作れるのは `removal.rs` だけ (型)。`std::fs::remove_file` などで直に消すと、`layering.rs` の `only_the_removal_module_takes_names_off_the_disk` が落ちる | 1 / 3 |
| ファイルの名前を付け替えるのは `aoto-file/src/moves.rs` だけ | 正式な名前を付けられるのは、書き出し終えた書きかけ (`temporary::Sealed`) だけ (型)。`std::fs::rename` や `Files::rename` を直に呼ぶと、`layering.rs` の `only_the_moves_module_renames_files` が落ちる | 1 / 3 |
| アプリの錠の中で利用者のディスクに触る依頼は、理由のあるものだけ (答えないドライブでは、そこでアプリ全体が止まる) | `aoto-app/tests/assets/touches.rs` (依頼を足すと、表がコンパイルできない。理由だけが残った例外も落ちる)。パスを直に開く・見ると、`layering.rs` の `paths_are_looked_at_through_the_disk_that_a_test_can_replace` が落ちる | 1 / 3 |
| 何をどの順にしても (取り込む・編集・保存・空きがない・落ちる・取り戻す・終える・片付ける。1 つか 2 つのアプリで)、使われている音声は、フォルダか隔離にある | `aoto-app/tests/assets/reachable.rs` | 3 |
| プリセットを当てるのは編集 1 つで、断れば何も変わらず、当てたチェーンは元と 1 ビットも違わない音を出す。消す・名前を変える・置き換えるのは、並べたときのしるしのものだけ (替わっていれば断る)。読めないプリセットには触らない。テストは利用者の本物のライブラリに触らない (`App::with_library` を呼ばなければ断る) | `aoto-app/tests/presets.rs`、`aoto-harness/tests/presets.rs`、`aoto-file/tests/durable/library.rs` | 3 |
| 画面からの依頼は、アプリのメインスレッドでも、コアの数しかないスレッドでも、答えを待たない | `aoto-harness/tests/layering.rs` の `no_request_of_the_window_waits_on_the_main_thread`、`apps/desktop/src-tauri/src/answers_tests.rs` | 3 |
| 書き出す先・別の場所への保存先は、アプリの錠の外で、頼まれてすぐに見る。見たあとで置かれたファイルは、置き換えない | `aoto-app/tests/assets/ahead.rs`・`touches.rs`・`opens.rs`、`aoto-harness/tests/hung_open.rs` | 3 |
| 開く・取り戻すファイルは、アプリの錠の外で読む。読んでいるあいだに編集・保存・取り替えがあれば、替えない | `aoto-app/tests/assets/ahead.rs`・`touches.rs`、`aoto-harness/tests/hung_open.rs`、`apps/desktop/src-tauri/src/reopening_tests.rs` の `work_that_began_while_the_file_was_being_read_is_kept` | 3 |
| 利用者の音のフォルダは、読むだけ。頼まれないかぎり調べず、調べる仕事が答えないディスクで止まっても、ほかのことは進む。テストは、利用者の本物の音のフォルダ・設定・索引に触らない (`App::with_sounds` を呼ばなければ断る) | `aoto-harness/tests/layering.rs` の `the_folders_of_the_user_are_reached_only_through_a_reader`、`aoto-file/tests/durable/sounds.rs`・`sounds_safety.rs`・`sounds_outlines.rs`、`aoto-app/tests/sounds/`、`aoto-harness/tests/hung_scan.rs`・`hung_read.rs` | 3 |
| 一覧の言う「当たらない理由」は、本当に当てたときの断りと同じ。画面は、それをそのまま出す | `aoto-app/tests/presets.rs` の `the_list_says_where_a_preset_does_not_fit_with_the_words_of_the_load`、`src/logic/presetRows.test.ts` | 3 |
| どのクレートもワークスペースの lint を使う | `layering.rs` の `every_crate_inherits_the_workspace_lints` | 3 |
| `Command` の variant はすべて性質テストの対象。生成器の分け方 (`edit()` / `runtime()`) は `Command::class` と同じ | `aoto-core/tests/properties.rs` の `the_strategies_generate_every_command_in_its_own_class` | 3 |
| `Command` の variant はすべて、編集か再生かに決まっている | `commands!` の組が、性質 (`edit`・`runtime`・`history`) を持つ。性質のない組は書けず、行き先 (`Command::route`) はそこから作る | 2 |
| 再生の状態を変える経路も `Session::dispatch` だけ | `Session` の再生の状態は非公開で、読み取りの `runtime()` しかない (`aoto-core/src/runtime.rs` の `compile_fail`) | 1 |
| 起動・停止は、プロジェクト・Undo の履歴・プロジェクトの revision・保存される中身・`dirty` を変えない | `aoto-core/tests/runtime.rs` の `a_runtime_command_changes_nothing_but_the_runtime_and_an_edit_starts_nothing`、`aoto-harness/tests/playback_runtime.rs` の `playback_never_dirties_the_document_and_nothing_plays_after_open` | 3 |
| 編集・Undo・Redo で鳴り出さない。再生の状態は、プロジェクトにないクリップを指さない | 同上 (`assert_runtime_fits`) | 3 |
| 再生の状態はファイルに入らない。開いた直後も、そのあとの Undo / Redo でも鳴らない | `aoto-core/tests/runtime.rs` の `the_runtime_is_not_written_and_a_session_read_back_plays_nothing`、`aoto-harness/tests/playback_runtime.rs` の `play_edit_save_open_undo_is_silent` (監査 #15 の再現手順を音で確かめる) | 3 |
| プロジェクトファイルに対する起動・停止は、黙って成功させずに断る | `aoto-cli` の `playback_commands_are_refused_on_a_project_file_and_point_to_live_and_render` | 3 |
| 起動と停止は、境界のフレームちょうどで起き、クリップは頭から鳴る。ブロックをどう切っても、1 ビットも違わない | `aoto-engine/tests/launch.rs` の `a_launch_starts_on_the_first_boundary_at_or_after_the_request_for_every_partition` / `launches_do_not_depend_on_how_the_blocks_are_cut` | 3 |
| クリップは自分の時計で回る: トランスポートのループは、クリップの音を 1 ビットも変えない (クリップより短いループも、フレームに割り切れないテンポも) | 同 `a_transport_loop_never_changes_what_a_clip_plays`、`aoto-engine/tests/transport.rs` の `a_note_held_across_the_loop_end_goes_on_as_if_there_were_no_loop` | 3 |
| 止まっているときの起動は、すぐに鳴り、格子にも合う。前から起動してあったクリップの頭は動かない | 同 `a_launch_from_a_stopped_song_is_heard_at_once_and_lands_on_the_grid` / `launches_made_while_stopped_start_together_and_leave_older_clips_alone` | 3 |
| toggle をもう一度押しても、鳴っている別のクリップは止まらない。押したときと当てるときのあいだに境界が来ても、どちらかに決まる | 同 `a_withdrawn_launch_stops_only_if_it_already_sounds`、`aoto-core/tests/launch.rs` の `pressing_a_queued_toggle_clip_again_withdraws_only_that_launch` | 3 |
| 音声スレッドが受け取っていない起動を、鳴っていると見せない | `aoto-core/tests/launch.rs` の `slots_tell_queued_playing_and_stopping_apart` | 3 |
| 空のスロットを 1 度押すだけでは、クリップができない | `src/logic/keyless.ts` の `slot_click` に `clip_set` が無い (`src/test/operationPresses.ts` がすべてのボタンを押す)、`src/test/app.test.tsx` の連打のテスト | 3 |
| 消したトラックが持っていた音は、どの種類のデバイスの余韻も、次のコールバックからちょうど 0 (消して Undo した計画だけが届いても)。`DeviceKind::ALL` を回るので、足した種類も試される | `aoto-engine/tests/devices.rs` の `a_cut_track_is_silent_from_the_next_callback_whatever_devices_it_had` | 3 |
| 曲を鳴らす道は、起動したクリップと同じ 1 本。曲いっぱいの配置は、拍 0 で起動したクリップと 1 ビットも違わず、小節の頭の配置と空白は、小節ごとの起動と停止と同じ | `aoto-harness/tests/song.rs` の `one_placement_over_the_whole_song_is_a_clip_launched_at_its_head` / `placements_and_gaps_are_launches_and_stops_at_the_bars` | 3 |
| 分けただけの配置は、分ける前と 1 ビットも違わない (でたらめな分け方・ブロック・テンポ)。声が続くのは、分けたまま触っていないものどうしだけ | 同 `a_split_placement_sounds_as_before_the_split` (ほか 2 つ) / `only_the_untouched_parts_of_a_split_go_on` | 3 |
| 曲とスロットは、一緒には鳴らない。曲のある文書の `--scene` は、曲のないものと同じ音 | 同 `the_song_and_the_slots_never_sound_together` | 3 |
| 起動の世代と、曲に入った回数は、同じ数でも別のもの | `aoto_engine::launch::Entry` (型)、同 `a_launch_is_never_taken_for_the_placement_it_replaces` | 1 / 3 |
| 曲を鳴らしながら分ける・取り消す・左を消す・戻すは、鳴っているものを 1 ビットも変えない (あいだの計画が飛ばされても)。ノートの名前は文書が持つので、開き直しても、ハットの雑音まで同じ | `aoto-harness/tests/song/edits.rs` の `splitting_and_undoing_while_it_sounds_changes_nothing` / `the_right_part_goes_on_when_the_left_is_deleted_and_comes_back` / `the_names_of_a_split_are_kept_even_by_a_planner_that_never_saw_the_left`、`split_names.rs`、前の版のファイルは `aoto-file/tests/note_names.rs` | 3 |
| 曲のループの折り返しは、ループの頭への頭出しと同じ。曲の中の頭出しは、起動したクリップの頭出しと同じ | 同 `a_wrap_into_a_placement_is_a_seek_to_the_head_of_the_loop` / `a_seek_in_the_song_is_a_seek_beside_a_launched_clip` | 3 |
| 止めたトラックは、出力を開き直しても、曲に戻らない | 同 `a_stopped_track_stays_stopped_in_a_reopened_stream` | 3 |
| トラックの音の出所 (曲・起動・停止) は、どんな順に頼んでも、流れを開き直しても (toggle でなければ、報告が古くても)、小さな表のとおりに移る | `aoto-harness/tests/song/table.rs` | 3 |
| 曲から曲へ戻しても 1 ビットも変わらない。手で上書きした値は、配置をまたいで続き、曲へ戻すと終わる | `aoto-harness/tests/song/hands.rs` | 3 |
| 曲へ戻すと、つまみの動きは境界まで書かれ、配置には書かれない。録り終えても、トラックは曲のまま。モニターの `auto` は、配置が鳴るあいだ閉じ、すき間で開く | `aoto-harness/tests/knob_writing/cases.rs` の `the_return_to_the_song_ends_the_pass_and_a_placement_is_never_written`、`aoto-app/tests/recording.rs` の `a_finished_take_leaves_the_track_in_the_song`、`aoto-engine/tests/audio_clips.rs` の `auto_gives_way_to_a_placement_and_listens_in_the_gaps` | 3 |
| 配置の 2 つのフェードは、どう直しても配置の中に収まり、重ならない。ノートの配置には付かない。切った境のフェードは 0、残った端のものは残りに縮む | `aoto-core/tests/fades.rs` の `fades_always_fit_and_every_step_comes_back` (ランダムな編集) / `a_cut_edge_loses_its_fade_and_the_others_shrink_to_what_is_left`、読むときは `Placement` の検査と `aoto-file/tests/fades.rs` | 3 |
| フェードは、フェードのない音に、拍についてまっすぐな大きさを掛けたもの。くり返すクリップでも配置に 1 度だけで、ブロックの切り方によらない。付ける・直す・外す・境・折り返し・頭出しのどこにも、1 ms の交代より急な段差がない | `aoto-engine/tests/fades.rs` | 3 |
| 曲の境を越えても確保せず、仕事は配置の数によらない | `aoto-engine/src/song/no_alloc.rs`、`aoto-harness/tests/song.rs` の `the_work_of_a_block_does_not_grow_with_the_song` | 3 |
| 起動した長さの違うクリップは、1 万周してもずれない | 同 `clips_of_different_lengths_stay_in_phase_after_ten_thousand_loops` | 3 |
| 起動・停止の依頼は、あいだの計画が飛ばされても失われない。上限を超えたら、何も変えずに断る | `aoto-engine/tests/transport.rs` の `the_last_plan_alone_does_what_every_plan_in_between_would_have_done`、`aoto-core/tests/launch.rs`、`apps/desktop/src-tauri/src/audio_tests/launches.rs` の `too_many_launches_before_a_callback_are_refused_and_the_next_callback_makes_room` | 3 |
| 版 2 までのファイルの `playing` と、起動だけの履歴は、上げるときに消える | `aoto-file/tests/format.rs` の `a_version_2_file_loses_playing_and_the_history_entries_that_only_launched` ほか | 3 |
| 失敗したコマンドは状態を一切変えない | 同 `state_stays_consistent_and_failures_change_nothing` | 3 |
| Undo で前の状態に戻る / JSON を往復できる | 同 `undo_restores_every_previous_state` / `commands_and_sessions_survive_json` | 3 |
| 編集は、必ず取り消せる変更になる (`Command` の variant ごとに) | `Project::plan` の `match` に「それ以外」の腕がない (足した variant の変更を書くまでコンパイルできない。`_ =>` を書くと clippy が落ちる) | 2 |
| Undo を n 回、Redo を n 回で、どの段でも同じ状態 (プロジェクトの JSON が ID まで 1 バイトも違わない)。位置が同じなら中身も同じ | `aoto-core/tests/history.rs` の `undo_and_redo_walk_the_same_states_byte_for_byte` | 3 |
| バッチは、どこで失敗しても何も変えない (プロジェクト、再生、履歴、revision、未保存の印、ディスク)。通れば履歴 1 段・revision 1 つ・音声スレッドへ 1 度 | 同 `a_batch_with_a_failing_command_anywhere_changes_nothing`、`aoto-app/tests/execute.rs` の性質テスト | 3 |
| 同じ合言葉で続けた k 回の書き換えは、Undo 1 回でジェスチャーの前に戻る | `aoto-core/tests/history.rs` の `k_edits_in_one_gesture_are_one_undo_step_back_to_before_the_gesture` | 3 |
| ジェスチャーがまとめた段は、まとめる前の 2 つの編集と同じ働きをする: 依頼 1 つごとに、保存 → 開く → 端まで Undo → 端まで Redo が通り、通る状態は実行しながら書き留めたバイトと同じ (次に配る ID と再生の状態も) | 同 `after_every_request_the_saved_history_walks_exactly_the_states_that_were_recorded`、実際の CLI で `aoto-cli/tests/gesture.rs` | 3 |
| 同じ合言葉でも、別のパラメータ (Gain と Drive) は別の段 | 同 `different_parameters_under_one_key_are_separate_undo_steps` | 3 |
| プロジェクトの「同じ」は、小数のビットまで (-0.0 と 0.0 は別)。符号だけ食い違う履歴は開かない | `Project` などの `==` (`SameBits`)、同 `a_history_that_only_matches_the_project_up_to_the_sign_of_zero_is_refused` | 1 |
| 古い版の写しにだけある知らない項目を、上げる手順が黙って捨てない | `aoto-file` の `Step::check`、`tests/format.rs` の `a_field_that_version_3_does_not_have_is_refused_in_every_snapshot_before_it_can_be_dropped` | 3 |
| 履歴の大きさは編集の数で決まり (64 トラック × 4096 ノートでも 1 編集 256 バイト以下、ファイルは 512 バイト以下)、上限 (`HISTORY_BYTE_BUDGET`) を超えない | 同 `history_grows_with_the_edits_and_not_with_the_size_of_the_project` / `history_stays_under_the_byte_budget_by_dropping_the_oldest_entries` | 3 |
| まとめて実行した段は、コマンドの数によらず、前と後にあるものの数と中身より大きくならない。途中だけにあったものは残らない (実行の途中のメモリも) | `aoto-core/src/difference/tests.rs` の `a_step_is_the_difference_and_leads_to_the_same_states` / `what_came_whole_and_was_cut_down_is_not_kept` / `a_long_batch_is_joined_on_the_way`、`aoto-file/tests/steps.rs` | 3 |
| 段を違いに作り直しても、通る状態も ID も、1 つずつ実行したときと同じで、開くときの検査を通る。作り直しのどの腕も、試されている | 同 `every_arm_of_the_walk_is_taken_and_leads_to_the_same_states` (腕ごとに、通った回数の下限)。作り直せなかった段は `Session::unjoined_steps` が数え、テストは 0 を確かめる | 3 |
| `Change` の variant も、プロジェクトの項目も、足したら、違いの作り方を選ぶ | `difference.rs` の「それ以外」の腕がない `match` と、`..` のない分解 | 1 |
| 覚えたクリップの場所 (`Places`) は、クリップを動かす変更のあとで忘れる。古いままでも、別のクリップを返さない | `Change::moves_clips` (「それ以外」の腕がない `match`)、`aoto-core/src/history/tests.rs` の `remembered_places_are_forgotten_when_clips_move` / `a_stale_place_is_never_trusted` | 2・3 |
| 依頼のたびに保存して開き直しても (ファイルモードの CLI)、メモリの上で続けたのと同じセッションになる (ジェスチャーも) | 同 `a_session_saved_and_loaded_between_every_request_ends_up_the_same` | 3 |
| 未保存の印は、履歴の位置が保存したときと違うこと (revision からは決めない)。印がなければ、プロジェクトは保存したものと 1 バイトも違わない | `aoto-app/tests/execute.rs` の `a_failed_request_changes_nothing_and_a_successful_one_only_what_its_class_may` (手本 `Saved` と突き合わせる) | 3 |
| 版 3 までのファイル (写しの履歴) を上げても、Undo / Redo でたどる状態は変わらない | `aoto-file/tests/format.rs` の `a_version_3_history_of_any_commands_walks_the_same_states_after_the_migration` ほか | 3 |
| Rust の型 (列挙やその項目) を引く数の表は、画面に手で書かず、Rust から生成する。画面だけの数なら、理由を書く | lint `aoto/no-hand-table` (`apps/desktop/lint/handTable.ts`)、生成した表は `check.sh types` | 2 |
| Rust の関数は 150 行まで、`src/` のファイルは 1,000 行まで。前から超えているファイルには天井があり、伸ばせない (大きく減ったら、天井も下げる)。長い関数を残してよいのは、データの表と、1 つの場合に 1 行の `match` だけ | clippy `too_many_lines` (`clippy.toml`)、`aoto-harness/tests/file_sizes.rs` | 2・3 |
| アプリのテストは、決まった時間ではなく、起きたことを待つ。眠ってよいのは、混んだ計算機でも結果が変わらないところだけで、わけを表に書く | `aoto-harness/tests/test_sleeps.rs` | 3 |
| 画面のコメントが「Rust と同じ」と言うなら、それを確かめるテストの名前も言う。そのテストがなくなれば落ちる | lint `aoto/same-needs-test` (`apps/desktop/lint/comments.ts`) | 2 |
| 続けるとアプリがまとめる操作は、実際に続けて動かして調べた表 (`COMMANDS.ts` の `MERGES`) に載る。画面は、そのどれにも「続けて動かすとまとめるか・1 回が 1 段か」を選ぶ。まとまるか調べられなかったものは、名前を書く | `apps/desktop/src/logic/gesture.ts` の `STEPPED` (選ぶまで型が通らない)、`crates/aoto-cli/src/command_tables.rs` の `UNREACHED` (`check.sh types`) | 2 |
| 画面は、いま描いているものより新しい表示だけを描く (通し番号で比べる。revision でも届いた順でもない)。前の文書の遅れた答えは捨てる | `apps/desktop/src/logic/viewOrder.test.ts`、`session.test.ts`、`src/test/appSync.test.tsx` | 3 |
| 通し番号 (`u64`) は、画面へは 10 進の文字列で渡す (JSON の数にしない) | `aoto-ipc/tests/protocol.rs` の `the_sequence_number_reaches_the_window_as_exact_decimal_text`、生成される型が `string` | 2 |
| 画面からの依頼は、見ていた文書と revision を必ず添える。`stale` で断られたら 1 度だけ読み直し、送り直さない | 依頼を作る関数が前提を引数に取る (`src/logic/request.ts`)、`src/test/appSync.test.tsx`、`visual/fakeApi.ts` (添えていない依頼を断る) | 2 |
| 画面は、断りの種類ごとの反応を決めている (文面を読まない) | `src/logic/refusal.ts` の `HANDLING` (種類を足すと型が通らない)、`src-tauri/src/tests.rs` の `the_window_is_told_the_kind_of_a_refusal_and_a_stale_request_changes_nothing` | 2 |
| コマンドが通らなかった理由は、どの種類も、CLI と画面にデータのまま届く | `aoto-ipc/tests/refusals.rs` (`every_reason_arrives_unchanged`、`there_is_a_sample_of_every_reason`、`whatever_number_was_found_arrives`) | 3 |
| コマンドが通らなかった理由は、どの種類にも画面の日本語の文がある。名前の無いときも、文として読める | `tsc` (`src/logic/refusals/` の `satisfies never`)、`src/logic/refusals/command.test.ts` (Rust が書き出した見本 `bindings/REFUSALS.ts` のすべて)、`src/test/appRefused.test.tsx` | 2 |
| 画面は「どれか」を ID で持つ (選択・ドラッグ・送る Command)。つかんでいたものが消えたら・動かされたら、何も送らずにやめる | 型 `ScreenCommand` (番号で指すと `tsc` が通らない。`src/logic/action.test.ts`)、`src/test/scope.test.ts`、lint `aoto/no-position-identity` (key・比較・添字)、`src/test/appScope.test.tsx` | 1 |
| 画面のドラッグは、どれも、離したときだけ確定する。窓がうしろに回った・ポインターを失った・Escape・ダイアログの終わり方は、掴むフック 1 つが受け持つ | lint `aoto/no-raw-drag` (`src/hooks/usePointerHold.ts` のほかで、ポインターの動きを聞くと落ちる)、フックの引数 (`HoldEvents` の `lost` と `cancel` を書かないと型が通らない)、`src/test/noteHold.test.tsx`、`appHeld.test.tsx`、`appChain.test.tsx` | 2 |
| 並びの中のもの (マーカー、点、ノート) と LFO のつまみのドラッグは、離してから答えが来るまで、離した姿を描く。描いたものが、押せるもの | `src/test/lineWalk.test.tsx` (でたらめな操作の列)、`appMarkerLetGo.test.tsx`、`appPointLetGo.test.tsx`、`appNoteLetGo.test.tsx`、`appLfoLetGo.test.tsx`、`src/test/structure.test.ts` (新しいドラッグは `useLineDrag.ts` を通る)。運ぶもの (クリップ、デバイス) の行き先の印は `appCarryLetGo.test.tsx` | 3 |
| クリップのドラッグが送るのは、離す直前に印と読み上げで見せていたことだけ。5 px 動く前の押しもやめられ、やめた押しは起動しない | `src/test/appClipStill.test.tsx`、`src/logic/clipMoves.test.ts` | 3 |
| トラックの並び (スロット、曲の配置、ドラムのパッド) は、変わったときにだけ画面へ渡る。1 つの文書の 1 つのトラックの 1 つの並びで、同じ番号は、いつも同じ中身。CLI への答えは、渡したことにならない | `aoto-harness/tests/lists_sent.rs` (答えの大きさ、変わった並びだけ、別の文書、なくなる・入れ替わる知らせのランダムな並び)、`aoto-desktop` の `the_window_is_given_a_song_once_and_the_command_line_does_not_count` | 3 |
| 画面は、持っていない並びを、空とも、別の番号の並びとも取り違えない。分からないスロットは、ボタンでもキーでも変えられず、開いている欄とパッドのマス目は閉じない。読み直すのは 1 度に 1 つで、読めないときは間を延ばす | 型 (届いたままの `SentView` は `View` に入らない。持っていない並びは `null`)、`src/logic/heldLists.test.ts` (ランダムな並びを含む)、`src/test/appSongs.test.tsx`、`src/test/appSlotsUnknown.test.tsx`、`src/test/appPadsUnknown.test.tsx` | 1 / 3 |
| 曲の画面は、見えている配置を 1 つも落とさず、無いところに描かない (狭いものは帯にまとめる)。縮めても、長い 1 つと短いものの集まりは違って見える | `src/logic/songBlocks.test.ts` (ランダムな曲・範囲・幅)、`visual/songShots.ts` の `song-long` | 3 |
| 曲の画面は、まだ届いていない曲を空と言わない。曲から離れたトラックには、いつも言葉が付く。切り替えても、選択もフォーカスも失わず、依頼を送らない | `src/test/appSongWindow.test.tsx` | 3 |
| 曲の目盛りは、離したときに 1 つだけ送る (押せば頭出し、引けばループの範囲。空の範囲にはならず、ループを入れもしない)。やめたら何も送らず、離した姿は答えまで残る | `src/logic/songRuler.test.ts` (ランダムな範囲・拍子・手)、`src/test/appSongRuler.test.tsx`、`src/test/unfinishedCases.ts` | 3 |
| 曲の配置を選ぶと、そのクリップだけが開いて編集できる。描いてある箱だけを押せ、キーで選んだものは必ず見えるところに出る。マス目のキーは配置に効かない。消えたら欄を閉じ、フォーカスは曲に残る | `src/logic/songPick.test.ts` (ランダムな曲・範囲・幅)、`src/logic/chosenPlacement.test.ts`、`src/test/appSongPick.test.tsx` | 3 |
| 開いている配置の再生位置の線は、曲の位置と `start - offset` から決まり、配置が鳴っているあいだだけ出る | `src/logic/songProgress.test.ts`、`src/test/appSongPick.test.tsx` | 3 |
| 下の欄のどのボタンも、同じクリップなら、スロットからでも配置からでも同じものを送る | `src/test/placementPanel.test.tsx` | 3 |
| 曲の配置を引いているあいだに見せる「切られるもの」は、離すとアプリが本当に切るもの。見せていないところへは置かない | `aoto-harness/tests/engine_tables/song_cuts.rs` (コマンドの答えの表)、`src/logic/songCut.test.ts`、`src/logic/songLaid.test.ts`、`src/logic/premiseSong.test.ts`、`src/test/appSongMove.test.tsx` | 3 |
| 画面が、アプリに尋ねる前に自分で答えている決まり (クリップを置けるか、ラックを直せるか、トラックを動かしたあとの並び、音声ファイルを使っているトラック、パッドの音の入るチェーン、曲の位置の読み書き、センドの量、音より短いクリップ) は、アプリの答えと同じ。`RackError` に足した variant は、画面が答えるものかを決めるまでコンパイルが通らない | `aoto-harness/tests/window_rules.rs` (本物の `Command` の答えの表 `src/test/rules/`。作り直すのは `scripts/update-window-rules.sh`)、`src/test/clipPlaces.test.ts`、`rackEdits.test.ts`、`trackMoves.test.ts`、`assetUses.test.ts`、`padChains.test.ts` (エンジンの出した音と比べる)、`positions.test.ts`、`sendLevels.test.ts`、`cutClips.test.ts` | 3 |
| コマンドは、決まりの言葉で断る。`BrokenHistory` (履歴がプロジェクトに合わない) とは、答えない | `aoto-core/tests/limits.rs` (どの上限にもあと少しのプロジェクトからも始める) | 3 |
| 曲の配置の端は、見えていて、掴めるところでだけ引ける。もう片方の端を越えない。Delete を続けて押しても、同じものを 2 度消さず、隣へ進む | `src/logic/songMove.test.ts`、`src/logic/songPick.test.ts`、`src/test/appSongEdit.test.tsx`、`visual/songHand.spec.ts` | 3 |
| 曲の音の配置のフェードは、引いているあいだに見せた長さのまま、片方だけを送る。配置から出ず、もう片方と重ならない。ノートの配置と、見えていない切れ目は掴めない。途中で曲が変われば、送らない | `src/logic/songFade.test.ts`、`src/logic/songFadeEdit.test.ts`、`src/test/appSongFade.test.tsx` | 3 |
| 曲の配置をキーで直して何かを失うなら、1 回めは見せるだけ。押しっぱなしは 2 度めに数えず、ほかのキー・フォーカス・選択・曲が替わると、待つのをやめる。見せていないものは、送る直前にできていても切らない | `src/logic/songKeyEdit.test.ts`、`src/logic/songKeyPlace.test.ts`、`src/test/appSongKeys.test.tsx`、`src/test/unfinished.test.tsx` | 3 |
| 曲に置くのは、曲全体の終わりの小節の頭だけ。続けて押せば重ならずに並び、終わりが変わっていれば送らない。置けないときはわけを言う | `src/logic/songPut.test.ts` (ランダムな曲と拍子)、`src/test/appSongPut.test.tsx` | 3 |
| 音の書き出しは、断られたら保存先を残し、始まったら忘れる。尋ねているあいだに文書が替わったら送らない。始められないときは、保存先を尋ねる前にわけを言う | `src/logic/exportOrder.test.ts`、`src/test/appExport.test.tsx`、`appExportFields.test.tsx` | 3 |
| 書き出しとほかの仕事と断りが同時に出ても、最小の窓で、どのボタンにも手が届き、進み具合が読める | `visual/exportReach.spec.ts` | 4 |
| 最小の窓で、何をいくつ開いても (下の欄、右の欄、設定の面、出したままの帯のつまみ、知らせの帯、フォローアクションの欄、曲の線)、どの部品も、見えているか、スクロールすれば見える。欄を足したら、表に 1 行足す | `visual/panelReach.spec.ts` (PR では、どの 2 つの組も、毎晩は、どの 3 つの組も、1 度は一緒に開く。選ぶのは `visual/cover.ts`、開けるものの表は `visual/panels.ts`)、`src/test/cover.test.ts` | 3 |
| 最小の窓で真ん中がスクロールするときも、ホイールは中の欄の端で外へ抜け、フォーカスの移った部品は上下とも見えるところへ来て、鳴っているあいだ見ているところは動かず、ピアノロールにはノートの行が 6 つと強さの欄が一緒に見える | `visual/panelScroll.spec.ts` | 3 |
| いちばん長い名前でも、シーンの 2 つのボタンは欠けず、開いたクリップの帯のボタンは窓に収まる | `visual/scenePut.spec.ts` | 4 |
| 曲に戻すボタンは、⌥ つきのクリックでも ⌥ Enter でも、境界を待たない | `src/test/appSongRuler.test.tsx`、`visual/songHand.spec.ts` (本物のブラウザ) | 3 |
| 曲の全体の帯は、配置を 1 つも落とさず、左右が行とそろう。枠は、どう引いても曲の中に収まり、何も送らない。再生中と、配置の替わらない答えでは、絵を作り直さない | `src/logic/songOverview.test.ts` (ランダムな曲と手、64 本 × 4,096 個)、`src/test/appSongOverview.test.tsx`、`visual/songOverview.spec.ts` | 3 |
| 行をスクロールしても、曲の目盛りと再生位置の線は、端から端まで残る。マス目と曲を行き来しても、どちらもスクロールの位置を失わない | `visual/songReach.spec.ts` | 3 |
| いまの値から決まる Command (刻み、裏返し、範囲の両端) は、送る直前の中身から作る。描いたときの値で作って、Undo や CLI の変更を打ち消さない | 型 `ScreenCommand` (入っていないので、`Intent` からしか返せない。`src/logic/action.test.ts`) | 1 |
| 途中のもの (ドラッグ、打ちかけ、確認) は、付いていたものが消えたら終わり、同じ ID で戻っても続きにならない。始めたあとに、まわり (拍子・区間) が変わって意味の変わったものは、送らない | `src/hooks/useBound.ts`、`src/hooks/useDrafts.ts`、`src/test/unfinished.test.tsx` (持つものを足すと、表に足すまで落ちる。まわりの変化は `src/test/outsideChanges.ts`) | 3 |
| いつも出ている文字の欄は、断られたら、いまの値を見せるか、断られたしるしを付ける。同じ文字をもう 1 度送れる。Escape は、打ちかけを捨てる | `src/hooks/useDrafts.ts`、`src/test/appTyped.test.tsx` (欄を足すと、表に足すまで落ちる) | 3 |
| 文字を打つ欄は `src/components/TextFields.tsx` だけが描く。範囲の欄が送るのは、打った側だけ | lint `aoto/no-raw-input`、`src/logic/draft.test.ts`、`src/test/appDrafts.test.tsx` | 2 |
| 日本語の文を JSX の行の折り返しで切らない (画面では空白になる)。1 つの文字列の定数にする | lint `aoto/no-broken-text` | 2 |
| フォーカスのあった部品が消えても、フォーカスは画面に残り、消えたものに向けた次の Delete や矢印が、ほかのボタン・つまみ・マス目のクリップに当たらない | `src/test/focus.test.tsx`、`src/test/focusSweep.ts`、`src/test/operationPresses.ts` (あとの 2 つは `operationScreens.ts` のすべての画面) | 3 |
| 画面が消えたあとに、タイマー・リスナー・購読を残さない。残したテストが、自分で落ちる | `src/test/leaks.ts` (`setup.ts` がすべてのテストのあとに見る)。待つだけなら `src/hooks/useAfter.ts` | 3 |
| テストは、画面が描き終わる前に読まない。`user.*`・`findBy*`・`waitFor` は、React の仕事が残らず片付いてから返る | `src/test/reactWork.ts` (`setup.ts` が Testing Library に渡す)、`reactWork.test.ts` | 3 |
| 割り当てを替えていなければ、どのキーも、どの場所と欄でも、表に書いたとおりのことをする | `src/test/keyTable.test.ts` (表は `keys.default.txt`) | 3 |
| キーを替えても、1 度押して 2 つの操作に当たることはない。通った変更は頼んだとおりになり、断られた変更は何も変えない。手で書いて壊れたファイルから始めても同じ | `aoto-file/src/keys/tests.rs` の `no_press_ever_reaches_two_operations` | 3 |
| キーの割り当てのファイルは、2 つの書き手が同時に替えても、どこで書き込みが失敗しても、前か新しいかのどちらか。読めないファイルは、消さずに残す | `aoto-file/tests/durable/keys.rs`、`aoto-app/tests/keys.rs` | 3 |
| キーを替えられる操作は、押したキーで、することを変えない | `src/logic/keyRegister.test.ts` | 3 |
| 入力欄・選択欄にフォーカスがあるあいだは、`typing: true` と書いた操作のキーしか効かない | `src/logic/keymapTyping.test.ts` (表のすべての行) | 3 |
| 画面の部品が持つ編集中の状態は、文書が替わると消える | 部品はすべて `<Workspace key={view.document}>` の下 (`src/test/scope.test.ts`)、`src/test/appScope.test.tsx` | 2 |
| 答えを待たずに続けた相対的な操作は積み重なる (＋ 3 回で 3 つ進む)。新しい表示を見て押した操作は、その表示を前提にする | `Intent` (`src/logic/action.ts`)、`src/logic/outbox.test.ts`、`src/test/appRace.test.tsx` | 3 |
| つまみのドラッグは、まだ送っていない値を最新の 1 つにまとめる。保存・停止・Undo・ほかの操作はまたがない | `src/logic/outboxReplace.test.ts`、`src/test/appTurn.test.tsx` | 3 |
| ドラッグ 1 回は Undo の 1 段 (2 つの値を動かす `batch` も) | `src/logic/gestureGrip.test.ts`、`aoto-core/tests/history.rs` の `k_batches_on_the_same_parameters_of_one_device_are_one_undo_step` | 3 |
| アプリ自身の断り (ファイル、書き出し、プリセットなど) は、どの種類も、画面で言うか言わないかを選んである。言うものには、日本語の文と見本がある | clippy (`aoto-app/src/reasons.rs` の `wildcard_enum_match_arm`)、コンパイル、`aoto-ipc/tests/refusals.rs`、`tsc`、`src/logic/refusals/app.test.ts` (見本 `bindings/APP_REASONS.ts` のすべて) | 1 |
| 画面が「選べない」と見せる行き先と理由は、コマンドが断るものと、どのプロジェクトでも同じ | `aoto-core/tests/routing.rs` の `the_refused_routes_agree_with_the_commands_in_any_project` | 3 |
| 画面が「足せない」と見せる役割と理由は、コマンドが断るものと同じ | 同じファイルの `the_refused_adds_are_the_ones_the_commands_refuse_with_the_same_words` | 3 |
| 画面から送る `Command` の種類はすべて、対象について当てにしていることを ID で書き、送る直前に確かめる (崩れていたら送らない) | コンパイル (`src/logic/premise.ts` の `switch`)、`src/logic/premise.test.ts`、`src/test/structure.test.ts` (依頼を作る口が 1 つ) | 1 |
| 画面から送る、ファイルを扱う依頼 (音声ファイル、新規・開く・保存・終える・取り戻す) はすべて、押したときに見ていた文書と相手を確かめてから送る | コンパイル (`src/logic/premiseFiles.ts` の `objection` の `switch`。送る口は、確かめた依頼 `Stated` しか受け取らない)、`src/logic/premiseFiles.test.ts`、`src/test/structure.test.ts` (直接送るところが増えない) | 1 |
| 遅れて届いた答えで、つまみが戻らない。対象が消えたら、何も送らずに終わる | `src/logic/hand.test.ts`、`src/test/appTurn.test.tsx` | 3 |
| 出来事がどんな順に起きても、すべて答えたあとは、画面・最後に送った値・アプリの値がそろう。断り・ほかの誰かの変更のあとに、前の値を送らない。1 つのジェスチャーは Undo の 1 段 | `src/logic/editor.test.ts` (性質テスト。土台は `src/test/editorWorld.ts`)、`src/test/appHeld.test.tsx` | 3 |
| 画面の EQ の曲線は、エンジンの答えと同じ (どのサンプルレートでも。描いた線の頂点の高さも) | 生成された `src/bindings/EQ_RESPONSE.ts` と `src/logic/eqCurve.test.ts` | 3 |
| スクリーンショットの台本に、ファイルの形式の版で変わる値 (保存したファイルの指紋) を残さない | `aoto-harness/tests/gui_dialogs.rs` の `Place::pin_versions` (残っていると止まる) | 3 |
| 音を止める依頼は、答えの返らない依頼を 100 ms で追い越し、先に頼んだ起動は、あとから鳴らない | 型 (`src/logic/silencing.ts` の表は、再生の Command と、文書の外の依頼のすべてを決める)、`src/logic/outboxStop.test.ts`、`src/test/appStop.test.tsx`、`apps/desktop/src-tauri/src/answers_tests.rs` | 1・3 |
| 画面が待つのを諦めた設定 (音声・MIDI・試し聞き) は、あとから選んだ設定を元に戻さない | 型 (`src/logic/silencing.ts` の表)、`apps/desktop/src-tauri/src/answers_tests.rs` の `a_setting_given_up_by_the_window_never_undoes_a_newer_one` | 1・3 |
| CLI の編集は、その CLI がドライブを待っていても画面に届く。1 度だけ、した順に、記録が書けてから | `apps/desktop/src-tauri/src/answers_tests.rs`・`journalist_tests.rs`・`saving_tests.rs` の `the_window_hears_of_…`・`the_window_does_not_hear_…` | 3 |
| 送らなかった操作の数を知らせる。答えが返らない依頼は、待ちを知らせ、10 秒でやめて読み直す (送り直さない) | `src/logic/outboxTimeout.test.ts`、`sessionStatus.test.ts`、`src/test/appRace.test.tsx` | 3 |
| 番号は 1 始まり | 同 `numbers_are_one_based_so_zero_is_never_valid` / `number_one_is_the_first_and_the_count_is_the_last` | 3 |
| ID の種類 (track / scene / clip / note) を取り違えない。ID を数から作らない | 種類ごとに別の型で、中身は非公開 (`aoto-core/src/ids.rs`。先頭の `compile_fail` が確かめる) | 1 |
| ID は一意で、Undo / Redo を挟んでも 2 度配られない | `aoto-core/tests/ids.rs` の `ids_are_unique_and_never_handed_out_twice` | 3 |
| ID は同じものを指し続け、消えたあとはエラーになる (別のものを指さない) | 同 `an_edit_never_moves_an_id_to_another_entity` / `an_id_denotes_its_entity_until_that_is_removed_and_then_fails` | 3 |
| 同じものを指す番号と ID は、同じ結果になる | 同 `a_position_and_an_id_that_denote_the_same_entity_do_the_same` | 3 |
| revision は編集が成功するたびに 1 増える (再生では `runtime.revision` が 1 増える)。古い revision を前提にしたコマンドは何も変えない | 同 `the_revision_counts_successes_and_a_stale_expectation_changes_nothing` | 3 |
| 古いファイルに振る ID は、いつも同じ。別々のもの 2 つに同じ ID を振らず、同じだと証明できるものは同じ ID のまま | `aoto-harness/tests/commands_to_file.rs` の `a_file_from_before_ids_migrates_to_what_the_commands_would_have_built` (1 つ 1 つを本物の ID と突き合わせる)、`aoto-file/tests/format.rs` の決まった例 | 3 |
| 履歴の途中で、ID の指すものが替わるファイルは開かない | `aoto-file/tests/validation.rs` の `a_history_in_which_an_id_changes_what_it_names_is_refused` | 3 |
| セッションをプロジェクトから作り直さない (ID と revision が巻き戻る) | 作り直す関数がない (`Session` の `compile_fail`)。新しいセッションは `Session::default()` / `Session::demo()` | 1 |
| 同時に動いた aoto が、互いの保存を消さない。ファイルモードの編集は排他して順に進み (待つのは `LOCK_WAIT` まで。超えたら `locked`、終了コード 6)、通らなかった書き手は必ずそう言われる | 読んで・変えて・書くのは `aoto_file::edit` だけ (排他つき)。`aoto-cli/tests/concurrent.rs` (実際のプロセスを同時に起こす: 前提なしは全員が通って 1 つも消えない、同じ revision を前提にすれば成功は 1 つ、握られたままなら 6)、`aoto-file` の `of_edits_racing_from_the_same_revision_exactly_one_is_saved`、`waiting_for_another_writer_is_bounded_and_changes_nothing` | 3 |
| 保存の手順は 1 か所 (`aoto-file/src/save.rs` の `replace`): 隣に作る → 書く → 書き出す → rename → フォルダの書き出し。どの操作の前後で止まっても・失敗しても・ディスクがいっぱいでも、元の名前にあるのは前の中身の全部か新しい中身の全部で、読める | ファイルシステムの操作は `aoto_file::Files` を通る (テストだけが、失敗する実装を渡す)。`aoto-file/tests/durable/save.rs` の `a_save_writes_syncs_the_file_renames_and_then_syncs_the_folder`、`a_crash_at_any_step_...`、`a_failure_at_any_step_...`、`a_full_disk_is_a_typed_error_and_leaves_the_old_file` | 3 |
| 落ちた書き手の書きかけは、書き留め (`.aoto-note`) にある名前と inode が合うものだけを、排他を持った書き手が消す (生きている書き手のものは消さない)。書きかけの名前は、ほかの保存先のものと取り違えない。パーミッションは保つ。シンボリックリンクは、先を置き換える | 同 `only_a_temporary_file_that_a_stopped_writer_noted_is_swept`、`the_temporary_file_of_a_stopped_writer_is_removed_and_the_one_of_a_live_writer_is_not`、`temporary_names_of_different_targets_never_collide`、`the_permissions_of_the_file_are_kept_and_a_read_only_file_is_not_replaced`、`saving_through_a_symbolic_link_replaces_the_file_it_points_to` | 3 |
| 開いている文書の保存は、ディスクのファイルが読んだときの中身 (長さと SHA-256。時刻や大きさではない) でなければ、何も変えずに `conflict` (終了コード 5)。別の場所への保存も、そこに知らない中身があれば断る。置き換えるのは、確かめた版の同一性を依頼に書いたとき (`Request::Save { overwrite: Some(..) }`、`save --overwrite sha256:…`) で、ファイルがいまもその版のときだけ。画面の保存は `overwrite` なしで送る | 同 `a_conflict_is_found_by_content_even_with_the_same_size_and_the_same_time`、`aoto-app/tests/unsaved.rs` の `a_save_over_a_file_that_someone_else_saved_in_between_...`、`a_save_to_another_place_never_replaces_a_file_...`、`aoto-file` の `a_file_that_appears_just_before_the_rename_is_not_replaced`、画面のダイアログ: `src/logic/conflict.test.ts` (`overwriting names exactly the version that was shown, ...`、`a file that changed again is shown again, ...`)、`src/logic/conflictStale.test.ts` (古い答えではダイアログを出さない)、`src/test/appConflict.test.tsx`、`aoto-app/tests/execute.rs` の性質テスト (依頼のあいだにファイルを書き換える)、`aoto-cli` の `a_live_save_over_a_file_edited_in_between_exits_with_the_conflict_code_...` | 3 |
| 復旧用の記録は、通った編集ごとに、いまの状態 (プロジェクト・履歴・revision・次の ID) と同じものを読み戻せる。落としてよいのは書きかけの最後の 1 行だけで、落としたことは結果に出る (`View.recovered`)。途中の行が壊れた記録・どのファイルのものかを書き換えた記録・当て直せない記録は、断って残す。書き出しは `SYNC_EVERY` 個ごとと `App::flush` | `aoto-file/tests/durable/journal.rs` (性質テスト、最後の行をどこで切っても、作る途中のどこで止まっても、`a_damaged_line_with_lines_after_it_is_refused_and_only_the_last_line_may_be_dropped`、`the_origin_of_a_journal_is_under_its_checksum`)、`aoto-app/tests/unsaved.rs` の `a_journal_damaged_in_the_middle_is_refused_and_kept_and_a_torn_last_line_is_reported`、`aoto-app/tests/unsaved.rs` の `after_a_crash_the_next_run_reports_the_unsaved_work_...`、`every_edit_reaches_the_journal_before_the_answer_...`、`aoto-app/tests/execute.rs` の性質テスト (通った編集のあと、記録を読んでセッションと比べる) | 3 |
| 保存は、最初に 1 度だけ開いたフォルダに対して行う (途中でフォルダのリンクを付け替えられても、別のフォルダに触らない)。隣の名前 (`.lock`・書きかけ・書き留め) に aoto が作ったと確かめられないものがあれば、書かず・消さずに断る (`FileError::Foreign`)。lock ファイルには 1 バイトも書かない | ファイル操作は `aoto_file::Dir` (開いたフォルダが基準。リンクをたどらない) を通る。`aoto-file/tests/durable/save.rs` の `whatever_sits_at_the_lock_name_no_song_ever_changes`、`a_folder_link_switched_in_the_middle_of_a_save_never_touches_the_other_folder` | 1 / 3 |
| 「ディスクに届いた」と言うのは `aoto-file/src/dir.rs` の `durable` (`F_FULLFSYNC`) だけ | `crates/aoto-file/clippy.toml` (`sync_all`・`sync_data`・`fsync` を呼ぶとコンパイルが通らない) | 2 |
| 置き換えは済んだが書き出しを確かめられなかった依頼は、失敗と別の種類 (`not_durable`、終了コード 7) で答え、アプリが覚えている中身はディスクと合っている (次の保存が自分の書き込みと競合しない) | `Failure::NotDurable` / `FailureKind::NotDurable` (型)。`aoto-app/tests/unsaved.rs` の `a_save_that_replaced_the_file_but_could_not_flush_the_folder_says_so_and_the_next_save_passes`、`aoto-cli` の `a_live_save_over_a_file_edited_in_between_exits_with_the_conflict_code_...` (終了コード 7)、`the_help_states_the_exit_codes_...` | 1 / 3 |
| 取り戻す・捨てるは、どの操作の前後で失敗しても、何も変えないか、`not_durable` と答えるか、通る。どれでも、一覧とフォルダは合っている | `aoto-app/tests/unsaved.rs` の `a_recover_or_a_discard_that_fails_at_any_step_leaves_the_folder_and_the_list_as_they_were` | 3 |
| 復旧用のフォルダは、この利用者だけのもの (0700 / 0600。その権限で作る)。aoto の記録のためのフォルダでなければ使わず、中のものに触らない。片付けるのは、名前の形と中身の先頭が合う自分の書きかけだけ | 同 `the_recovery_folder_is_private_and_files_that_are_not_ours_are_left_alone`、`a_folder_that_aoto_did_not_make_for_recovery_is_refused_and_nothing_in_it_is_touched` | 3 |
| 保存していない編集が書き留められているかは、どの答えにも出る (`View.protection`)。弱まったら、記録が働いていると確かめ直せるまで戻らない。前の起動の記録の合計が上限を超えたら、消さずに知らせる | `Protection` (型。`View`・`Answer`・`Shown` にある)。同 `every_answer_says_whether_unsaved_edits_are_journalled_and_a_fault_stays_until_journalling_works_again`、`previous_journals_over_the_size_limit_are_reported_oldest_first_and_never_removed_silently`、`aoto-desktop` の `an_app_that_has_no_place_for_the_recovery_folder_says_so_in_every_answer`、`src/test/appRecovery.test.tsx` の `the status bar shows a change of protection that no request caused, ...`。依頼なしの変化は 1 度だけ知らせる: `aoto-app/tests/unsaved.rs` の `a_change_of_protection_without_a_request_is_told_exactly_once` | 1 / 3 |
| 画面で、見ていないものを上書き・破棄しない。失うものがある選択 (置き換える、開き直す、取り戻して文書を替える、`force`、捨てる) は、見せてから・確かめてから送り、既定のボタンにも Escape にもならない | 手順は `src/logic/conflict.ts` と `recovery.ts` (`conflict.test.ts`・`recovery.test.ts`)。既定と Escape は `conflictDialog.test.ts`・`recoveryDialog.test.ts` の `a choice that loses something is never the default, ...`。押し直し・ダブルクリックを同意にしないことは `src/test/doubleClick.test.tsx` と `appConflict.test.tsx` の `the second half of a double click never consents ...` | 3 |
| いまのファイルの中身から始まっていない記録は、黙って当てない (`conflict`。`force` を付けたときだけ。そのあとの保存には、ディスクの版を確かめた `overwrite` が要る) | `aoto-app/tests/unsaved.rs` の `unsaved_work_whose_file_has_changed_is_never_applied_silently`、`aoto-app/tests/execute.rs` の性質テスト | 3 |
| エンジンは、準備済みの計画を読むだけ。世代・プロジェクト・再生の状態は、同じ時点の 1 組として計画に入る | `Engine::render(&RenderPlan, ..)`。計画を作る口は `Planner::plan(Generation, &Project, &Runtime)` だけ (3 つとも渡さないとコンパイルできない) | 1 |
| 別のプロジェクトに切り替えたとき、前のプロジェクトのトラックの音の状態を引き継がない | 計画が文書の世代を持つ (渡さないと作れない)。`aoto-engine/tests/render.rs` の `another_document_with_the_same_track_id_does_not_inherit_the_filter_state` | 1 / 3 |
| ファイルの ID は重ならず、配った範囲に収まる | `aoto-file/tests/validation.rs` の `ids_that_commands_could_not_have_produced_are_refused` | 3 |
| トラックの音の状態 (フィルターなど) は、トラックを消しても別のトラックに渡らない | `aoto-engine/tests/render.rs` の `removing_a_track_does_not_hand_its_filter_state_to_the_next_track` ほか | 3 |
| CLI の定義とヘルプは、1 MB のスタックで組み立てられる (最適化しないビルドの clap は、enum 1 つのサブコマンドを 1 つの関数で組み立てる。`Command` を組に分けてある) | `aoto-cli` の `the_whole_cli_is_built_and_read_in_a_small_stack` | 3 |
| ファイルの形を変えたら版を上げる (手順と見本を足す)。古いファイルは開け続ける | `aoto-file/tests/format.rs` (見本が読めなくなる / `every_version_has_a_fixture`) | 3 |
| 手順は版 0 から抜けなく並ぶ | `aoto-file/src/migrations/mod.rs` の `the_chain_has_no_gap` | 3 |
| 新しい版のファイルを開かない。知らない項目を読み飛ばさない | `aoto-file/tests/format.rs` | 3 |
| 音声スレッドの経路 (`exchange::Receiver::latest` と `Engine::render`) は、メモリの確保も解放もしない (テンポの変更、ループの境界、イベントが置き場に入りきらないとき、鳴らしている最中に新しい計画が届いたとき、2 回のコールバックのあいだにたくさん届いたとき、発音が始まる・横取りされる・鳴り終わるときも) | `aoto-engine/tests/realtime.rs`。解放で止まること自体は `aoto-harness/tests/realtime_guard.rs` | 3 |
| アプリがデバイスのコールバックに渡す中身そのもの (`audio::Renderer::fill`: 4096 フレームごとの分割、1・2・多チャンネルへの割り当て) と、エラーのコールバックの中身 (`audio::Faults::record`) は、確保も解放もしない。知らせを読むのは制御側の刻みで、1 度ずつ | `apps/desktop/src-tauri/src/tests.rs` の `the_device_callback_body_never_allocates_or_frees_for_any_channel_layout` / `stream_errors_are_counted_on_the_audio_thread_and_read_once_by_the_control_side` | 3 |
| 計画は、開いた流れのレートで作る (最初のコールバックから鳴る) | 同 `the_plan_is_made_at_the_rate_of_the_device_that_was_opened` | 3 |
| 音声の流れは、いつも 1 つまで。前の流れと受け渡しの口は、ちょうど 1 度、制御側のスレッドで捨てる。動いている流れが鳴らすのは、いまの文書を、流れのレートで作った計画 (設定・切断・既定の変更・外からのレートの変更・開き直し・編集・起動を、どんな順で混ぜても) | `apps/desktop/src-tauri/src/audio_tests/any_order.rs` の `any_sequence_of_events_keeps_one_stream_a_consistent_state_and_the_current_document` ほか (テスト用のデバイスの層と、にせの時計。本物のデバイスは開かない) | 3 |
| 受け付けない音声の設定は、種類つきで断り、何も変えない (動いている流れに触らない)。デバイスの一覧を見たあとで抜かれたデバイスも同じ | 同 `an_unsupported_setting_is_refused_with_its_kind_and_the_running_stream_is_untouched` | 3 |
| デバイスがいなくなったら、設定に従って立て直す (既定へ移る / 同じデバイスを待つ)。開き直しは、間隔を倍々にして、決まった回数まで | 同 `a_device_unplugged_while_playing_…` / `a_fixed_device_that_is_lost_is_retried_with_backoff_…` / `retries_wait_longer_each_time_and_stop` | 3 |
| 流れを開き直しても、再生は同じ拍から続く。開き直したあとのコールバックの中身も、確保も解放もしない | 同 `reconfiguring_keeps_the_beat_even_after_a_tempo_change` / `the_callback_body_never_allocates_after_a_reconfiguration_or_a_recovery` | 3 |
| 音声の設定は、プロジェクトにも Undo の履歴にも入らない。設定ファイルに残り、読めない設定ファイルでは既定の設定で始めて知らせる | 同 `no_audio_setting_ever_enters_the_project_file_or_the_undo_history` / `a_setting_survives_a_restart_of_the_app` / `a_corrupt_or_unwritable_preferences_file_is_reported_…`、`aoto-app/tests/execute.rs` の性質テスト | 3 |
| 音声の台本 (スクリーンショット用) は、音声の持ち主の答えから作る (手で書き換えない) | 同 `the_audio_script_for_the_screenshots_matches_the_controller` | 3 |
| 計画は、制御側のスレッドでだけ解放する (値ごとに、ちょうど 1 度)。速く送り続けても、生きている計画の数は上限を超えず、いちばん新しいものが勝ち、終わったあとに残らない。受け手を捨てるのと同時に送っても同じ | `aoto-harness/tests/plan_exchange.rs` (2 スレッド、1 万回)、`aoto-engine/tests/exchange.rs` | 3 |
| 受け渡しの容量は 2 以上 (1 つでは、新しい計画が永久に届かない) | コンパイル (`exchange::Capacity::of`)、`aoto-engine/tests/exchange.rs` の `a_capacity_below_two_is_refused` / `the_newest_value_arrives_at_the_minimum_capacity` | 1 |
| 続けて作った計画 (索引と線を使い回す) は、分けた配置のノートの名前だけを覚えていて残りをいちから作った計画と同じもので、同じ音になる (どんなコマンドの並びのあとでも) | `aoto-engine/src/plan/again.rs` の `continued_plans_sound_bit_identical_to_fresh_plans_across_any_commands` / `a_line_whose_points_moved_is_made_again` | 3 |
| 発音と消音のフレームは、エンジンの部品 (時計、索引、走査) を使わずに式から求めたものと同じ (決まった意地の悪い例、切り方 512 通り。音はどの切り方でも 1 ビットも違わない) | `aoto-engine/tests/plan_oracle.rs` | 3 |
| 音源の波形・包絡・音量は、エンジンの部品を使わない式と合う (サンプラーのほかの 4 つの音源、3 つのテンポとレート。1 サンプルの差は 2e-6 まで) | `aoto-engine/tests/voices.rs` の `every_instrument_matches_formulas_that_share_no_engine_code` | 3 |
| 出力は、ブロックの切り方によらない (1 フレームのブロックも、境ちょうどのイベントも) | 同 `output_does_not_depend_on_how_the_blocks_are_cut` | 3 |
| 同時に鳴る発音は、トラックごとに `VOICES_PER_TRACK` まで。超えたら、決まった相手 (先に離したもの、なければ先に発音したもの) を横取りし、止められた発音は 1 ms かけて消える (隣り合うサンプルの差が跳ねない)。消えていく途中の音は切らない | 同 `one_note_too_many_leaves_exactly_the_limit_and_steals_the_first_started` / `a_stolen_voice_fades_out_without_a_click` / `a_note_that_would_cut_a_fading_voice_is_not_played` | 3 |
| 鳴りっぱなしの発音がない: 押さえている発音は、どんなコマンドの並びのあとでも「いま鳴っているはずのノート」のもの。始まった発音は、鳴り終わるか、横取りされるか、捨てられるかの、ちょうど 1 つ。すべて止めれば、余韻の長さのうちにちょうど 0 になる | 同 `no_voice_outlives_its_note_across_any_commands` | 3 |
| 計画を取り替えても、テンポを変えても、ノートがまだあれば発音は鳴り続ける (鳴り直さない)。消したノートは余韻に入り、止めたトラックと移した再生位置は離す | 同 `a_plan_switch_mid_note_keeps_releases_or_retunes_the_voice_by_note_id` / `a_tempo_change_mid_note_keeps_the_voice_and_moves_its_note_off` / `stopping_releases_the_voices_and_relaunching_waits_for_the_next_note_on` / `locating_releases_and_resetting_cuts` | 3 |
| 1 ブロックの仕事は、鳴っている発音の数とイベントの数で決まる (ノートの数によらない) | 同 `work_per_block_depends_on_active_voices_and_events_not_on_the_number_of_notes` (`Engine::work` が、通った道で数える) | 3 |
| 発音が終わったあとの出力は、ちょうど 0。フィルターの余韻も、非正規化数を通らずに 0 になる | 同 `after_the_last_voice_ends_the_output_is_exactly_zero` / `a_resonant_filter_tail_reaches_exact_zero_without_denormals`、`aoto-engine/src/chain/tests.rs` の `a_filter_left_in_silence_comes_to_rest_at_exact_zero` | 3 |
| 中身が同じ計画に取り替えても (ノートが鳴っている最中でも)、音は 1 ビットも変わらない | `aoto-engine/tests/plan.rs` の `switching_to_an_equal_plan_mid_note_changes_nothing` | 3 |
| 中身の違う計画に取り替えると、新しい値は、取り替えたコールバックの最初のフレームから効く | `aoto-engine/tests/plan.rs` の `a_different_plan_takes_effect_at_the_first_frame_after_the_switch` | 3 |
| 1 ブロックで読むノートの数は、鳴らないノートの数に比例しない (イベントの数 + 探索の段数ぶん)。走査が渡すイベントは、全ノートをなめたものと同じで、起きるフレームの順 (同じフレームでは消音が先) | `aoto-engine/tests/scheduler.rs` の `the_schedule_is_the_audible_events_in_frame_order_however_the_range_is_cut` / `waiting_notes_cost_a_binary_search_however_many_there_are` / `unheard_notes_are_never_read_and_sounding_notes_are_not_read_again` / `within_a_frame_note_offs_come_before_note_ons_and_long_notes_follow_tick_order` | 3 |
| フレームと拍を混ぜて計算しない | `SampleFrame` / `Beats` は別の型で、単位をまたぐ演算子がない (`aoto-core/src/time.rs`) | 1 |
| 範囲の外のテンポ・サンプルレート・拍子、順序の乱れたテンポ変更は作れない (JSON からも) | `Bpm::new` などが `Result` を返し、中身は非公開。`aoto-core/tests/time.rs` の `json_cannot_smuggle_in_invalid_values` | 1 |
| 1 フレームは 1 tick 以上 (フレーム → 拍 → フレームが元に戻る前提) | `time.rs` の `const` の `assert!` (コンパイルが通らない) | 2 |
| フレーム ⇄ 拍の変換は正確で単調、誤差は時間がたっても増えない | `aoto-core/tests/time.rs` の `frames_to_beats_to_frames_is_exact` / `conversions_are_monotonic_and_mutually_inverse` / `a_constant_tempo_never_drifts` ほか | 3 |
| ブロックをどう切っても、同じイベントが同じフレームで起きる | 同 `block_partitions_yield_the_same_events_at_the_same_frames` | 3 |
| ループと頭出しの分割は、どのフレームもちょうど 1 度ずつ覆う | 同 `loop_splitting_covers_every_frame_exactly_once` / `seek_splitting_jumps_once_at_the_exact_frame` | 3 |
| 格子へそろえた位置は格子の上にあり、元の位置より前にならない | 同 `quantised_positions_are_on_the_grid_and_never_earlier` | 3 |
| 時間の変換・分割・反復はメモリ確保をしない | `aoto-engine/tests/time_realtime.rs` | 3 |
| ブロックの切り方で出力が変わらない | `aoto-engine/tests/render.rs` の `output_does_not_depend_on_block_size` | 3 |
| エンジンの時計は整数のフレーム。ブロックをどう切っても (1〜4096 フレームの乱数)、同じイベントが同じフレームで起き、音は 1 ビットも変わらない | `aoto-engine/tests/timeline.rs` の `any_partition_yields_the_same_events_and_the_same_audio` | 3 |
| 25 時間たっても、イベントは式で求めたフレームちょうどに来る (44.1 / 48 / 96 / 192 kHz、整数でないテンポ)。音も頭からの音と変わらない | 同 `events_sit_on_the_closed_form_frame_anywhere_in_25_hours` / `the_note_on_beat_k_starts_on_the_closed_form_frame` / `audio_after_25_hours_is_bit_identical_to_the_first_loop` | 3 |
| どの tick がどのフレームに入るか (丸めの向き) は、数で固定してある | 同 `tick_403_at_48k_and_120_bpm_belongs_to_frame_1` | 3 |
| ループのどの回も、どのノートも、発音 1 つと消音 1 つ。境界のイベントは次の回の頭にだけ出る。同じ拍では消音が先 | 同 `every_loop_iteration_emits_every_note_exactly_once` / `events_on_the_same_beat_come_offs_first_then_in_note_order` | 3 |
| テンポを何度変えても位置は途切れず、遅れもたまらず、イベントは増えも減りもしない。同じテンポへの変更は何も変えない。鳴っているノートは鳴り直さない | 同 `tempo_changes_keep_the_position_and_every_event` / `ten_thousand_tempo_changes_end_on_the_exact_tick` / `a_tempo_change_to_the_same_tempo_changes_nothing` / `a_tempo_change_does_not_restart_the_sounding_notes`、`aoto-core/tests/time.rs` の `retempo_carries_the_fraction_so_any_number_of_changes_never_drifts` | 3 |
| ブロックの途中の起動・停止・切り替えでも、どのノートも発音 1 つと消音 1 つ。切り替えでは止まるクリップが先。止めたトラックは 1 サンプルも出さない | 同 `launch_stop_and_switch_inside_a_block_emit_each_note_once` / `a_switch_orders_the_stopping_clip_before_the_starting_clip_in_any_partition` / `relaunching_the_same_clip_stops_the_old_notes_before_starting_them_again` / `stopping_a_track_silences_the_audio_from_that_block_on` | 3 |
| エンジンは、1 フレームも鳴らないノートを並べ替えない (音になるイベントだけの走査は、`fill` から同じフレームで終わるノートを除いたもの) | 同 `the_audible_scan_is_fill_without_the_notes_that_end_in_their_first_frame` / `a_flood_of_notes_that_end_in_their_first_frame_leaves_nothing_to_sort` | 3 |
| 1 音も鳴らないブロックは、鳴らないノートが上限の数あっても締め切りに間に合う (手元の計測。CI は時間を見ない) | `scripts/bench.sh` の `all_notes_waiting` / `all_notes_unheard` (中央値が締め切りを超えると失敗) | 3 |
| イベントが置き場に入りきらなくても捨てない (範囲の前のほうだけを埋めて、続きを頼める)。上限を超えた数のノートは、丸ごと鳴らさない | 同 `a_full_buffer_covers_a_shorter_range_and_drops_nothing` / `the_engine_keeps_going_when_one_chunk_overflows_the_buffer` / `notes_beyond_the_limit_are_left_out_whole` | 3 |
| 1 フレームの中でループが 2 回以上始まらない (イベントの置き場が、いつも 1 フレーム以上進める前提) | `aoto-engine/src/timeline.rs` の `const` の `assert!` (コンパイルが通らない) | 2 |
| EQ の音は、公開している式 (`eq_response_db`) と、RBJ のフィルターの両方に、どのレートでも一致する。係数は、どの設定・どのレートでも有限で、つまみをどう動かしても状態が増えない | `aoto-engine/src/chain/eq.rs` の `the_measured_response_matches_the_analytic_formula_at_every_rate` / `every_coefficient_is_finite_over_the_whole_parameter_space` / `the_energy_of_a_band_never_grows_whatever_the_parameters_do` | 3 |
| EQ のつまみを鳴らしながらどう動かしても、途中の出力のピークは、落ち着いているときのピークの +18 dB まで。共振しているバンドの Q を下げても跳ねない | 同 `the_output_peak_is_bounded_while_any_knob_moves` / `a_resonating_band_does_not_burst_when_its_knobs_move`、`aoto-engine/tests/devices.rs` の `lowering_the_q_of_a_sounding_band_does_not_burst` | 3 |
| サチュレーターの折り返し雑音は、決めた上限より小さく、1 倍のレートで歪ませたときより決めた分だけ小さい。遅れは、言っている数とちょうど同じ | `aoto-engine/src/chain/saturator.rs` の `oversampling_keeps_aliases_well_below_the_naive_shaper` / `the_wet_and_the_dry_sound_are_late_by_exactly_the_reported_latency` | 3 |
| サチュレーターを切って戻しても、鳴らしながら形を替えても、音は落ちも跳ねもしない。戻したときの音は、歪ませ続けていたのと 1 ビットも違わない | 同 `switching_a_transparent_saturator_off_and_on_never_changes_the_sound` / `changing_the_shape_while_it_sounds_never_clicks` / `a_saturator_that_wakes_up_sounds_as_if_it_had_never_slept` | 3 |
| デバイスの種類を足すと、値の効かせ方・余韻の有無・これから先に出しうる大きさ・小さな音を大きくする割合・鳴らし直すときの時計・バイパスしたあとの状態・割合を自分で使うかを決めるまで、コンパイルが通らない | `aoto-engine/src/chain/effect.rs` の `Effect` (既定の実装がない) と、`chain/unit.rs` の表 | 1 |
| エフェクトの種類の名前は、`chain/unit.rs` の表の外に出ない: 遅れ、値の効くところ、天井を守るか、値を動かしながら通す近道は、エフェクトに聞く | `chain/unit.rs` の `Unit` (`enum` が外から見えない) | 1 |
| エフェクトの値は、どれも、効くところが決まっている (書き忘れると、エンベロープで動かしたときに音とずれる) | `chain/unit.rs` の `every_value_of_an_effect_has_a_place_where_it_acts` | 3 |
| エフェクト 1 つの置き場、デバイス 1 つの置き場、発音 1 つは、知らないうちに大きくならない (毎ブロック読むか、鳴り始めごとに書く) | `chain/unit.rs`、`chain/slot.rs`、`voices/source.rs` の `assert!(size_of…)` | 1 |
| 止めたトラックの余韻は、聞こえない大きさ (1e-7) になるまで鳴り、終わったあとの仕事は 0。30 秒で終わらなければ、飛ばさずに消す。何をすると鳴り、何をすると切れるかは、表の 1 行にテストが 1 つ | `aoto-engine/tests/tails.rs` (表は `docs/architecture.md`「余韻」) | 3 |
| まるごとバイパスしたラックの音は、ラックのない音を、ラックの遅れのぶん遅らせたもので、中の何を触っても変わらない。戻せば、計画は切らなかったのと同じ。いつ切り替えても、余韻の途中でも、飛ばない | `aoto-engine/src/racks_tests/bypass.rs`、`aoto-engine/tests/rack_bypass.rs`、パッドの名指しは `tests/pad_exits.rs` の `a_bypassed_rack_lets_every_pad_through_and_gives_the_exits_back` | 3 |
| 消えきったトラックがそれまでに出した音は、そのあとのどのサンプルにも影響しない (どんなチェーンでも、どこで鳴らし直しても、1 度も音を出していないエンジンと同じ)。上限は、定数ではなく引数 (`Engine::with_tail`) で縮めて確かめる | 同 `a_track_that_has_faded_out_sounds_like_one_that_never_sounded` / `nothing_comes_back_once_the_fade_has_ended` | 3 |
| 休んでいるデバイス (無音しか入らず、何も出さない) の値は、向かう途中なしで効く。うしろに遅れのあるデバイスがあっても変わらない | 同 `a_chain_without_a_tail_restarts_at_the_values_it_was_given_in_silence` / `a_late_device_behind_a_chain_does_not_change_how_new_values_take_effect` | 3 |
| デバイスが言う「これから先に出しうる大きさ」は、どの種類のどの並びでも、実際の音より小さくない (小さければ、余韻が聞こえるうちに切れる) | `aoto-engine/src/chain/tests.rs` の `a_chain_left_in_silence_never_exceeds_what_it_says_it_can_still_reach` | 3 |
| 遅れのあるデバイスを挿しても、止めて鳴らし直した音は、遅れのぶんを除いて同じ | `aoto-engine/tests/tails.rs` の `a_late_track_restarts_like_the_same_track_without_the_delay` | 3 |
| バイパスの切り替えは、どの種類のデバイスでも音を飛ばさない | `aoto-engine/tests/devices.rs` の `toggling_bypass_crossfades_without_a_click_for_every_kind_of_device` | 3 |
| 長い履歴は、デバイスに 1 度だけ確保し、計画を何枚作っても増えない。最後の計画と一緒に解放する。上限の数でも、書いてある大きさに収まる | `aoto-engine/tests/echoes.rs` の `a_history_is_allocated_once_per_device_however_many_plans_are_alive` / `a_full_project_of_histories_fits_the_documented_budget` / `a_history_takes_the_documented_memory_at_every_rate` | 3 |
| ディレイ・リバーブ・コーラスを合わせた数は、挿入でも、ファイルでも、履歴でも上限まで | `aoto-core/tests/devices.rs` の `a_project_holds_a_limited_number_of_devices_with_a_long_history` | 3 |
| 長い履歴があっても、音声スレッドは確保も解放もしない | `aoto-engine/tests/realtime.rs` の `long_histories_cost_the_callback_no_allocation_and_no_free` | 3 |
| 生きている計画ぜんぶの履歴にも上限があり、超える計画は確保する前に断る。アプリは編集を断らず、手放されたあとに最新の計画を送る | 同 `the_histories_of_every_plan_still_alive_are_bounded`、`src-tauri/src/audio_tests/streams.rs` の `plans_with_too_many_histories_wait_until_the_audio_thread_lets_go_and_then_only_the_newest_is_sent` | 3 |
| 消してすぐ Undo しても、消した計画が届かなくても、前のやまびこは戻らない (トラック・グループ・リターン) | 同 `undoing_a_deletion_never_brings_the_old_echoes_back` / `a_device_that_came_back_has_a_history_of_its_own` / `an_equal_plan_sent_again_does_not_reorder_what_is_leaving` | 3 |
| 有限でない音は、ディレイ・リバーブ・コーラスの入口で、左右それぞれ 0 になる | `aoto-engine/src/chain/tests.rs` の `a_broken_sample_is_silence_and_a_loud_one_is_kept` | 3 |
| リバーブは、つまみをどこに置いても、鳴らしながら動かしても、必ず消え、上界は有限 | `aoto-engine/src/chain/reverb.rs` の `every_corner_of_the_settings_dies_away_under_a_finite_bound` | 3 |
| リバーブの響きは金属的に鳴らない (山の高さと散らばりが、同じように消える雑音と見分けられない)。残響時間は設定どおり | `aoto-engine/src/chain/reverb.rs` の `the_tail_has_no_metallic_ringing` ほか | 3 |
| ディレイの間隔・拍の長さ・テンポ・リバーブの大きさ・コーラスのどのつまみを鳴らしながら変えても、音は飛ばない | `aoto-engine/tests/echoes.rs` の `moving_the_time_while_sounding_does_not_step` | 3 |
| コーラスの声は言われた速さと幅で揺れ、2 声と 4 声では遅れの平均が動かず、広がりを上げるほど左右が離れる。声を増やしても低音は太らず、既定のつまみで低音は抜けない。読みどころは逆に進まない | `aoto-engine/src/chain/chorus.rs` の `one_voice_sways_at_the_rate_and_by_the_depth_asked_for` / `voices_oppose_each_other_and_the_sides_never_coincide` / `more_spread_is_never_narrower_however_many_voices` / `more_voices_do_not_swell_the_bass_and_the_sides_stay_apart` / `the_bass_keeps_its_level_at_the_defaults` / `the_read_point_never_runs_backwards` | 3 |
| 鳴っている途中で挿した・戻したコーラスは、読むものが溜まるまで元の音のまま。無音のあとの音は、頭から声だけになる | 同 `a_voice_with_nothing_to_read_yet_leaves_the_dry_sound_in_place` / `after_silence_the_first_sound_of_a_full_mix_is_the_voice_alone`、`aoto-engine/tests/echoes.rs` の `a_chorus_put_into_a_sounding_track_waits_for_something_to_read` / `a_driven_chorus_starts_like_one_set_by_hand` / `a_chorus_bypassed_before_the_silence_does_not_wait_after_it` | 3 |
| 鳴っているトラックでクリップを起動すると、デバイスの時計は頭に戻るが、弾いている音もモニターの音も飛ばない | `aoto-engine/tests/live.rs` の `launching_a_clip_under_a_held_key_does_not_make_its_sound_jump`、`tests/audio_clips.rs` の `launching_a_clip_under_a_monitored_input_does_not_make_it_jump` | 3 |
| 声の数は、エンベロープでも、つまみと同じ速さで出入りする | `aoto-engine/tests/echoes.rs` の `a_voice_comes_in_as_slowly_by_an_envelope_as_by_hand` | 3 |
| コーラスの揺れの位置は、休んでいても、無音を通したのと 1 ビットも違わず、余韻のあるうちに鳴らし直しても音は飛ばない | 同 `resting_moves_the_sway_exactly_as_silence_does` / `starting_again_during_the_tail_begins_the_sway_anew_without_a_click` | 3 |
| コンプレッサーの落ち着いた音量は式のとおり、アタックとリリースは 44.1 から 192 kHz のどれでも設定の時間、どのつまみを端から端へ動かしても音量は段にならない | `aoto-engine/src/chain/dynamics.rs` の `the_settled_gain_follows_the_transfer_curve` / `the_attack_and_the_release_take_the_time_they_say_at_every_rate` / `no_parameter_moves_the_gain_in_a_step` | 3 |
| リミッターを出たどのサンプルも天井を超えず、天井を超えない音は 1 ビットも変わらない | 同 `nothing_leaves_the_limiter_above_the_ceiling` / `the_limiter_is_transparent_until_something_exceeds_the_ceiling` | 3 |
| 鍵と、下げる音は、どちらにどれだけ遅れがあっても同じフレームで会う | `aoto-engine/tests/dynamics.rs` の `the_key_meets_the_sound_it_ducks_on_the_same_frame_whatever_is_late`、`aoto-engine/src/route.rs` の性質テスト | 3 |
| マスターの最後のリミッターは、音量・ミュート・シーン・手前のデバイスを動かしても、出力のどのサンプルでも天井を守る。メトロノームは、そのあとで足すだけ | `aoto-engine/tests/master.rs` の `a_limiter_on_the_master_holds_its_ceiling_on_every_sample_of_the_song` | 3 |
| 何も挿していないマスターは、音を 1 ビットも変えない | 同 `a_master_that_holds_nothing_changes_nothing` | 3 |
| 鍵の輪は、出力とセンドの輪と同じ検査で断り、画面に出る理由も同じ検査から出る | `aoto-core/tests/routing.rs` の `a_key_closes_a_loop_with_every_other_kind_of_path_and_is_refused_by_the_same_rule` ほか | 3 |
| CLI のヘルプが言うサチュレーターの遅れは、エンジンの遅れと同じ | `aoto-cli` の `the_help_tells_the_latency_of_the_saturator` | 3 |
| 0 dB を超える音を勝手に止めない | 同 `gain_can_push_past_0db_and_nothing_limits_it` ほか | 3 |
| 試し聞きは、鳴らしていなければ出力を 1 ビットも変えず、鳴らせば足すだけ。古い番号の音は 1 フレームも鳴らず、確保も解放もせず、ブロックの切り方によらない。許し (`over`) のない音は、鳴らす・止める・大きさ・読むのがどの順でも、同時でも、0 dBFS を超えて出ない | `aoto-engine/tests/preview.rs`、`aoto-harness/tests/preview_threads.rs`、`apps/desktop/src-tauri/src/preview_tests.rs` | 3 |
| 曲の次の境界は、同じ格子を待つ起動と同じフレームに、1 度だけ来る (でたらめなテンポ・拍子・ループ・頭出し・ブロック)。決まったフレーム数だけ前に知らせるときも、ちょうどその分だけ前。待っても、曲の音・演奏の印・弾いた鍵の印・録音の境は、1 つも変わらない | `aoto-engine/tests/boundary.rs` | 3 |
| 試し聞きで聞こえるのは、最後に頼んだ、止めていない音だけ。`over` と頼まないかぎり、0 dBFS を超えて出ない。文書は変わらず、答えないディスクに誰も待たされない | `apps/desktop/src-tauri/src/previews_tests.rs`、`aoto-harness/tests/hung_read.rs` | 3 |
| WAV の往復精度、不正入力と書き込み時のメモリ確保 | `aoto-audiofile/tests/wav.rs` | 3 |
| 音の書き出しは、どこで失敗しても・どのバイトでディスクがいっぱいになっても、前のファイルを変えず、何も残さない | `aoto-file/tests/durable/export.rs` | 3 |
| 進んでいる書き出しは、あとの編集・開く・再生で変わらない。やめれば書きかけも残らず、前のファイルが残る。ほかの仕事を待たせず、2 つめは断る | `aoto-app/tests/exports.rs`、`apps/desktop/src-tauri/src/job_tests.rs` の `an_export_runs_beside_the_other_jobs_and_is_waited_for_at_the_end` | 3 |
| 書き出しを頼んだあとで、その先へ保存したものは、書き出しに置き換えられない | `aoto-app/tests/exports.rs` の `a_project_saved_onto_the_target_of_an_export_stays` | 3 |
| いま鳴っているものの書き出しは、始まる前に替わった起動を鳴らさない | `aoto-app/tests/exports.rs` の `what_is_playing_is_what_the_app_will_play` | 3 |
| アプリが終わるまで続く背景の仕事を起こすのは、`background.rs` の `start` だけ (1 本を 1 行で足す) | clippy (`apps/desktop/src-tauri/clippy.toml` の `disallowed-methods`) | 2 |
| 背景の仕事は、1 回ぶんが panic しても、そこだけを捨てて続く。空回りせず、標準エラーも埋めない | `apps/desktop/src-tauri/src/background/tests.rs` | 3 |
| 書き出しのスレッドは、音声と画面より後に回る | `apps/desktop/src-tauri/src/job_tests.rs` の `the_export_runs_behind_the_other_threads` | 3 |
| 書き出しに使うメモリは、10 秒でも 15 分でも同じ | `aoto-app/tests/export_memory.rs` | 3 |
| 範囲の書き出しは、全部を書き出して切り出したものと 1 ビットも違わない。余韻を足すときの終わりは、アプリの `track-stop-now` と 1 ビットも違わず、鳴り終わったと言ったあとはちょうど 0 | `aoto-harness/tests/export_extent.rs` | 3 |
| いちばん長い音の道 (22 段) は、段の数 × 余韻の上限で必ず鳴り終わる | `aoto-engine/tests/tails.rs` の `the_longest_path_ends_after_every_stage_has_had_its_limit` | 3 |
| 書き出したファイルは、エンジンの出す音をそのまま符号化したもの | `aoto-cli/src/tests/render_song.rs` の `a_rendered_file_holds_exactly_what_the_engine_plays` | 3 |
| SMF の往復、破損入力での確保量、絶対 tick の変換精度 | `aoto-midifile/src/tests.rs` | 3 |
| MIDI ファイルの取り込み: どのノートも書いてある拍に、断ったら何も変わらない、どんなバイト列でも落ちない、仕事のあいだに埋まったスロット | `aoto-app/tests/midi_files.rs` | 2、3 |
| MIDI ファイルの書き出し: 契約のとおりに 1 つずつ見たものと同じ並び、分けても同じ、読み込むと同じノート、断る・やめると前のファイルのまま | `aoto-app/src/midi_export/tests.rs`、`aoto-app/tests/midi_export.rs` | 2、3 |
| MIDI ファイルの画面: 選ぶ・落とす・置く・書く。どれも依頼 1 つで、置けないわけを押す前に言い、スロットが埋まったり文書が替わったりしたら何も送らない | `apps/desktop/src/test/appMidiFiles.test.tsx`、`src/logic/midi{File,Place}.test.ts` | 3 |
| レート変換の通過域・阻止域と往復誤差 | `aoto-audiofile/tests/resample.rs` | 3 |
| テンポと 1 拍めの推定は、どこで区切って渡しても同じ答えで、約束の範囲を出ず、分からないときはわけを返す。20 分のステレオで 8 MB まで | `aoto-pcm/tests/beat_finder.rs`、`beat_memory.rs` | 3 |
| 推定が当たる割合は、種類ごとに、いまより悪くならない。作るときに見る組 (`tune`・`wide_set`) と、合否を決める組を分け、合否の組で外した素材を見て直さない (見たら、作るときの組になる: `judged` はもう見た。いまの合否の組は `judged_second`)。合格の線は結果を見る前に決めたもので、届かなくても下げない | `aoto-pcm/tests/beat.rs` | 3 |
| オーディオクリップのどのフレームも、定義から書いた式の位置を読む: 44.1 から 192 kHz、別のレートのファイル、±24 半音、区間の終わり、ループ、周の終わり。元の高さなら 1 ビットも変わらない | `aoto-engine/tests/audio_clips.rs` の `every_frame_reads_the_place_the_definition_says` / `an_unchanged_clip_plays_the_file_bit_for_bit_from_the_exact_frame` | 3 |
| オーディオクリップの起動・頭出し・取り替え・停止・鳴らしながらの変更に段差がなく、テンポを変えても音は変わらず、ブロックの切り方と中身の同じ計画で変わらない | `aoto-engine/tests/audio_clips.rs` | 3 |
| クリップは空のスロットにだけ移り・写り・複製でき、どれも Undo 1 回で戻る。移しても同じ ID、写しは新しい ID。名指しのフォローアクションは、いないクリップを指さない | `aoto-core/tests/clip_moves.rs`、性質テスト (`strategies::relocation`)、`aoto-file/tests/clip_moves.rs` | 3 |
| 同じトラックの中で移したクリップは 1 ビットも変わらず鳴り続け、別のトラックへ移したクリップは消したのと同じに止まる。写しはもとと同じ音 | `aoto-engine/tests/clip_moves.rs` | 3 |
| 運んでいるあいだに、クリップか行き先が消えた・埋まった・番号がずれた・文書が替わったら、違うスロットには落ちない | `apps/desktop/src/test/appClipMoves.test.tsx`、`appClipPaste.test.tsx`、`src/logic/clipMoves.test.ts`、`clipPremise.test.ts` | 3 |
| クリップの中身とトラックの役割が合わないコマンド・ファイル・履歴は、何も変えずに断る | `aoto-core/tests/audio_clips.rs`、`aoto-file/tests/audio_clips.rs` | 3 (両方を持つクリップは 1) |
| サンプラーが、元の高さではファイルどおりに鳴り、移調の雑音・つなぎめ・途中から鳴らす・計画の取り替えが、決めたとおり | `aoto-engine/tests/sampler.rs` | 3 |
| 鳴っている音のメモリを、音声スレッドで解放しない・借りているあいだ手放さない | `aoto-pcm` (`Shelf` の性質テスト)、`aoto-engine/tests/realtime.rs` | 1・3 |
| サンプルは、台帳と合うものだけが鳴る。ない・壊れた・大きすぎるものは、無音と状態になる | `aoto-file/tests/samples.rs`、`aoto-app/tests/assets/samples.rs` | 3 |
| 長い音の塊は、どう切って読んでも、まるごと読んだ音の同じところと 1 ビットも違わない。確かめたあとで替わった中身は、どこが替わっても渡さない。聞くあいだに持つのは塊 1 つぶん | `aoto-pcm/src/pieces/tests.rs`、`aoto-file/tests/samples.rs`、`aoto-pcm/tests/survey_memory.rs` | 3 |
| 塊から鳴らすクリップは、塊が間に合えば、まるごとの音と 1 ビットも違わない (高さ・ループ・フェード・テンポの変化・途中から・ブロックの切り方のどれでも)。遅れても段差はなく、位置はずれず、欠けた数だけ数える。先に貸す塊と、発音の頼む塊だけで足りる。音声スレッドは、借りても返しても確保も解放もしない | `aoto-engine/tests/streamed.rs`、`tests/streamed_realtime.rs`、`src/larder/tests.rs` | 3 |
| 上限に入らない音の書き出しは、まるごと置けたときと 1 バイトも違わない。塊は鳴る少し前に読み、ためこまない。途中で読めなくなれば、何も書かない。少しずつ読んだ音は、答えが名前を言う | `aoto-engine/tests/streamed_export.rs`、`aoto-app/src/samples.rs` の `only_what_must_be_whole_can_be_silent`、`aoto-app/tests/assets/samples/streamed.rs` | 3 |
| 上限に入らない音は、アプリでも、まるごとの音と 1 ビットも違わずに鳴る (流れを開き直しても)。跳んだ先は、エンジンが着く前に読み始め、遅れに数えるのは無音だったところだけ。フォルダが替わっても続き、読めなければその音だけが黙って、わけを `show` と画面に出す。答えないドライブで待つ読み手は 4 人まで | `aoto-app/src/streaming/tests.rs`、`apps/desktop/src-tauri/src/long_sounds_tests.rs`、`apps/desktop/src/logic/audioText.test.ts` | 3 |
| 鳴っている音は、編集で置き方が替わっても、始まったときのまま鳴る。先に貸す塊は、スロットが使ってよい数を超えない | `aoto-engine/tests/streamed.rs`、`aoto-app/tests/assets/samples.rs`、`aoto-app/src/samples.rs` の `a_sound_whose_slots_begin_in_too_many_places_is_over_the_budget` | 3 |
| 逐次書き出しの WAV と JSON が旧方式に一致 | `aoto-harness/tests/golden_audio.rs` の `streamed_export_matches_legacy_wav_and_json` | 3 |
| 音が意図せず変わらない | `aoto-harness/tests/golden_audio.rs` (音の指紋) | 3 |
| 鳴らしながら編集したチェーンの音 (バイパス、並べ替え、挿す・抜く、余韻、動く値、つなぎの途中の編集、鳴らし直し) を、エフェクトの種類ごとに、1 ビットも変えない | `aoto-harness/tests/migrated_audio.rs` (`migrated/edited.rs`) | 3 |
| 音源の部品 (`aoto_engine::synth`) は、処理でメモリ確保をしない | `aoto-engine/tests/synth_realtime.rs` | 3 |
| FM の発音は、途中から鳴らしても、頭から鳴らしたものと合う。ブロックの切り方で変わらない。鳴っているあいだに回したつまみは、跳ねずに効く | `aoto-engine/src/voices/fm.rs` のテスト、`aoto-engine/tests/fm.rs` | 3 |
| ウェーブテーブルの発音も同じ。表は折り返さず、ワープしても直流が残らない | `aoto-engine/src/voices/wavetable.rs`・`tables.rs` のテスト、`aoto-engine/tests/wavetable.rs` | 3 |
| 音声ファイルから作った表 (`own`) は、長さの合うものだけを選べる (コマンドでもファイルでも)。aoto の表より折り返さず、同じ波なら 1 ビットも違わない。鳴っているあいだに替えても、借りているあいだは手放さず、音声スレッドで解放しない | `aoto-core/tests/tables.rs`、`aoto-file/tests/own_tables.rs`、`aoto-pcm/src/table.rs`・`shelf.rs` のテスト、`aoto-engine/tests/own_table.rs`・`realtime.rs` | 3 |
| アナログの発音を横に並べてフィルターに通しても、どの発音と並んだか・ブロックの切り方・組の中で終わったかで、1 ビットも変わらない。途中から鳴らした音は、決めた ms のうちに落ち着く | `aoto-engine/src/synth/group.rs`・`voices/analog.rs` のテスト、`aoto-engine/tests/analog.rs` | 3 |
| パラメータの表の選択肢は、どれも名前から読み戻せる (CLI で打てる) | `aoto-core/tests/devices.rs` の `every_choice_of_the_table_is_read_back_from_its_name` | 3 |
| オシレーターの音程・折り返し雑音・位相のつながり、フィルターの効き方が約束どおり | `aoto-engine/tests/synth_osc.rs` | 3 |
| アプリの依頼 (`Request`) は、画面に返すものと音声スレッドが読むものを同じにする。失敗は何も変えない | `apps/desktop/src-tauri/src/tests.rs` | 3 |
| 性能の計測が動き続ける (基準値は読める形でコミットされている) | `scripts/check.sh bench`、`aoto-harness/src/bench.rs` のテスト | 3 |
| IPC のサーバーは、長すぎる行・終わらない行・読まない相手・多すぎる接続を型つきのエラー (`Failure`) で断り、黙っている接続がほかを待たせない | `aoto-ipc/tests/server.rs` | 3 |
| IPC のハンドラーは 1 度に 1 つ。どんなバイト列でもサーバーは panic せず止まらない。止めるとスレッドもソケットも残らない | 同 `many_concurrent_clients_...` / `arbitrary_bytes_never_panic_or_hang_the_server` / `shutdown_leaves_nothing_behind_...` | 3 |
| コメントのリンク (``[`名前`]``) が、いまある名前を指す。リンクだけに要る名前は `#[cfg(doc)] use` で入れる | rustdoc の `broken_intra_doc_links` (`scripts/check.sh doc`。アプリ本体は `desktop-links` で、マージのあとに `desktop-arm64.yml` が見る) | 2 |
| 生成した TypeScript の型が Rust と一致 | `scripts/check.sh types` | 3 |
| 依存のライセンス・脆弱性 | `scripts/check.sh deny` | 3 |
| `main` へ直接 push しない | `.githooks/pre-push`、`.claude/settings.json` の deny | 3 |
| MIDI のバイト列は、どこで切れても、割り込まれても、壊れていても、読めるものだけを読み、書いたものは同じに読める | `aoto-core/tests/midi.rs` | 3 |
| チェーンは、いつもノートのデバイス・音源・エフェクトの順。編集でも、取り消しでも、ファイルでも崩せない | `aoto-core/tests/note_devices.rs`、`aoto-file/tests/new_kinds.rs` | 3 |
| スケール・コード・アルペジエーターが作る音は、定義をそのまま書いた遅い参照と、どの編集・ループ・テンポ・頭出し・ブロックの切り方でも同じ。どの音も、自分のノートかステップと一緒に離れる。弾いた鍵も同じ。確保しない | `aoto-engine/tests/notes.rs`、`tests/realtime.rs` の `note_devices_cost_the_callback_no_allocation_and_no_free` | 3 |
| 弾いた音は、どの順のイベント・計画の取り替え・ブロックの切り方でも、押した鍵 1 つに発音と消音が 1 つずつ。指定したフレームから鳴る。確保しない | `aoto-engine/tests/live.rs`、`tests/realtime.rs` の `played_notes_never_allocate` | 3 |
| 弾いた間隔はコールバックの揺れによらず保たれ、バッファの長さが決まっていれば遅れはバッファ 1 つぶん。受け取るのは 1 回のコールバックで 1 度だけ。パケットの切れ目がどこにあっても消音は落ちない。列があふれても、アームを外して入れ直しても、入力が抜けても、流れを開き直しても、鳴りっぱなしにならない。編集の実行を待たない | `apps/desktop/src-tauri/src/live.rs`・`midi_devices.rs` のテスト、`midi_tests.rs` | 3 |
| MIDI の割り当ての指す先が消えれば割り当ても消え、Undo で一緒に戻る。割り当てのないプロジェクトの書き方は変わらない | `aoto-core/tests/mapping.rs`、`tests/ids.rs`・`properties.rs`、`aoto-file/tests/mapping.rs` | 3 |
| つまみは、どれだけ速く届いても最新の値だけを当て、1 度回すのが Undo 1 回。画面の編集・Undo・削除・文書の入れ替えとどう混ざっても、割り当てと履歴が食い違わない。届いたものは、届いたときに指していたものにだけ、届いた順に当たる: あとで作った割り当て、ほかの誰かが変えた値、別の文書には当たらない | `aoto-app/src/surface/bindings.rs` の型 (`Aim`、`Portion`)、`aoto-app/tests/surface.rs` | 1・3 |
| 機器のコールバックは `App` の錠を待たない。割り当てたノートは弾いた音にならない。いくつたまっても、ほかの依頼はあいだに入れ、画面への知らせは決まった数までしかたまらない | `apps/desktop/src-tauri/src/deck_tests.rs` | 3 |
| 境界のすぐあとに押した起動は、その境界から始まったのと同じ位置を鳴らす。押した時刻のない依頼は変わらない | `aoto-engine/tests/press.rs` | 3 |
| 割り当てるあいだ、部品を押しても、その操作は送られない。割り当てられる部品は、どれも、あるものを指し、その部品の操作と同じ種類で、パッドは、その部品を押したときと同じコマンドを送る | `apps/desktop/src/test/appMapping.test.tsx`・`mappedCommands.test.tsx` (`visual/scripts/mapped_commands.ts` は Rust が作る)、`src/logic/mapTargets.ts` の型 | 1・3 |
| CI のジョブはすべて `ci-ok` が見る。`desktop` を省くのは、`main` への push で同じ tree が検査済みのときだけ | `scripts/check.sh ci` (`scripts/tests/ci_test.py`) | 3 |
| CI のジョブには、どれも時間の上限 (`timeout-minutes`) がある。いつもの時間の 3 倍ほど | `scripts/check.sh ci` (`scripts/tests/ci_test.py`) | 3 |
| CI で組に分けたテストを合わせると、全部になる (文書のテストも)。時間を見るテストは、ほかのテストと重ならない | CI の `test-complete` (`scripts/ci-tests.py`)、`scripts/tests/ci_test.py` | 3 |
| Apple シリコンの検査が `main` で落ちたら、直るまでマージできない。結果のない commit は 10 個まで。検査の手順は `desktop` と同じ | `scripts/merge-pr.sh` (`scripts/ci-arm64.py`)、`scripts/tests/ci_test.py` | 3 |
| マージの衝突の印が、文書にもコードにも残らない | `scripts/check.sh ci` と `.githooks/pre-commit` (`scripts/check-conflict-marks.sh`) | 3 |
| PR に検証を書く | CI の `PR / body` (`scripts/check-pr-body.sh`) | 3 |
| 画面の見た目が意図せず変わらない | `apps/desktop/visual/tour.spec.ts` (基準の画像 `visual/baseline/` との比較。CI だけ) | 3 |
| 描かれた要素に角丸が無い・フォントは UI のフォントだけ・色は `:root` の変数だけ | `apps/desktop/visual/designGuard.ts` (computed style) | 3 |
| どの状態・どの窓の大きさでも配置が崩れない: ページがスクロールしない、中身が箱からあふれない (あふれる文字は … で省略し全文を title に。名前は 1 文字も読めないほどには縮まない)、操作できる部品が重ならず、スクロールすれば全体が見える | `apps/desktop/visual/layoutGuard.ts` (要素の位置と computed style。画像の比較ではない) | 3 |
| 欄の主な部品 (波形、つまみ、取り込みのボタンなど) は、最小の窓でも、スクロールなしで全体が見える | `apps/desktop/visual/designGuard.ts` の `hiddenParts` (何が見えるはずかは、状態ごとに `visual/shots.ts` の `seen`) | 3 |
| 右の欄が 2 つ並ぶのは、マス目に 4 本のトラックが欠けずに残る幅から。狭くなると、フォーカスのある欄が、作り直されずに残る。幅を書くのは 1 か所 | `src/logic/sides.test.ts` (ランダムな手)、`src/test/appWide.test.tsx`、`src/test/visual.test.ts`、`visual/wideReach.spec.ts` | 3 |
| 帯のつまみがたたまれても、マス目の行・スクロールの位置・フォーカスは動かず、たたんだつまみは何も送らない | `apps/desktop/visual/fold.spec.ts`、`src/test/appFold.test.tsx` | 3 |
| スクリーンショットを撮る窓の大きさが、アプリの窓の既定・最小の大きさ (`tauri.conf.json`) と同じ | `apps/desktop/src/test/visual.test.ts` | 3 |
| 画面の部品と、それが送る `Command` の一覧 (`docs/feature-map.md`) が画面と一致 | `apps/desktop/visual/featureMap.spec.ts` (調べるのは `mapSurvey.spec.ts`)、`tour.spec.ts` | 3 |
| 機能地図は、この実行で調べた組が計画どおりにそろっているときだけ作る (欠け・重なり・古い結果・範囲の違い)。部品が増えても 1 つの組は大きくならない (操作の数に上限 `MAX_GESTURES`) | `visual/mapParts.ts` の `assembleMap`、`src/test/mapParts.test.ts` | 3 |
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

## 操作を足す

状態を変える操作は、どれも `Request` 1 つで表す。足す場所は 1 つだけで、どちらに足すかは、何を変えるかで決まる。

| 変えるもの | 足す場所 | 例 |
| --- | --- | --- |
| プロジェクトの中身 (保存され、Undo できる) か、再生の状態 | `Command` の variant (`crates/aoto-core/src/command.rs`)。次の節 | トラックのパン、クリップの起動 |
| 文書そのもの (どのファイルか、保存) や、プロジェクトに入らない設定 | `Request` の variant (`crates/aoto-ipc/src/request.rs`)。その次の節 | 別名で保存、最近使ったファイル |

## Command を足す

例: トラックのパンを設定する `TrackSetPan` (デバイスの値ではなく、トラックそのものの項目を足す場合。
音作りの値を足すなら、この節ではなく「デバイスのパラメータを足す」)。

1. **状態** — `crates/aoto-core/src/project.rs` の `Track` に項目を足し、`Track::new` に既定値を書く。
   保存したファイルの形が変わるので、ファイルの版を上げる: `crates/aoto-file/src/migrations/` に、
   古いファイルへその項目を既定値で書き込む手順を足し、新しい版の見本を 1 個、`crates/aoto-file/tests/fixtures/` に足す
   (やり方は `migrations/mod.rs` の先頭。足さないと、いまの版の見本が「項目が足りない」で読めなくなり、テストが落ちる)。
2. **Command** — `crates/aoto-core/src/command.rs` の `commands!` に variant を足す。編集なら `edit`、再生なら `runtime` の組に書く
   (選ばないとコンパイルが通らない。プロジェクトを変えるなら編集。この例は編集)。
   上に書いた `///` が CLI のヘルプになる。対象は selector (`TrackRef` / `SceneRef` / `ClipRef` / `NoteRef`) で受ける。
   そうすれば、1 始まりの番号でも ID でも指せる。
3. **変更 (Undo できる形)** — 編集は、プロジェクトを直に書き換えない。`crates/aoto-core/src/project/plan/` の、その組のファイルに腕を足し (足りないファイルはコンパイラが言う)、
   コマンドを変更 (`crates/aoto-core/src/change.rs` の `Change`) の並びにして返す (足さないとコンパイルが通らない。
   「それ以外」の腕 `_ =>` を書くと clippy が落ちる)。`plan` はプロジェクトを変えない: selector を `clip_position` などで解決し
   (自分で位置を数えない)、値の範囲を検査し、だめなら `CommandError` を返す。新しく作るものの ID は `ids.allocate()` で取る。
   - いまある `Change` で足りるなら、それを返す。ノートの項目なら `renote`。
     デバイスの値なら、コマンドは足さない: 下の「デバイスのパラメータを足す」。
   - 足りなければ `Change` に variant を足す。取り消せるだけの中身 (前の値と後の値、消したものそのもの) を持たせ、
     その組のファイル (`change/`) の `apply` に両方の向きを、`heap_bytes` に大きさを、`history/ids.rs` の `Ids::follow` に ID の出入りを書く (どれも、書くまでコンパイルが通らない)。
     続けて動かす値なら、同じファイルの `touched` と `followed_by` に足すと、ジェスチャーでまとまる。
     ファイルの履歴の形が変わるので、項目を足したときと同じくファイルの版を上げる。
   - 書き終えるまで落ちるテスト: `aoto-core/tests/history.rs` の `undo_and_redo_walk_the_same_states_byte_for_byte`
     (Undo で戻らない・Redo で違う状態になる)、`a_batch_with_a_failing_command_anywhere_changes_nothing` (途中で失敗したときに戻らない)、
     `aoto-core/tests/properties.rs` と `ids.rs` の性質テスト、`aoto-harness/tests/commands_to_file.rs` (保存して開き直した履歴が検査を通らない)。
4. **性質テスト** — `crates/aoto-core/src/strategies.rs` の `edit()` (再生のコマンドなら `runtime()`) に、通る値と通らない値の両方を作る行を足す
   (足さないと `the_strategies_generate_every_command_in_its_own_class` が落ちる)。不変条件があれば `assert_consistent` に足す。
5. **音** — 音に関わるなら `crates/aoto-engine/src/lib.rs` で使う。`render` の中で確保・ロック・I/O をしない。
   効果を確かめるテストを `crates/aoto-engine/tests/render.rs` に、指紋を取るプロジェクトを
   `crates/aoto-harness/tests/golden_audio.rs` の `cases()` に足し、`scripts/update-golden.sh` を実行する。
6. **型** — `scripts/gen-types.sh` を実行し、`apps/desktop/src/bindings/` の差分をコミットする。
7. **CLI の書き方** — CLI には何もしなくても現れている。`crates/aoto-cli/src/parity/words/commands/` の、その組のファイルに、
   その書き方 (引数の順) を 1 行足し (足さないとコンパイルが通らない)、`table` に、そのコマンドが通る行を足す
   (足さないと `every_variant_runs_at_least_once_from_the_cli_with_the_same_bytes_on_disk` が落ちる)。
   これで、ファイルモードと `--live` が同じ結果になり、ディスクに同じ中身を書くことが検査される。
8. **画面** — `apps/desktop` に操作を足す。フロントエンドは `run` に `Command` を渡すだけ (見ていた文書と revision は
   `useSession` が添える)。`Command` は `src/logic/` の関数で作り、対象は ID で指す (`{ id: track.id }`)。
   画面の下に出る行の引数の順は、CLI の定義から生成される (`src/bindings/COMMANDS.ts`)。`cli.test.ts` の例に足す
   (足すまで、`every_line_the_gui_shows_reproduces_its_request` が落ちる)。続けて動かすとまとまる操作なら、
   `src/logic/gesture.ts` の `STEPPED` で、画面でもまとめるかを選ぶ (選ぶまで型が通らない)。
   まだ画面に出さないなら、`src/cliOnly.ts` に理由つきで載せる (どちらもしないと `parity.test.ts` が落ちる)。
9. **確かめる** — `scripts/check.sh`。

   ```sh
   cargo run -p aoto-cli -- track-set-pan --help
   ```

## デバイスのパラメータを足す

音作りの値 (音量、カットオフなど) は、トラックの項目ではなく、チェーンの中のデバイスのパラメータ。
設定するコマンドは `device-set-param <track> <device> <param> <value>` の 1 つだけで、パラメータごとのコマンドは作らない。

1. **表** — `crates/aoto-core/src/parameters.rs` の `ParamId` に名前を足し、`ParamId::descriptor` に範囲・単位・既定値・
   動かし方 (`Smoothing`) を書く (書くまでコンパイルが通らない)。範囲や既定値を書くのは、ここだけ。コマンドの検査、エラーの文、
   CLI のヘルプ (`aoto device-set-param --help`)、`show` の `parameters`、画面の `src/parameters.ts` (生成された
   `src/bindings/PARAMETERS.ts`) は、どれもこの表から作る。
2. **デバイス** — `crates/aoto-core/src/devices.rs` の、そのデバイスの設定値 (`settings!`、項目の少ないものは `devices!` の表の中) に
   1 行足す。パラメータの一覧・既定値・読み・書きは、そこから作られる (`aoto-core/tests/devices.rs` の
   `the_parameter_table_agrees_with_itself` が、表とデバイスの食い違いを見つける)。選ぶ値なら、選択肢の型を `choices!` で作り、
   `parameters.rs` の `param_values!` に並べる。
   保存したファイルの形が変わるので、ファイルの版を上げる (古いファイルのデバイスに、既定値を書き込む手順)。
3. **音** — `crates/aoto-engine/src/chain/` の、そのデバイスのファイルの `Effect::tune` で使う。`values.get(ParamId::…)` が、いまの値を返す
   (`Smoothing::Ramp { ms }` のパラメータは、エンジンがその時間をかけて新しい値へ動かす。その途中の値が返る)。
   デバイスが持ち越す状態は、そのデバイスの型に置く。置き場はパラメータの数に合わせて
   制御側が確保するので、数の上限はない。
4. **型と確かめ** — `scripts/gen-types.sh`、`scripts/check.sh`。設定 → Undo → Redo → 保存 → 開く、の往復
   (`aoto-file/tests/devices.rs`) と、範囲の端・範囲の外・NaN の検査 (`aoto-core/tests/devices.rs`) は、
   パラメータの一覧を回すので、新しいパラメータも何も書かずに検査される。

画面のつまみは、表から自動で並ぶ (`src/logic/devices.ts` の `rowsOf`)。名前が「選ぶパラメータの名前 + 何か」なら、その行に入る。

新しい種類のデバイスは、`devices!` の表 (`crates/aoto-core/src/devices.rs`) に 1 行足す: 名前、画面での名前、チェーンの部分、長い履歴を
持つか、設定値。どれかが欠けていると、コンパイルが通らない。音を加工するものなら、エンジンでは、ファイルを 1 つ作って `chain/effect.rs` の `Effect` を満たし、
`chain/unit.rs` の表に名前を足す。`Effect` に既定の実装はない: 持たないものは `no_history!()` のように、持たないと 1 語で書く。
書き忘れたものは、コンパイラが名前で言う。大きい型は、表の `boxed` に入れる (`in_place` に入れて置き場が大きくなると、コンパイルが通らない)。ファイルの版も上げる (前の版の aoto が、知らない種類を「新しい版」として断れるように)。

## Command ではない操作 (文書・設定) を足す

例: いまの文書を閉じずに写しを書き出す `Request::Export { path }`。

1. **依頼** — `crates/aoto-ipc/src/request.rs` の `Request` に variant を足し、`Request::class` で分類を選ぶ (選ばないとコンパイルが通らない)。
   アプリと CLI が交わす JSON の版 (`PROTOCOL_VERSION`) は、5 で生成する型の形からひとりでに決まる。上げる番号はない。
2. **実行** — `crates/aoto-app/src/app/request.rs` の表に 1 行 (項目・前提・すること) を足し、することは `app/` の合うファイルに書く。`reaches_the_sound` で、通ったあと音を鳴らす側へ渡すかを選ぶ
   (どちらも、足さないとコンパイルが通らない)。
   `Document` を変える関数は `crates/aoto-app/src/document.rs` に `pub(crate)` で書く。失敗するなら、何も変える前に返す。
   ファイルモードで意味があるか (なければ断る) は `execute_on_file` が分類で決める。
3. **性質テスト** — `crates/aoto-ipc/src/strategies.rs` の `any_request` に、通るものと通らないものの両方を作る行を足す
   (足さないと `the_strategies_generate_every_request_in_every_class` が落ちる)。
   `crates/aoto-app/tests/execute.rs` の性質テストの `match` に、成功したときに変わってよいものを書く (書かないとコンパイルが通らない)。
4. **CLI** — `crates/aoto-cli/src/args/` の合う組 (`FileAction` など) に variant を足し、すぐ下の `request` で依頼にする。
   `crates/aoto-cli/src/parity/examples/` の合う章に、その依頼が通る行を足す (足さないと `every_variant_runs_at_least_once_from_the_cli_with_the_same_bytes_on_disk` が落ちる)。
   `crates/aoto-cli/src/parity/words.rs` の表に、その書き方を足す (足さないとコンパイルが通らない)。
5. **型** — `scripts/gen-types.sh`。
6. **画面** — `src/logic/` に依頼を返す関数を書き、フックから `src/api.ts` に渡す。画面の下に出る行は `src/logic/cli.ts` の `requestToCli`
   (足さないと型検査が落ちる) と `cli.test.ts` の例に足す。まだ画面に出さないなら、`src/cliOnly.ts` の `cliOnlyRequests` に理由つきで載せる
   (どちらもしないと `parity.test.ts` が落ちる)。
7. **確かめる** — `scripts/check.sh`。

## 音を確かめる

耳ではなく数値で確かめる。

```sh
aoto render out.wav --bars 4 --scene 3            # シーン 3 の行を鳴らして書き出す
aoto render out.wav --clip 2 3 --seed 7           # フォローアクションの選び方の種を決める (省くと 0。同じ種なら、同じ演奏)
aoto render out.wav --clip 2 3 --clip 1 1         # クリップを 1 つずつ指す (何度でも。--scene と併用できる)
aoto render out.wav --song --tail silent          # 曲 (arrange-add で置いた配置) を終わりまでと、余韻が鳴り終わるまで (秒数でもよい)
aoto render out.wav --song --from 16 --to 9:1     # 曲の一部 (拍か、小節:拍)。全部を書き出して切り出したものと同じ音
aoto render out.wav --scene 3 --lufs -9 --true-peak -1 # 大きさをそろえる (どれも超えない、いちばん大きいゲイン。足りなければ short_lu)
aoto --live render out.wav                        # 起動中のアプリで、いま鳴っているものを書き出す (音は出ない)
```

プロジェクトファイルは何が鳴っているかを持たないので、ファイルの書き出しでは `--scene` か `--clip` で何を鳴らすかを指す
(どちらもなければ断る)。`clip-launch` などの再生のコマンドは、ファイルに対しては実行できない。

```json
{
  "frames": 96000,
  "seconds": 2.0,
  "peak_db": -0.00002019107875887899,
  "rms_db": -8.475428565457712,
  "samples_over_0db": 0,
  "lufs": -10.93,
  "loudness_range": null,
  "true_peak_db": 0.15
}
```

- `peak_db` が 0 を超えていれば割れている (`samples_over_0db` がその数)。aoto では、割れること自体は不具合ではない。
  意図どおりかを見る。
- `lufs` は聞こえる大きさ、`loudness_range` はその幅 (3 秒より短ければ null)、`true_peak_db` はサンプルのあいだまで見たピーク (見積もり。
  誤差は docs/architecture.md)。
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
画面が何かを覚えておく変更では、「Undo か CLI で、これが古くならないか」を必ず問う (覚えておかずに、いまのプロジェクトから求められるなら、そうする)。

```sh
scripts/check.sh visual        # 画像を作り、検査する。画像は apps/desktop/visual/out/<窓の大きさ>/<状態>.png
```

`apps/desktop/visual/` が、本物の画面のコードをブラウザ (Playwright の Chromium、画面なし) で動かす。
Tauri との境界 (`src/api.ts`) だけを偽物 (`visual/fakeApi.ts`) に差し替えてあり、偽物は**台本**どおりに答える。
台本 (`visual/scripts/*.ts`) は「この `Command` を送るとプロジェクトがこうなる」の並びで、Rust のモデルが作る
(`crates/aoto-harness/tests/gui_scripts.rs`)。TypeScript でモデルを作り直してはいない。

| 見るもの | 場所 |
| --- | --- |
| 撮る状態の一覧 (デモ、ピアノロール、再生中、未保存、エラー、あふれ、長い名前、長い CLI の行、32 トラック × 32 シーン、空) | `apps/desktop/visual/shots.ts` (ダイアログは `dialogShots.ts`) |
| 窓の大きさ (既定 1440×900、対応する最小 1000×640)。どの状態も両方で撮り、検査する。右の欄が 2 つ並ぶ広い窓 (1728×1117) では、`shots.ts` の `wide` の状態だけを撮る | `apps/desktop/visual/windows.ts` |
| 手元で撮った画像 | `apps/desktop/visual/out/` |
| 基準の画像 (CI の環境で撮ったもの) | `apps/desktop/visual/baseline/` |
| CI が撮った画像と、基準との差 (expected / actual / diff) | CI の visual ジョブの artifact `visual` (`out/`、`report/index.html`) |
| 画面の部品・アクセシブルな名前・送る `Command` の表 | [feature-map.md](feature-map.md) (生成物) |

- **画像の比較は CI だけ。** 文字の描き方が OS で違うので、基準の画像は CI のコンテナ
  (`mcr.microsoft.com/playwright`、版は `@playwright/test` と同じ) で撮ったものだけをコミットする。
  macOS では画像を作るだけで比べない (その旨が出る)。機能地図とデザインの決まりは、どの OS でも検査する。
- **CI の `visual` が落ちたら、ログの最後を見る。** はみ出し・色・地図の漏れなど、画像の違いでないものが 1 つでもあれば、最後にまとめて
  出る (`visual/besidesPictures.ts`)。基準の画像を新しくしても直らない。
- **意図して見た目や部品を変えたら** `scripts/update-visual.sh`。台本と機能地図を作り直す。
  **基準の画像が先、PR はあと**: push して `scripts/update-visual.sh --take` (画像だけを撮る手動の実行 `pictures.yml`。PR がなくても、
  `main` とぶつかっていても動き、PR の検査には数えない)。終わったら `scripts/update-visual.sh --from-ci` で置き換え、画像を見てから
  コミットして、PR を開く。PR の CI は `main` と合わせた画面を撮るので、`--take` の前に `main` を取り込んでおく。
  もう開いている PR なら、その CI が撮った画像も `--from-ci` で取れる。CI が同じと言う画像 (わずかな色の揺れ) は、
  前の基準のまま残る (`visual/adoptPictures.ts`)。画像の差分は PR に現れる。
- **状態を足す**: `gui_scripts.rs` の `scripts()` に台本を、`visual/shots.ts` に撮る状態を足し、`scripts/update-visual.sh`。
- **部品を足した**: `scripts/update-visual.sh` が機能地図を作り直す。ボタン・選択・スライダー以外の操作 (ドラッグ、キー) は
  `visual/mapSession.ts` の `gesturesOf` / `otherRows` (トラックの欄は `visual/mapChain.ts`) に足す (足さないと、その `Command` が地図に無いと言って落ちる)。
- **機能地図の調査**は、画面で数えた部品 10 個ごとに 1 つのテスト (`map-survey`) に分かれる (`visual/mapPlan.ts` が、テストを読み込む前に数える)。
  部品が増えるとテストの数が増える。すべて終わってから `map` が 1 つの表にして比べる。地図だけを確かめるなら `npx playwright test --project=map`。
- **画像が上限 (`src/test/pictures.test.ts`) に届いたら**、`npm run visual:shown` (`apps/desktop`) が、ほかの画像にもあるものしか写していない状態を並べる。
  `-- <名前> ...` を付けると、その状態をまとめて消したときに、どの画像からも消えるものを言う (`visual/shown.ts`)。
- 待つときは画面の状態を待つ (`expect(...).toHaveText` など)。時間で待たない。

## 性能を確かめる

```sh
scripts/bench.sh            # 測って、基準値 (docs/perf-baseline.md) と比べる
scripts/bench.sh --update   # 測って、基準値を書き直す
scripts/bench.sh --smoke    # 短く測り、動くことだけを確かめる (scripts/check.sh bench、CI)
scripts/bench-compare.sh    # 前の版より遅くなっていないかを、CPU の周期の数で比べる (混んだ Mac でもよい)
```

決まったプロジェクト (音の指紋と同じ 7 つ、上限の数のトラックが鳴り続けるもの、コマンドが許す上限いっぱいのもの) を
release ビルドで 48 kHz のオフラインに書き出し、128 フレームと 512 フレームのブロックそれぞれについて測る。
結果の JSON は標準出力、基準値との比較は標準エラーに出る (静かな Mac で 10 分ほど。基準値を作り直すときは、すべてを 3 回測るので 30 分ほど)。プロジェクト 1 つぶんの抜粋:

```json
{
  "name": "all_tracks_busy",
  "tracks": 64,
  "notes": 4096,
  "peak_rss_bytes": 2048000,
  "blocks": [
    {
      "block_frames": 128,
      "deadline_us": 2666.7,
      "realtime_factor": 5.073,
      "worst_block_us": 586.8,
      "worst_block_load": 0.22
    }
  ]
}
```

- `realtime_factor` — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。
- `worst_block_us` / `worst_block_load` — いちばん遅かったブロックの時間と、締め切り (`deadline_us`) に対する比。
  1 を超えると音が途切れる。
- `peak_rss_bytes` — プロジェクトごとに別のプロセスで測った最大メモリ (macOS のみ。ほかの OS では null)。

比較は、基準より落ちた項目を warning として並べる (境は `docs/perf-baseline.md` と `aoto-harness/src/bench.rs` の定数)。
終了コードは変えない。CI も時間では落とさない (CI のマシンは回ごとに速さが違う)。
例外は `all_notes_waiting` と `all_notes_unheard` (1 音も鳴らないのに、鳴らないノートを数える仕事だけがある状態):
ブロックの時間の中央値が締め切りを超えると、`scripts/bench.sh` (`--smoke` 以外) は失敗する。だから:

- `Engine::render` や音源・エフェクトを変えたら、**同じ機種で** `scripts/bench.sh` を実行し、比較を PR の「検証」に貼る。
  ほかの重い処理 (ビルド、テスト) を止めてから測る。
- warning は、落ちて見えた項目を 2 回まで測り直しても残ったときだけ出る。出たら、変更の前でも測って確かめ、原因を直す。
- 意図して重くなった (機能を足した) なら `scripts/bench.sh --update` で基準値を作り直し、前後の数値と理由を「検証」に書く。
  機種が基準と違うとき (比較の先頭に CPU が出る) は、基準値を書き換えず、変更の前後を自分で測って比べる。

音を変えない作り直し (#392) では、締め切りより「前より遅くなっていないこと」を見る。`scripts/bench-compare.sh` は、前の版の計測の
プログラムをその commit から作り、いまのものと交互に動かして、使った周期の数を比べる:

- 比べる相手は、何も言わなければ、作り直しの始まりの版 (このスクリプトが `main` に入った commit)。少しずつ遅くなっても、
  始まりから足して 3 % で気づく。1 つの変更だけを見るなら `scripts/bench-compare.sh <commit>`。
- 3 % 以上増えていたら終了コード 1。前のプログラムどうしが 2 % を超えて離れていたら、判定しない (これも 1)。
  ほかのビルドで混んでいるときに起きる。減ってから、もう 1 度。
- 命令の数は 0.2 % ほどしか揺れないので、判定できないときの手がかりになる。メモリを待つ時間は出てこないので、判定には使わない
  (#423 で直した遅さは、命令では 1.5 倍、周期では 1.6 倍だった)。
- **エンジンに触る作り直しの PR は、この表を「検証」に貼る。** CI では動かさない。
- 「判定できない」は、通ったことにならない。コードを動かすだけの PR なら、命令の比が 1 から 0.5 % 以内なことを、代わりの証拠にしてよい
  (そう書いて、表を貼る)。それ以外は、判定できるまで測り直す。
- 計測するプロジェクトを足すのは `crates/aoto-harness/src/projects.rs` (指紋用に足したものは自動で計測にも入る)。

## AI エージェントに頼むとき

- エージェントは CLAUDE.md (`AGENTS.md` も同じファイル) を読む。そこにあるのは、機械で検査できない決まりと、検査の入口だけ。
- 終わりの条件を「`scripts/check.sh` が通ること」にする。
- Claude Code では `.claude/settings.json` が効く: よく使うコマンドは確認なしで動き、`main` への push と強制 push は拒否され、
  Rust のファイルは編集のたびに整形される (`.claude/hooks/format.sh`)。
- 音を鳴らすコマンド (`aoto --live ...`) は許可の一覧に入れていない。実行する前に確認が入る。
