use crate::{validate, Error, Format, Kind, MidiFile, Track};
use std::io::Write;

fn vlq(out: &mut Vec<u8>, value: u64) -> Result<(), Error> {
    if value > 0x0fff_ffff {
        return Err(Error::TooLarge);
    }
    for shift in [21, 14, 7, 0] {
        if shift == 0 || value >> shift != 0 {
            let group = u8::try_from((value >> shift) & 127).map_err(|_| Error::Invalid)?;
            out.push(if shift == 0 { group } else { group | 128 });
        }
    }
    Ok(())
}

fn channel(kind: &Kind) -> Result<(u8, u8, Option<u8>), Error> {
    let (status, a, b) = match *kind {
        Kind::NoteOn {
            channel,
            key,
            velocity,
        } if channel < 16 && velocity != 0 => (0x90 | channel, key, Some(velocity)),
        Kind::NoteOff {
            channel,
            key,
            velocity,
        } if channel < 16 => (0x80 | channel, key, Some(velocity)),
        Kind::Channel {
            status,
            first,
            second,
        } if matches!((status, second), (0xa0..=0xbf | 0xe0..=0xef, Some(_)) | (0xc0..=0xdf, None)) => {
            (status, first, second)
        }
        _ => return Err(Error::Invalid),
    };
    if a >= 128 || b.is_some_and(|v| v >= 128) {
        return Err(Error::Invalid);
    }
    Ok((status, a, b))
}

fn encode(track: &Track, compress: bool) -> Result<Vec<u8>, Error> {
    let mut last = 0;
    let mut running = None;
    let mut out = Vec::new();
    for event in &track.events {
        vlq(
            &mut out,
            event.tick.checked_sub(last).ok_or(Error::Invalid)?,
        )?;
        last = event.tick;
        match &event.kind {
            Kind::TrackName(name) => {
                out.extend([0xff, 3]);
                vlq(&mut out, name.len() as u64)?;
                out.extend_from_slice(name);
            }
            Kind::Tempo(t @ 1..=0xff_ffff) => {
                let [_, a, b, c] = t.to_be_bytes();
                out.extend([0xff, 0x51, 3, a, b, c]);
            }
            Kind::TimeSignature(t) if t.numerator != 0 => {
                out.extend([
                    0xff,
                    0x58,
                    4,
                    t.numerator,
                    t.denominator_power,
                    t.clocks_per_click,
                    t.thirty_seconds_per_quarter,
                ]);
            }
            kind => {
                let (status, a, b) = channel(kind)?;
                if !compress || running != Some(status) {
                    out.push(status);
                }
                out.push(a);
                out.extend(b);
                running = Some(status);
                continue;
            }
        }
        running = None;
    }
    vlq(
        &mut out,
        track.end_tick.checked_sub(last).ok_or(Error::Invalid)?,
    )?;
    out.extend([0xff, 0x2f, 0]);
    Ok(out)
}

/// 同じ tick 内の記録順を保ち、指定時はランニングステータスを使う。
/// # Errors
/// 値域外のデータ、順序違反、4 バイトを超えるデルタ、書き込み失敗を返す。
/// ベロシティ 0 の発音は `NoteOff` として渡す。
pub fn write(mut output: impl Write, file: &MidiFile, running_status: bool) -> Result<(), Error> {
    let count = u16::try_from(file.tracks.len()).map_err(|_| Error::TooLarge)?;
    validate(file.format, count, file.ppq)?;
    output.write_all(b"MThd\0\0\0\x06")?;
    output.write_all(&u16::from(file.format == Format::Parallel).to_be_bytes())?;
    output.write_all(&count.to_be_bytes())?;
    output.write_all(&file.ppq.to_be_bytes())?;
    for track in &file.tracks {
        let buf = encode(track, running_status)?;
        let len = u32::try_from(buf.len()).map_err(|_| Error::TooLarge)?;
        output.write_all(b"MTrk")?;
        output.write_all(&len.to_be_bytes())?;
        output.write_all(&buf)?;
    }
    Ok(())
}
