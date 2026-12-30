//! ソケットを渡る JSON の形の指紋。ビルドのとき (`build.rs`) と、テスト (`tests/protocol.rs`) が、同じものを使う。

use std::collections::BTreeSet;

/// ソケットを渡る 1 行の型。渡るものはどれも、ここから `import` をたどって届く。
pub const ROOTS: [&str; 3] = ["Greeting", "WireEnvelope", "Response"];

/// 手で書いた変換 (`impl Serialize`、`into = "String"`) が作る JSON の見本。型には、形が表れない。
pub const SAMPLES: &str = "WIRE_SAMPLES.json";

/// 指紋から作った版の、いちばん小さい数。手で 1 ずつ上げていたころの版 (105 まで) は、どれもこれより小さい:
/// そのころの aoto は、指紋の版を「自分より新しい」と読む。
pub const FIRST: u32 = 1 << 31;

/// 渡るものの形。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    /// 形を決めるファイル (名前の順)。
    pub files: BTreeSet<String>,
    /// そのうち、読めなかったもの。
    pub missing: BTreeSet<String>,
    /// 版: 形が同じなら同じ数、違えば (31 ビットの範囲で) 違う数。
    pub version: u32,
}

/// `read` がファイルの名前から返す中身で、形を決める。
pub fn shape(read: impl Fn(&str) -> Option<String>) -> Shape {
    let (mut files, mut missing) = (BTreeSet::new(), BTreeSet::new());
    let mut todo: Vec<String> = ROOTS.iter().map(|name| format!("{name}.ts")).collect();
    todo.push(SAMPLES.to_owned());
    while let Some(name) = todo.pop() {
        if !files.insert(name.clone()) {
            continue;
        }
        let Some(text) = read(&name) else {
            missing.insert(name);
            continue;
        };
        // 生成された型は、`import type { X } from "./X";` の形でだけ、ほかの型を読む。
        todo.extend(text.lines().filter_map(|line| {
            let (_, rest) = line.trim().split_once(" from \"./")?;
            Some(format!("{}.ts", rest.strip_suffix("\";")?))
        }));
    }
    // FNV-1a (64 ビット)。
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut take = |line: &str| {
        for byte in line.bytes().chain(*b"\n") {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for name in files.difference(&missing) {
        take(name);
        for line in read(name).iter().flat_map(|text| text.lines()) {
            let line = line.trim();
            // 説明を書き直しても、形は変わらない。
            if !(line.is_empty() || ["//", "/*", "*"].iter().any(|own| line.starts_with(own))) {
                take(line);
            }
        }
    }
    let [a, b, c, d, e, f, g, h] = hash.to_be_bytes();
    let folded = u32::from_be_bytes([a, b, c, d]) ^ u32::from_be_bytes([e, f, g, h]);
    Shape {
        files,
        missing,
        version: folded | FIRST,
    }
}
