# プロジェクトファイルの見本

`vN-<名前>.aoto` は、版 N の aoto が実際に保存したファイル。`tests/format.rs` が、すべての見本について
「読める・いまの版に上げた結果がいつも同じ・検査を通る・保存し直しても同じ」を確かめる。
同じ `<名前>` の見本は、どの版から読んでも同じ `Session` にならなければいけない。

**一度コミットした見本は書き換えない。** 古い版の aoto はもう手元にないので、作り直せない。

| 見本 | 作り方 |
| --- | --- |
| `v0-early.aoto` | #2 (`adcf4dc`) の `aoto` で `early.sh` を実行。音作りの項目 (`instrument` など) がまだない頃の形。Undo 14 (うち 1 つは起動)、Redo 2 |
| `v0-history.aoto` | 封筒を入れる直前 (`0285773`) の `aoto` で `history.sh` を実行。Undo 33 (うち 1 つは起動)、Redo 2 |
| `v1-early.aoto` / `v1-history.aoto` | 版 1 にした最初の `aoto` で、同じスクリプトを実行 |
| `v2-early.aoto` / `v2-history.aoto` | 版 2 (ID と revision) にした最初の `aoto` で、同じスクリプトを実行。版 0・1 の見本を上げた結果が、これと ID まで一致する |
| `v3-early.aoto` / `v3-history.aoto` | 版 3 (再生の状態をファイルから外した) にした最初の `aoto` で、同じスクリプトを実行。Undo 13 / 32、Redo 2 |
| `v4-early.aoto` / `v4-history.aoto` | 版 4 (履歴を、プロジェクトの写しから変更の並びにした) にした最初の `aoto` で、同じスクリプトを実行。版 3 までの見本を上げた結果が、これと位置の番号まで一致する。大きさは版 3 の 8.1 KB / 33 KB に対して 4.2 KB / 10 KB |

版 2 までのスクリプトには、`tempo-set` のあとに `scene-launch` (early は `1`、history は `3`) の行があった。
版 3 からは、プロジェクトファイルに対する起動は断られる (ファイルは何が鳴っているかを持たない) ので、その行は外してある。
版 2 までの見本を上げると、`playing` と、起動だけを記録していた履歴 1 つが外れて、版 3 の見本と同じプロジェクト・履歴・ID になる。
revision だけは、版 2 までが数えていた起動 1 つぶん大きい (`tests/format.rs` の `LAUNCHES_IN_THE_OLD_SCRIPTS`)。

```sh
AOTO=target/debug/aoto OUT=/tmp/v3-history.aoto sh crates/aoto-file/tests/fixtures/history.sh
```

## 版を上げたとき

新しい版の `aoto` で上のようにスクリプトを実行し、`vN-history.aoto` として足す (ほかの見本はそのまま残す)。
足し忘れると `every_version_has_a_fixture` が落ちる。手順の書き方は `src/migrations/mod.rs`。
