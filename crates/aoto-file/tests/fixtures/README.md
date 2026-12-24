# プロジェクトファイルの見本

`vN-<名前>.aoto` は、版 N の aoto が実際に保存したファイル。`tests/format.rs` が、すべての見本について
「読める・いまの版に上げた結果がいつも同じ・検査を通る・保存し直しても同じ」を確かめる。
同じ `<名前>` の見本は、どの版から読んでも同じ `Session` にならなければいけない。

**一度コミットした見本は書き換えない。** 古い版の aoto はもう手元にないので、作り直せない。

| 見本 | 作り方 |
| --- | --- |
| `v0-early.aoto` | #2 (`adcf4dc`) の `aoto` で `early.sh` を実行。音作りの項目 (`instrument` など) がまだない頃の形。Undo 14、Redo 2 |
| `v0-history.aoto` | 封筒を入れる直前 (`0285773`) の `aoto` で `history.sh` を実行。Undo 33、Redo 2 |
| `v1-early.aoto` / `v1-history.aoto` | 版 1 にした最初の `aoto` で、同じスクリプトを実行 |
| `v2-early.aoto` / `v2-history.aoto` | 版 2 (ID と revision) にした最初の `aoto` で、同じスクリプトを実行。版 0・1 の見本を上げた結果が、これと ID まで一致する |

```sh
AOTO=target/debug/aoto OUT=/tmp/v2-history.aoto sh crates/aoto-file/tests/fixtures/history.sh
```

## 版を上げたとき

新しい版の `aoto` で上のようにスクリプトを実行し、`vN-history.aoto` として足す (ほかの見本はそのまま残す)。
足し忘れると `every_version_has_a_fixture` が落ちる。手順の書き方は `src/migrations/mod.rs`。
