#![cfg(test)]
use aoto_audiofile::{Error, Format, WavReader, WavWriter};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use proptest::prelude::*;
use std::io::{Cursor, Read};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn encode(samples: &[f32], channels: u16, rate: u32, format: Format) -> Vec<u8> {
    let mut w = WavWriter::new(Cursor::new(Vec::new()), channels, rate, format).unwrap();
    for block in samples.chunks(127 * usize::from(channels)) {
        w.write(block).unwrap();
    }
    w.finish().unwrap().into_inner()
}

type Heard = Option<(u16, u32, Vec<u64>)>;

/// 音を最後まで読んで、`finish` まで通ったものだけ。
fn heard<R: Read, T>(
    opened: Result<WavReader<R>, Error>,
    finish: impl Fn(WavReader<R>) -> Result<T, Error>,
) -> Heard {
    let mut reader = opened.ok()?;
    let mut samples = Vec::new();
    let mut block = [0.0; 31];
    loop {
        let read = reader.read(&mut block).ok()?;
        if read == 0 {
            break;
        }
        samples.extend(block[..read].iter().map(|x| x.to_bits()));
    }
    let shape = (reader.channels(), reader.sample_rate());
    finish(reader).ok()?;
    Some((shape.0, shape.1, samples))
}

/// 戻れない入力から読む。
fn forward(input: &[u8]) -> Heard {
    heard(WavReader::forward(input), WavReader::finish)
}

