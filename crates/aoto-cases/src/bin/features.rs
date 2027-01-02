//! 何もしない。feature をそろえるためだけの依存 (Cargo.toml) を、使っていないと cargo がビルドのたびに言うので、名前だけ使う。
//!
//! lib.rs に書くと、`serde_json` の `PartialEq` が、このクレートを使うどのテストにも見えて、`assert_eq!(list, [])` の型が決まらなくなる。

use rustix as _;
use serde as _;
use serde_json as _;

fn main() {}
