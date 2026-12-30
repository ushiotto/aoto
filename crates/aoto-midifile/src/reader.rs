use crate::{validate, Error, Event, Format, Kind, MidiFile, TimeSignature, Track};
use std::io::Read;

/// 読める大きさの上限 (バイト)。
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

// 入力と出力の Vec の拡張を全てここで数える。再確保前の領域も累計に含める。
struct Budget(usize);
impl Budget {
    fn grow<T>(&mut self, v: &mut Vec<T>, extra: usize) -> Result<(), Error> {
        let need = v.len().checked_add(extra).ok_or(Error::TooLarge)?;
        if need > v.capacity() {
            let target = need.max(v.capacity() * 2).max(4);
            let bytes = target * size_of::<T>();
            self.0 = self.0.checked_sub(bytes).ok_or(Error::TooLarge)?;
            v.try_reserve_exact(target - v.len())
                .map_err(|_| Error::TooLarge)?;
        }
        Ok(())
    }
}

fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8], Error> {
    let (head, rest) = s.split_at_checked(n).ok_or(Error::Truncated)?;
    *s = rest;
    Ok(head)
}
fn bytes<const N: usize>(s: &mut &[u8]) -> Result<[u8; N], Error> {
    take(s, N)?.try_into().map_err(|_| Error::Truncated)
}
fn byte(s: &mut &[u8]) -> Result<u8, Error> {
    let [b] = bytes(s)?;
    Ok(b)
}
fn data(s: &mut &[u8]) -> Result<u8, Error> {
    let b = byte(s)?;
    if b >= 128 {
        return Err(Error::Invalid);
    }
    Ok(b)
}
fn vlq(s: &mut &[u8]) -> Result<u32, Error> {
    let mut value = 0;
    for _ in 0..4 {
        let b = byte(s)?;
        value = (value << 7) | u32::from(b & 127);
        if b < 128 {
            return Ok(value);
        }
    }
    Err(Error::Invalid)
}
fn payload<'a>(s: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    let len = vlq(s)?;
    take(s, len as usize)
}
fn chunk<'a>(s: &mut &'a [u8], id: [u8; 4]) -> Result<&'a [u8], Error> {
    if take(s, 4)? != id {
        return Err(Error::Invalid);
    }
    let len = u32::from_be_bytes(bytes(s)?);
    take(s, len as usize)
}

fn channel_event(s: &mut &[u8], status: u8) -> Result<Kind, Error> {
    let channel = status & 15;
    let first = data(s)?;
    if matches!(status, 0xc0..=0xdf) {
        return Ok(Kind::Channel {
            status,
            first,
            second: None,
        });
    }
    let second = data(s)?;
    Ok(match status {
        0x90..=0x9f if second != 0 => Kind::NoteOn {
            channel,
            key: first,
            velocity: second,
        },
        0x80..=0x9f => Kind::NoteOff {
            channel,
            key: first,
            velocity: second,
        },
        _ => Kind::Channel {
            status,
            first,
            second: Some(second),
        },
    })
}

fn track(mut s: &[u8], budget: &mut Budget) -> Result<Track, Error> {
    let mut events = Vec::new();
    let mut tick = 0u64;
    let mut running = None;
    while !s.is_empty() {
        tick += u64::from(vlq(&mut s)?);
        let status = if s.first().is_some_and(|b| *b < 128) {
            running.ok_or(Error::Invalid)?
        } else {
            byte(&mut s)?
        };
        running = (status < 0xf0).then_some(status);
        let kind = match status {
            0x80..=0xef => channel_event(&mut s, status)?,
            0xf0 | 0xf7 => {
                payload(&mut s)?;
                continue;
            }
            0xff => {
                let ty = data(&mut s)?;
                match (ty, payload(&mut s)?) {
                    (0x2f, []) if s.is_empty() => {
                        return Ok(Track {
                            events,
                            end_tick: tick,
                        })
                    }
                    (0x03, name) => {
                        let mut raw = Vec::new();
                        budget.grow(&mut raw, name.len())?;
                        raw.extend_from_slice(name);
                        Kind::TrackName(raw)
                    }
                    (0x51, &[a, b, c]) => {
                        let tempo = u32::from_be_bytes([0, a, b, c]);
                        if tempo == 0 {
                            return Err(Error::Invalid);
                        }
                        Kind::Tempo(tempo)
                    }
                    (
                        0x58,
                        &[numerator, denominator_power, clocks_per_click, thirty_seconds_per_quarter],
                    ) if numerator != 0 => Kind::TimeSignature(TimeSignature {
                        numerator,
                        denominator_power,
                        clocks_per_click,
                        thirty_seconds_per_quarter,
                    }),
                    (0x2f | 0x51 | 0x58, _) => return Err(Error::Invalid),
                    _ => continue,
                }
            }
            _ => return Err(Error::Invalid),
        };
        budget.grow(&mut events, 1)?;
        events.push(Event { tick, kind });
    }
    Err(Error::Invalid)
}

/// 最大 16 MiB の SMF を読む。再確保を含む領域要求の累計は 256 MiB まで。
/// # Errors
/// 未対応の形式、不正なチャンク・イベント、上限超過、読み込み失敗を返す。
pub fn read(input: impl Read) -> Result<MidiFile, Error> {
    decode(input, &mut Budget(256 * 1024 * 1024))
}

fn decode(mut input: impl Read, budget: &mut Budget) -> Result<MidiFile, Error> {
    let mut buf = Vec::new();
    let mut block = [0; 8192];
    loop {
        let n = match input.read(&mut block) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if n == 0 {
            break;
        }
        if n > MAX_BYTES - buf.len() {
            return Err(Error::TooLarge);
        }
        budget.grow(&mut buf, n)?;
        buf.extend_from_slice(block.get(..n).ok_or(Error::Invalid)?);
    }
    let mut s = buf.as_slice();
    let mut header = chunk(&mut s, *b"MThd")?;
    let format = match u16::from_be_bytes(bytes(&mut header)?) {
        0 => Format::Single,
        1 => Format::Parallel,
        2 => return Err(Error::Unsupported),
        _ => return Err(Error::Invalid),
    };
    let count = u16::from_be_bytes(bytes(&mut header)?);
    let ppq = u16::from_be_bytes(bytes(&mut header)?);
    validate(format, count, ppq)?;
    let mut tracks = Vec::new();
    for _ in 0..count {
        let t = track(chunk(&mut s, *b"MTrk")?, budget)?;
        budget.grow(&mut tracks, 1)?;
        tracks.push(t);
    }
    if !s.is_empty() {
        return Err(Error::Invalid);
    }
    Ok(MidiFile {
        format,
        ppq,
        tracks,
    })
}

#[cfg(test)]
pub(super) fn check_bound(input: &[u8]) {
    let mut budget = Budget(256 * 1024 * 1024);
    let before = budget.0;
    let result = decode(input, &mut budget);
    assert!(!matches!(result, Err(Error::TooLarge)));
    assert!(before - budget.0 <= 128 * input.len() + 512);
}
