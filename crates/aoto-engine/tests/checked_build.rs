//! テストのビルドでは、最適化しても (`scripts/check.sh fast` と CI)、桁あふれの検査と `debug_assert` が効いている。

#![cfg(test)]

use std::hint::black_box;

#[test]
#[should_panic(expected = "attempt to add with overflow")]
fn an_overflow_is_caught() {
    black_box(black_box(u8::MAX) + black_box(1));
}

#[test]
#[should_panic(expected = "debug assertion")]
fn a_debug_assertion_is_checked() {
    debug_assert!(black_box(false), "debug assertion");
}
