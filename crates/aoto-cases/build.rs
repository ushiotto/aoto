//! 何もしない。feature をそろえるためだけのビルドの依存 (Cargo.toml) を、使っていないと cargo がビルドのたびに言うので、名前だけ使う。

use syn as _;

fn main() {
    // これがないと、クレートのどのファイルを変えても、もう 1 度動く。
    println!("cargo::rerun-if-changed=build.rs");
}
