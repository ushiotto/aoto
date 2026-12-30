//! JSON に書かずに省く値 (serde の `skip_serializing_if`)。

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde の skip_serializing_if が渡すのは参照"
)]
pub(crate) fn is_false(flag: &bool) -> bool {
    !*flag
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde の skip_serializing_if が渡すのは参照"
)]
pub(crate) fn is_zero(count: &u64) -> bool {
    *count == 0
}
