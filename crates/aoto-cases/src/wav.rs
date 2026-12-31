//! テストの音声ファイルの中身 ([`wav`])。

/// 音の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub channels: u16,
    pub rate: u32,
    /// 32 bit の浮動小数点数 (でなければ、16 bit の整数)。
    pub is_float: bool,
}

impl Shape {
    /// 16 bit、モノラル、48 kHz。
    pub const MONO: Self = Self {
        channels: 1,
        rate: 48_000,
        is_float: false,
    };
}

/// いちばん短い見出し (44 バイト) と、サンプルのバイト列 `data` だけの WAV。
///
/// 書く側の誤りを読む側と一緒にしないよう、製品のコード (`aoto-audiofile`) を使わずに書く。
///
/// # Panics
///
/// `data` が 4 GiB 近いとき。
#[must_use]
pub fn wav(shape: Shape, data: &[u8]) -> Vec<u8> {
    let (code, bits): (u16, u16) = if shape.is_float { (3, 32) } else { (1, 16) };
    let frame = shape.channels * (bits / 8);
    #[expect(clippy::expect_used, reason = "テストの音は短い")]
    let size = u32::try_from(data.len()).expect("a short sound");
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(code.to_le_bytes());
    out.extend(shape.channels.to_le_bytes());
    out.extend(shape.rate.to_le_bytes());
    out.extend((shape.rate * u32::from(frame)).to_le_bytes());
    out.extend(frame.to_le_bytes());
    out.extend(bits.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::{wav, Shape};

    /// 見出しは、テストごとに書き写していたものと 1 バイトも違わない: 中身の同一性で比べるテストがある。
    #[test]
    fn the_header_is_the_one_the_tests_wrote_by_hand() {
        let mono = b"RIFF\x88\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x64\0\0\0";
        let made = wav(Shape::MONO, &[7; 100]);
        assert_eq!((&made[..44], &made[44..]), (&mono[..], &[7; 100][..]));
        let stereo = Shape {
            channels: 2,
            is_float: true,
            ..Shape::MONO
        };
        let float = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x03\0\x02\0\x80\xbb\0\0\0\xdc\x05\0\x08\0\x20\0data\x08\0\0\0";
        assert_eq!(&wav(stereo, &[0; 8])[..44], float);
    }
}
