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

/// RIFF のチャンクを、頭から順にたどったところ。
struct Walk {
    /// 次に読むチャンクの位置と、RIFF の終わり。
    pos: u64,
    end: u64,
    /// あと何個までたどるか。空チャンクだけを大量に並べたファイルも、短時間で断る。
    left: u32,
    spec: Option<Spec>,
}

impl Walk {
    /// RIFF のヘッダーを読む。
    fn start(input: &mut impl Read) -> Result<Self, Error> {
        if bytes::<4>(input)? != *b"RIFF" {
            return Err(Error::Invalid);
        }
        let end = 8 + u64::from(word(input)?);
        if bytes::<4>(input)? != *b"WAVE" {
            return Err(Error::Invalid);
        }
        Ok(Self {
            pos: 12,
            end,
            left: 65_536,
            spec: None,
        })
    }

    /// 次の `data` の中身の頭まで進み、その長さを返す。もうなければ `None`。
    /// `skip` は、いまの位置から、ファイルの頭から数えた位置まで進む。
    fn data<R: Read>(
        &mut self,
        input: &mut R,
        skip: impl Fn(&mut R, u64, u64) -> Result<(), Error>,
    ) -> Result<Option<(u64, u32)>, Error> {
        while self.pos != self.end {
            if self.pos + 8 > self.end || self.left == 0 {
                return Err(Error::Invalid);
            }
            self.left -= 1;
            let id = bytes(input)?;
            let size = word(input)?;
            let start = self.pos + 8;
            let next = start + u64::from(size) + u64::from(size % 2);
            if next > self.end {
                return Err(Error::Invalid);
            }
            self.pos = next;
            let mut at = start;
            match (&id, &self.spec) {
                (b"fmt ", None) => {
                    let mut chunk = input.by_ref().take(u64::from(size));
                    self.spec = Some(Spec::parse(&mut chunk, size)?);
                    at += u64::from(size) - chunk.limit();
                }
                (b"data", Some(_)) => return Ok(Some((start, size))),
                // 形式は、音より前に 1 度だけ。
                (b"fmt " | b"data", _) => return Err(Error::Invalid),
                _ => {}
            }
            skip(input, at, next)?;
        }
        Ok(None)
    }
}

/// 読み捨てて進む。
fn read_past(input: &mut impl Read, from: u64, to: u64) -> Result<(), Error> {
    let gap = to.saturating_sub(from);
    let passed = std::io::copy(&mut input.by_ref().take(gap), &mut std::io::sink())?;
    if passed == gap {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}

/// ファイルから読む場合は入力を `BufReader` で包むとよい。
pub struct WavReader<R> {
    input: R,
    spec: Spec,
    remaining: u32,
    /// 音のあとのチャンクを、まだたどっていないなら、音のあとの詰め物のバイト数と、その続き。
    rest: Option<(u32, Walk)>,
}

impl<R: Read + Seek> WavReader<R> {
    /// 実際の長さと RIFF の境界を確認してからデータの先頭に移動する。
    /// # Errors
    /// 未対応の符号化、不正なヘッダー、I/O の失敗。
    pub fn new(mut input: R) -> Result<Self, Error> {
        let length = input.seek(SeekFrom::End(0))?;
        input.rewind()?;
        let mut walk = Walk::start(&mut input)?;
        if walk.end > length {
            return Err(Error::Invalid);
        }
        let jump = |input: &mut R, _, to| Ok(input.seek(SeekFrom::Start(to)).map(drop)?);
        let (start, size) = walk.data(&mut input, jump)?.ok_or(Error::Invalid)?;
        input.seek(SeekFrom::Start(walk.pos))?;
        if walk.data(&mut input, jump)?.is_some() {
            return Err(Error::Invalid);
        }
        input.seek(SeekFrom::Start(start))?;
        Self::at_data(input, walk, size, false)
    }

    /// 次の `frames` フレームを、読まずに飛ばす。残りより多ければ、終わりまで。
    /// # Errors
    /// 入力を進められないとき。
    pub fn skip(&mut self, frames: u64) -> Result<(), Error> {
        let samples = frames.saturating_mul(u64::from(self.spec.channels));
        let samples = u32::try_from(samples)
            .unwrap_or(u32::MAX)
            .min(self.remaining);
        let bytes = i64::from(samples) * i64::from(self.spec.bits / 8);
        self.input.seek(SeekFrom::Current(bytes))?;
        self.remaining -= samples;
        Ok(())
    }
}

impl<R: Read> WavReader<R> {
    /// 1 度も戻らずに、頭から順に読む ([`WavReader::new`] と同じものを受け付ける)。音のあとのチャンクは、
    /// 読み終えてから [`WavReader::finish`] が確かめる。
    /// # Errors
    /// 音より前が、未対応の符号化、不正なヘッダー、I/O の失敗。
    pub fn forward(mut input: R) -> Result<Self, Error> {
        let mut walk = Walk::start(&mut input)?;
        let data = walk.data(&mut input, read_past)?;
        let (_, size) = data.ok_or(Error::Invalid)?;
        Self::at_data(input, walk, size, true)
    }

    fn at_data(input: R, mut walk: Walk, size: u32, unfinished: bool) -> Result<Self, Error> {
        let spec = walk.spec.take().ok_or(Error::Invalid)?;
        if !size.is_multiple_of(u32::from(spec.align)) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            input,
            remaining: size / u32::from(spec.bits / 8),
            spec,
            rest: unfinished.then_some((size % 2, walk)),
        })
    }

    /// 残りの音と、そのあとのチャンクを、RIFF の終わりまでたどって確かめ、入力を返す。
    /// # Errors
    /// 音のあとのチャンクの不正、I/O の失敗。
    pub fn finish(mut self) -> Result<R, Error> {
        if let Some((padding, mut walk)) = self.rest {
            let sound = u64::from(self.remaining) * u64::from(self.spec.bits / 8);
            read_past(&mut self.input, 0, sound + u64::from(padding))?;
            // 形式は、もう 1 度は現れない。
            walk.spec = Some(self.spec);
            if walk.data(&mut self.input, read_past)?.is_some() {
                return Err(Error::Invalid);
            }
        }
        Ok(self.input)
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