/// 音の前後にチャンクがあるファイル。
#[test]
fn a_file_is_read_forward_to_the_end_of_its_chunks() {
    let plain = encode(&[0.5, -0.25, 1.0], 1, 48_000, Format::I24);
    let chunk = |id: &[u8; 4], body: &[u8]| {
        let size = u32::try_from(body.len()).unwrap().to_le_bytes();
        let pad = vec![0; body.len() % 2];
        [id.as_slice(), &size, body, &pad].concat()
    };
    let file = |chunks: &[Vec<u8>]| {
        let body = [b"WAVE".to_vec(), chunks.concat()].concat();
        chunk(b"RIFF", &body)
    };
    let (format, sound) = (
        chunk(b"fmt ", &plain[20..36]),
        chunk(b"data", &plain[44..53]),
    );
    let list = || chunk(b"LIST", b"abc");
    let good = file(&[
        list(),
        format.clone(),
        list(),
        sound.clone(),
        list(),
        list(),
    ]);
    let sounding = forward(&good).expect("valid");
    assert_eq!(
        sounding,
        heard(WavReader::new(Cursor::new(&good)), Ok).unwrap()
    );
    assert_eq!(sounding.2.len(), 3);
    // 音の途中でやめても、終わりまで確かめて、入力の続きを返す。
    let longer = [good.as_slice(), b"tail"].concat();
    let mut reader = WavReader::forward(longer.as_slice()).unwrap();
    assert_eq!(reader.read(&mut [0.0]).unwrap(), 1);
    assert_eq!(reader.finish().unwrap(), b"tail");
    for bad in [
        file(&[sound.clone(), format.clone()]),
        file(&[format.clone(), format.clone(), sound.clone()]),
        file(&[format.clone(), sound.clone(), sound.clone()]),
        file(&[format.clone(), sound.clone(), format.clone()]),
        file(&[format.clone(), sound.clone(), b"LIST".to_vec()]),
        file(&[format.clone(), list()]),
        good[..good.len() - 1].to_vec(),
    ] {
        assert_eq!(forward(&bad), None);
        assert!(WavReader::new(Cursor::new(&bad)).is_err());
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn round_trip(
        channels in 1u16..=16,
        rate in 1u32..=768_000,
        frames in prop_oneof![Just(0usize), 1usize..4099],
        format in prop_oneof![Just(Format::F32), Just(Format::I24), Just(Format::I16)],
        values in prop::collection::vec(-1f32..=1., 1..128),
    ) {
        let samples: Vec<_> = values.iter().cycle().take(frames * usize::from(channels))
            .map(|x| if matches!(format, Format::F32) { x * 4. } else { *x }).collect();
        let data=encode(&samples,channels,rate,format);
        let mut r=WavReader::new(Cursor::new(data)).unwrap();
        prop_assert_eq!((r.channels(),r.sample_rate()),(channels,rate));
        let mut out=vec![0.;samples.len()];
        for chunk in out.chunks_mut(113){prop_assert_eq!(r.read(chunk).unwrap(),chunk.len());}
        prop_assert_eq!(r.read(&mut [0.]).unwrap(),0);
        for (s,y) in samples.into_iter().zip(out){
            let x=f64::from(s);
            match format{
                Format::F32=>prop_assert_eq!(x.to_bits(),y.to_bits()),
                Format::I16=>prop_assert!((x-y).abs()<=1./32768.),
                Format::I24=>prop_assert!((x-y).abs()<=1./8_388_608.),
            }
        }
    }

    #[test]
    fn arbitrary_bytes_and_mutated_headers_never_allocate(
        data in prop::collection::vec(any::<u8>(), 0..1024),
        offset in 0usize..48,
    ) {
        let mut wav=encode(&[2.],1,48000,Format::F32);
        for (b,value) in wav.iter_mut().skip(offset).zip(&data){*b = *value;}
        for input in [&data,&wav] {
            // 頭から順に読んでも、行き来して読んでも、受け付けるものと、読める音は同じ。
            prop_assert_eq!(heard(WavReader::new(Cursor::new(input)), Ok), forward(input));
            assert_no_alloc(||{
                if let Ok(mut r)=WavReader::new(Cursor::new(input)){
                    let mut count=0;
                    while let Ok(n)=r.read(&mut [0.;31]){
                        if n==0 {break}
                        count+=n;
                        assert!(count<=input.len());
                    }
                }
            });
        }
    }
}

#[test]
fn no_allocations_while_writing() {
    let path = std::env::temp_dir().join(format!("aoto-memory-{}.wav", std::process::id()));
    let file = std::fs::File::create_new(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let mut w = WavWriter::new(file, 1, 48000, Format::I24)
        .unwrap()
        .with_dither();
    assert_no_alloc(|| {
        for _ in 0..4096 {
            w.write(&[0.; 128]).unwrap();
        }
    });
    assert_eq!(
        w.finish().unwrap().metadata().unwrap().len(),
        44 + 4096 * 128 * 3
    );
}

#[test]
fn reads_extra_formats_and_skips_padded_chunks() {
    for (tag, bits, payload, expected) in [
        (1u16, 8u16, vec![0, 255], -1.),
        (1, 32, i32::MIN.to_le_bytes().to_vec(), -1.),
        (
            3,
            64,
            2.123_456_789f64.to_le_bytes().to_vec(),
            2.123_456_789,
        ),
    ] {
        for extended in [true, false] {
            let mut wav = b"RIFF....WAVEJUNK\x01\0\0\0x\0fmt ".to_vec();
            wav.extend(if extended { 40u32 } else { 16 }.to_le_bytes());
            wav.extend(if extended { 0xfffe } else { tag }.to_le_bytes());
            wav.extend(1u16.to_le_bytes());
            wav.extend(48000u32.to_le_bytes());
            wav.extend((48000 * u32::from(bits / 8)).to_le_bytes());
            wav.extend((bits / 8).to_le_bytes());
            wav.extend(bits.to_le_bytes());
            if extended {
                wav.extend(22u16.to_le_bytes());
                wav.extend(bits.to_le_bytes());
                wav.extend(4u32.to_le_bytes());
                wav.extend(tag.to_le_bytes());
                wav.extend([0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
            }
            wav.extend(b"data");
            wav.extend(u32::try_from(payload.len()).unwrap().to_le_bytes());
            wav.extend(&payload);
            let size = u32::try_from(wav.len() - 8).unwrap();
            wav[4..8].copy_from_slice(&size.to_le_bytes());
            let mut r = WavReader::new(Cursor::new(&wav)).unwrap();
            let mut x = [0.];
            assert_eq!(r.read(&mut x).unwrap(), 1);
            assert_eq!(x, [expected]);
            wav.pop();
            assert!(matches!(
                WavReader::new(Cursor::new(wav)),
                Err(Error::Invalid)
            ));
        }
    }
}

#[test]
fn odd_pcm_and_float_overload() {
    for format in [Format::F32, Format::I24, Format::I16] {
        let wav = encode(&[-2., -0., 2.], 1, 48000, format);
        assert_eq!(wav.len() % 2, 0);
        let mut r = WavReader::new(Cursor::new(wav)).unwrap();
        let mut x = [0.; 3];
        assert_eq!(r.read(&mut x).unwrap(), 3);
        match format {
            Format::F32 => assert_eq!(x.map(f64::to_bits), [-2., -0., 2.].map(f64::to_bits)),
            Format::I24 => assert_eq!(x, [-1., 0., 1. - 1. / 8_388_608.]),
            Format::I16 => assert_eq!(x, [-1., 0., 1. - 1. / 32768.]),
        }
    }
}

#[test]
fn tpdf_on_silence_is_centered_and_spans_one_lsb_each_way() {
    let mut writer = WavWriter::new(Cursor::new(Vec::new()), 1, 48_000, Format::I16)
        .unwrap()
        .with_dither();
    for _ in 0..16 {
        writer.write(&[0.; 1024]).unwrap();
    }
    let mut reader = WavReader::new(writer.finish().unwrap()).unwrap();
    let mut samples = vec![0.; 16_384];
    assert_eq!(reader.read(&mut samples).unwrap(), samples.len());
    // 一様乱数の差が ±0.5 を超える確率はそれぞれ 1/8。
    for sign in [-1., 1.] {
        let n = samples.iter().filter(|&&x| x == sign / 32768.).count();
        assert!((1800..2300).contains(&n));
    }
    assert!(samples.iter().all(|x| x.abs() <= 1. / 32768.));
}

/// 番号の違う雑音は、足しても、そろって大きくならない (相関がほぼ 0)。0 番は、番号を選ばないときと同じ。
#[test]
fn the_noises_of_two_streams_do_not_add_up_in_step() {
    const LENGTH: usize = 65_536;
    let noise = |stream: Option<u32>| {
        let writer = WavWriter::new(Cursor::new(Vec::new()), 1, 48_000, Format::I16).unwrap();
        let mut writer = match stream {
            Some(stream) => writer.with_dither_stream(stream),
            None => writer.with_dither(),
        };
        writer.write(&vec![0.; LENGTH]).unwrap();
        let mut reader = WavReader::new(writer.finish().unwrap()).unwrap();
        let mut samples = vec![0.; LENGTH];
        assert_eq!(reader.read(&mut samples).unwrap(), LENGTH);
        samples
    };
    assert_eq!(noise(None), noise(Some(0)));
    let all: Vec<_> = (0..65).map(|stream| noise(Some(stream))).collect();
    let product = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    for (at, one) in all.iter().enumerate() {
        for other in &all[at + 1..] {
            let own = product(one, other) / product(one, one);
            // 独立なら、標準偏差は 1/256。
            assert!(own.abs() < 6.0 / 256.0, "{at}: {own}");
        }
    }
}
