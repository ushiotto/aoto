//! `BENDS.ts` — 曲がった線の、曲がり・向き・進んだ割合ごとの高さ (`aoto_core::Bend::height`)。

use std::fmt::Write as _;

use aoto_core::Bend;

use crate::digits::steady;

const BENDS: [f64; 10] = [-1.0, -0.7, -0.5, -0.05, -1e-9, 1e-9, 0.05, 0.3, 0.75, 1.0];
const SHARES: [f64; 9] = [0.0, 0.001, 0.1, 0.25, 0.5, 0.6, 0.9, 0.999, 1.0];

pub fn bends(header: &str) -> String {
    let mut rows = String::new();
    for bend in BENDS {
        let own = Bend::new(bend).expect("in range");
        for rising in [true, false] {
            for share in SHARES {
                let height = steady(own.height(rising, share));
                writeln!(rows, "  [{bend}, {rising}, {share}, {height}],").expect("a string");
            }
        }
    }
    format!(
        "{header}\n/** 曲がり、線が上がるか、進んだ割合、そこの高さ (Rust の `Bend::height` の答え。有効数字 12 桁)。 */\n\
         export const BENDS: readonly (readonly [bend: number, rising: boolean, share: number, height: number])[] = [\n{rows}];\n"
    )
}

/// 高さの最後の桁が OS で少し違っても、表は変わらない: どの高さも、丸める境目のすぐそばにはない。
#[test]
fn no_height_is_rounded_the_other_way_by_its_last_digits() {
    for bend in BENDS {
        let own = Bend::new(bend).expect("in range");
        for (rising, share) in [true, false]
            .into_iter()
            .flat_map(|up| SHARES.map(|at| (up, at)))
        {
            let height = own.height(rising, share);
            for near in [1.0 - 2e-15, 1.0 + 2e-15] {
                let other = steady(height * near);
                assert_eq!(
                    other.to_bits(),
                    steady(height).to_bits(),
                    "{bend} {rising} {share}: {height}"
                );
            }
        }
    }
}
