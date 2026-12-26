use crate::{layout, Error};
use std::io::{BufWriter, Seek, SeekFrom, Write};

#[derive(Clone, Copy, Debug)]
pub enum Format {
    F32,
    I24,
    I16,
}

impl Format {
    fn bits(self) -> u16 {
        match self {
            Self::F32 => 32,
            Self::I24 => 24,
            Self::I16 => 16,
        }
    }
}

pub struct WavWriter<W: Write> {
    out: BufWriter<W>,
    format: Format,
    channels: u16,
    bytes: u32,
    seed: Option<u32>,
}

fn checked_size(bytes: u32, extra: usize) -> Result<u32, Error> {
    let n = bytes
        .checked_add(u32::try_from(extra).map_err(|_| Error::TooLarge)?)
        .ok_or(Error::TooLarge)?;
    if n > u32::MAX - 44 {
        return Err(Error::TooLarge);
    }
    Ok(n)
}

/// `bytes` バイトの音が続く WAV の、ヘッダー。長さを先に知っている呼び手が、音をそのまま続けて書くためのもの。
/// (`bytes` が奇数なら、終わりに 1 バイトの詰めものが要る。)
/// # Errors
/// レート・チャンネル数が表現できない場合と、4 GiB 超過。
pub fn header(channels: u16, rate: u32, format: Format, bytes: u32) -> Result<Vec<u8>, Error> {
    let bits = format.bits();
    let (align, speed) = layout(channels, rate, bits)?;
    let bytes = checked_size(bytes, 0)?;
    let tag: u16 = if matches!(format, Format::F32) { 3 } else { 1 };
    let mut head = Vec::with_capacity(44);
    head.extend_from_slice(b"RIFF");
    head.extend_from_slice(&(36 + bytes + bytes % 2).to_le_bytes());
    head.extend_from_slice(b"WAVEfmt ");
    head.extend_from_slice(&16u32.to_le_bytes());
    head.extend_from_slice(&tag.to_le_bytes());
    head.extend_from_slice(&channels.to_le_bytes());
    head.extend_from_slice(&rate.to_le_bytes());
    head.extend_from_slice(&speed.to_le_bytes());
    head.extend_from_slice(&align.to_le_bytes());
    head.extend_from_slice(&bits.to_le_bytes());
    head.extend_from_slice(b"data");
    head.extend_from_slice(&bytes.to_le_bytes());
    Ok(head)
}

impl<W: Write + Seek> WavWriter<W> {
    /// 空の出力にヘッダーを書く。ディザーは既定で無効。
    /// # Errors
    /// レート・チャンネル数が表現できない場合や I/O の失敗。
    pub fn new(out: W, channels: u16, rate: u32, format: Format) -> Result<Self, Error> {
        // 長さは、終わりに書き直す (`finish`)。
        let head = header(channels, rate, format, 0)?;
        let mut out = BufWriter::new(out);
        out.write_all(&head)?;
        Ok(Self {
            out,
            format,
            channels,
            bytes: 0,
            seed: None,
        })
    }

    /// PCM 量子化の直前に ±1 LSB の三角分布の雑音を加える。
    #[must_use]
    pub fn with_dither(mut self) -> Self {
        self.seed = Some(0x7531_2468);
        self
    }

    /// チャンネル交互の完全なフレーム列を追記する。失敗時は出力を破棄する。
    /// # Errors
    /// 端数フレーム、4 GiB 超過、I/O の失敗。
    pub fn write(&mut self, samples: &[f32]) -> Result<(), Error> {
        if !samples.len().is_multiple_of(usize::from(self.channels)) {
            return Err(Error::Invalid);
        }
        let extra = samples
            .len()
            .checked_mul(usize::from(self.format.bits() / 8))
            .ok_or(Error::TooLarge)?;
        self.bytes = checked_size(self.bytes, extra)?;
        for &s in samples {
            match self.format {
                Format::F32 => self.out.write_all(&s.to_le_bytes())?,
                Format::I16 | Format::I24 => {
                    let scale = 1u32 << (self.format.bits() - 1);
                    let noise = self
                        .seed
                        .as_mut()
                        .map_or(0., |seed| uniform(seed) - uniform(seed));
                    let scale = f64::from(scale);
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "PCM の範囲に丸めてから整数化する"
                    )]
                    let value = (f64::from(s) * scale + noise)
                        .round()
                        .clamp(-scale, scale - 1.) as i32;
                    let [a, b, c, _] = value.to_le_bytes();
                    if matches!(self.format, Format::I16) {
                        self.out.write_all(&[a, b])?;
                    } else {
                        self.out.write_all(&[a, b, c])?;
                    }
                }
            }
        }
        Ok(())
    }

    /// パディングを加え、長さを確定して出力を末尾に戻す。
    /// # Errors
    /// 書き込みまたはシークの失敗。
    pub fn finish(mut self) -> Result<W, Error> {
        let pad = self.bytes % 2;
        if pad != 0 {
            self.out.write_all(&[0])?;
        }
        self.out.seek(SeekFrom::Start(4))?;
        self.out.write_all(&(36 + self.bytes + pad).to_le_bytes())?;
        self.out.seek(SeekFrom::Start(40))?;
        self.out.write_all(&self.bytes.to_le_bytes())?;
        self.out.seek(SeekFrom::End(0))?;
        self.out.flush()?;
        Ok(self
            .out
            .into_inner()
            .map_err(std::io::IntoInnerError::into_error)?)
    }
}

// xorshift32。ブロックの切れ目で乱数列をリセットしない。
fn uniform(seed: &mut u32) -> f64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    f64::from(*seed) / 4_294_967_296.
}

#[test]
fn riff_limit_includes_header_and_padding() {
    assert!(checked_size(u32::MAX - 45, 0).is_ok());
    assert!(matches!(
        checked_size(u32::MAX - 44, 1),
        Err(Error::TooLarge)
    ));
}
