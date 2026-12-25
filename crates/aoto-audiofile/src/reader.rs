use crate::{layout, Error};
use std::io::{Read, Seek, SeekFrom};

fn bytes<const N: usize>(r: &mut impl Read) -> Result<[u8; N], Error> {
    let mut b = [0; N];
    r.read_exact(&mut b)?;
    Ok(b)
}
fn short(r: &mut impl Read) -> Result<u16, Error> {
    Ok(u16::from_le_bytes(bytes(r)?))
}
fn word(r: &mut impl Read) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(bytes(r)?))
}

/// サンプルの符号化。中身はビット数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Int(u16),
    Float(u16),
}

struct Spec {
    channels: u16,
    rate: u32,
    align: u16,
    tag: u16,
    bits: u16,
}

impl Spec {
    fn parse(r: &mut impl Read, size: u32) -> Result<Self, Error> {
        if size < 16 || size == 17 {
            return Err(Error::Invalid);
        }
        let mut tag = short(r)?;
        let channels = short(r)?;
        let rate = word(r)?;
        let speed = word(r)?;
        let align = short(r)?;
        let bits = short(r)?;
        let extension = if size >= 18 { short(r)? } else { 0 };
        if size >= 18 && u32::from(extension) > size - 18 {
            return Err(Error::Invalid);
        }
        if tag == 0xfffe {
            if extension < 22 {
                return Err(Error::Invalid);
            }
            let valid = short(r)?;
            let mask = word(r)?;
            tag = short(r)?;
            if bytes::<14>(r)? != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113] {
                return Err(Error::Unsupported);
            }
            if valid == 0
                || valid > bits
                || (tag == 3 && valid != bits)
                || (mask != 0 && mask.count_ones() != u32::from(channels))
            {
                return Err(Error::Invalid);
            }
        }
        if !matches!((tag, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64)) {
            return Err(Error::Unsupported);
        }
        if layout(channels, rate, bits)? != (align, speed) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            channels,
            rate,
            align,
            tag,
            bits,
        })
    }

    fn sample(&self, r: &mut impl Read) -> Result<f64, Error> {
        Ok(match (self.tag, self.bits) {
            (1, 8) => {
                let [b] = bytes(r)?;
                (f64::from(b) - 128.) / 128.
            }
            (1, 16) => f64::from(i16::from_le_bytes(bytes(r)?)) / 32768.,
            (1, 24) => {
                let [a, b, c] = bytes(r)?;
                f64::from(i32::from_le_bytes([0, a, b, c])) / 2_147_483_648.
            }
            (1, 32) => f64::from(i32::from_le_bytes(bytes(r)?)) / 2_147_483_648.,
            (3, 32) => f64::from(f32::from_le_bytes(bytes(r)?)),
            (3, 64) => f64::from_le_bytes(bytes(r)?),
            _ => return Err(Error::Unsupported),
        })
    }
}

/// ファイルから読む場合は入力を `BufReader` で包むとよい。
pub struct WavReader<R> {
    input: R,
    spec: Spec,
    remaining: u32,
}

impl<R: Read + Seek> WavReader<R> {
    /// 実際の長さと RIFF の境界を確認してからデータの先頭に移動する。
    /// # Errors
    /// 未対応の符号化、不正なヘッダー、I/O の失敗。
    pub fn new(mut input: R) -> Result<Self, Error> {
        let length = input.seek(SeekFrom::End(0))?;
        input.rewind()?;
        if bytes::<4>(&mut input)? != *b"RIFF" {
            return Err(Error::Invalid);
        }
        let end = 8 + u64::from(word(&mut input)?);
        if end > length || bytes::<4>(&mut input)? != *b"WAVE" {
            return Err(Error::Invalid);
        }
        let mut pos = 12;
        let mut spec = None;
        let mut data = None;
        // 空チャンクだけを大量に並べたファイルも短時間で断る。
        for _ in 0..65536 {
            if pos == end {
                break;
            }
            if pos + 8 > end {
                return Err(Error::Invalid);
            }
            let id = bytes(&mut input)?;
            let size = word(&mut input)?;
            pos += 8;
            let next = pos + u64::from(size) + u64::from(size % 2);
            if next > end {
                return Err(Error::Invalid);
            }
            match &id {
                b"fmt " if spec.is_none() => spec = Some(Spec::parse(&mut input, size)?),
                b"data" if data.is_none() => data = Some((pos, size)),
                b"fmt " | b"data" => return Err(Error::Invalid),
                _ => {}
            }
            pos = next;
            input.seek(SeekFrom::Start(pos))?;
        }
        let spec = spec.ok_or(Error::Invalid)?;
        let (start, size) = data.ok_or(Error::Invalid)?;
        if pos != end || size % u32::from(spec.align) != 0 {
            return Err(Error::Invalid);
        }
        input.seek(SeekFrom::Start(start))?;
        Ok(Self {
            input,
            remaining: size / u32::from(spec.bits / 8),
            spec,
        })
    }

    #[must_use]
    pub fn channels(&self) -> u16 {
        self.spec.channels
    }
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.spec.rate
    }

    #[must_use]
    pub fn encoding(&self) -> Encoding {
        match self.spec.tag {
            3 => Encoding::Float(self.spec.bits),
            _ => Encoding::Int(self.spec.bits),
        }
    }
    /// まだ読んでいないフレームの数 (開いた直後なら、ファイル全体の長さ)。
    #[must_use]
    pub fn frames(&self) -> u64 {
        u64::from(self.remaining / u32::from(self.spec.channels).max(1))
    }

    /// チャンネル交互で読み、サンプル数を返す。末尾では 0。
    /// # Errors
    /// 入力の途中で読み取りに失敗したとき。
    pub fn read(&mut self, out: &mut [f64]) -> Result<usize, Error> {
        let n = out.len().min(self.remaining as usize);
        for dest in out.iter_mut().take(n) {
            *dest = self.spec.sample(&mut self.input)?;
            self.remaining -= 1;
        }
        Ok(n)
    }
}
