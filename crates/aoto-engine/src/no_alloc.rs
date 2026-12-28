//! 単体テストの確保を見張る。`assert_no_alloc` の中で確保か解放が起きると、プロセスが止まる。
//!
//! これがなければ `assert_no_alloc` は何も見ない。見張るテストは、どのモジュールでも、`no_alloc` という名前の子のモジュールに置く:
//! その名前で、最適化しない組に入る (`.config/nextest.toml`、`scripts/tests/ci_test.py`)。

use assert_no_alloc::AllocDisabler;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;
