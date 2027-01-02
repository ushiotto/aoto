//! 曲のテンポで鳴らす試し聞き: 拍は曲の拍に乗り、高さは変わらない。合わせられない音は、ふつうに読んだものと 1 ビットも違わない。

use std::path::PathBuf;
use std::sync::Arc;

use aoto_cases::Shape;
use aoto_ipc::NoTempo;
use aoto_pcm::Loader;

use super::*;

const RATE: u32 = 48_000;

/// 受け取った音。`most` フレームを超えたら、続けないと言う。
struct Ears {
    rate: u32,
    starts: usize,
    frames: Vec<[f32; 2]>,
    most: usize,
}

impl Ears {
    const fn new() -> Self {
        Self {
            rate: 0,
            starts: 0,
            frames: Vec::new(),
            most: usize::MAX,
        }
    }
}

impl Listener for Ears {
    fn start(&mut self, rate: u32) -> bool {
        (self.rate, self.starts) = (rate, self.starts + 1);
        true
    }

    fn hear(&mut self, frames: &[[f32; 2]]) -> bool {
        self.frames.extend_from_slice(frames);
        self.frames.len() <= self.most
    }
}

struct Shelfful(aoto_cases::Folder);

impl Shelfful {
    fn new(name: &str) -> Self {
        Self(aoto_cases::Folder::new(&format!("in-time-{name}")))
    }

    /// モノラル 16 ビットの音。
    fn sound(&self, name: &str, samples: impl Iterator<Item = i16>) -> PathBuf {
        let data: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
        let path = self.0.join(name);
        std::fs::write(&path, aoto_cases::wav(Shape::MONO, &data)).expect("write");
        path
    }
}

fn play(path: &Path) -> Play {
    let files: crate::jobs::Disk = Arc::new(aoto_file::Disk);
    Play::new(&files, path, None)
}

/// 止まっている、4/4 の曲。
fn beside(song: f64) -> Beside {
    Beside {
        tempo: bpm(song),
        beat: None,
        place: Beats::ZERO,
        bar: Beats::from_f64(4.0).expect("a bar"),
    }
}

fn bpm(value: f64) -> Bpm {
    Bpm::new(value).expect("a tempo")
}

/// 曲のテンポ `song` で鳴らす。返すのは、渡ったものと、言われた速さと、終わりまで渡したか。
fn heard(path: &Path, song: f64) -> (Ears, Vec<PreviewTempo>, bool) {
    let (mut ears, mut told) = (Ears::new(), Vec::new());
    let rate = SampleRate::new(RATE).expect("a rate");
    let whole = play(path)
        .run_in_time(
            (beside(song), rate),
            &mut |tempo, _| told.push(tempo),
            &mut ears,
        )
        .expect("read");
    (ears, told, whole)
}

fn plain(path: &Path) -> Ears {
    let mut ears = Ears::new();
    assert!(play(path).run(&mut ears).expect("read"));
    ears
}

fn bits(ears: &Ears) -> Vec<u32> {
    ears.frames
        .iter()
        .flatten()
        .map(|own| own.to_bits())
        .collect()
}

/// 150 BPM の打音を 32 拍。4 つに 1 つが強い。
fn clicks() -> impl Iterator<Item = i16> {
    (0..19_200 * 32).map(|frame| {
        let (beat, at) = (frame / 19_200, frame % 19_200);
        let size = if beat % 4 == 0 { 30_000 } else { 15_000 };
        if at < 480 && at / 24 % 2 == 0 {
            size
        } else {
            0
        }
    })
}

/// 途切れない 440 Hz。
#[expect(clippy::cast_possible_truncation, reason = "12,000 を超えない値")]
fn tone(frames: usize) -> impl Iterator<Item = i16> {
    (0..frames).map(|at| {
        let turn = at as f64 * 440.0 / f64::from(RATE);
        ((turn * std::f64::consts::TAU).sin() * 12_000.0) as i16
    })
}

fn onsets(ears: &Ears) -> Vec<f64> {
    let rate = SampleRate::new(ears.rate).expect("a rate");
    let mut loader = Loader::new(ears.frames.len() as u64, 2, rate).expect("room");
    let flat: Vec<f64> = ears
        .frames
        .iter()
        .flatten()
        .map(|own| f64::from(*own))
        .collect();
    loader.push(&flat);
    let pcm = loader.finish().expect("a sound");
    pcm.onsets().iter().map(|at| f64::from(*at)).collect()
}

#[test]
fn every_beat_lies_on_the_grid_of_the_song() {
    let shelf = Shelfful::new("grid");
    let path = shelf.sound("Loop.wav", clicks());
    for song in [100.0, 128.0, 174.0] {
        let (ears, told, whole) = heard(&path, song);
        assert!(whole);
        assert_eq!((ears.rate, ears.starts), (RATE, 1));
        let [PreviewTempo::Followed { from, by, song: at }] = told[..] else {
            panic!("{told:?}");
        };
        assert_eq!((by, at), (TempoSource::Estimate, bpm(song)));
        assert!((from.get() - 150.0).abs() < 0.1, "{from:?}");
        let beat = f64::from(RATE) * 60.0 / song;
        let hits = onsets(&ears);
        assert_eq!(hits.len(), 32, "{song}: どの拍も、1 度だけ鳴る");
        for (index, at) in hits.iter().enumerate() {
            let off = (at - index as f64 * beat).abs() * 1_000.0 / f64::from(RATE);
            assert!(off < 2.0, "{song}: 拍 {index} が {off} ms ずれた");
        }
        // 長さは 32 拍ちょうど。
        let beats = ears.frames.len() as f64 / beat;
        assert!((beats - 32.0).abs() < 0.03, "{song}: {beats} 拍");
    }
}

#[test]
fn the_pitch_and_the_size_stay() {
    let shelf = Shelfful::new("pitch");
    let path = shelf.sound("Tone 120bpm.wav", tone(RATE as usize * 4));
    for song in [90.0, 150.0] {
        let (ears, told, _) = heard(&path, song);
        let followed = PreviewTempo::Followed {
            from: bpm(120.0),
            by: TempoSource::Name,
            song: bpm(song),
        };
        assert_eq!(told, [followed]);
        // 端の、上げ下げするところを除く。
        let inside = &ears.frames[4_800..ears.frames.len() - 4_800];
        let rises = inside
            .windows(2)
            .filter(|two| two[0][0] < 0.0 && two[1][0] >= 0.0);
        let hz = rises.count() as f64 * f64::from(RATE) / inside.len() as f64;
        assert!((hz - 440.0).abs() < 3.0, "{song}: {hz} Hz");
        let power: f64 = inside.iter().map(|own| f64::from(own[0]).powi(2)).sum();
        let rms = (power / inside.len() as f64).sqrt();
        let wanted = 12_000.0 / 32_768.0 / 2.0_f64.sqrt();
        assert!((20.0 * (rms / wanted).log10()).abs() < 1.0, "{song}: {rms}");
    }
}

#[test]
fn a_sound_already_at_the_tempo_of_the_song_keeps_its_values() {
    let shelf = Shelfful::new("same");
    let path = shelf.sound("Loop 150bpm.wav", clicks());
    let (ears, told, whole) = heard(&path, 150.0);
    assert!(whole);
    assert!(
        matches!(told[..], [PreviewTempo::Followed { .. }]),
        "{told:?}"
    );
    assert_eq!(bits(&ears), bits(&plain(&path)));
}

/// 出力とレートの違う音も、ファイルのレートのまま渡す: 合わせるのは、ふつうの試し聞きと同じところ。
#[test]
fn a_sound_of_another_rate_at_the_tempo_of_the_song_keeps_its_rate() {
    let shelf = Shelfful::new("rate");
    let path = shelf.0.join("Loop 150bpm.wav");
    let data: Vec<u8> = clicks().flat_map(i16::to_le_bytes).collect();
    let shape = Shape {
        rate: 44_100,
        ..Shape::MONO
    };
    std::fs::write(&path, aoto_cases::wav(shape, &data)).expect("write");
    let (ears, _, _) = heard(&path, 150.0);
    assert_eq!(ears.rate, 44_100);
    assert_eq!(bits(&ears), bits(&plain(&path)));
}

/// 止めたら、もう何も渡さない。受け取る側が、まだ続けると言っていても。
#[test]
fn a_stop_before_the_first_block_hands_over_nothing() {
    let shelf = Shelfful::new("stop");
    let path = shelf.sound("Loop 150bpm.wav", clicks());
    let play = play(&path);
    let pulse = play.pulse();
    let mut ears = Ears::new();
    let rate = SampleRate::new(RATE).expect("a rate");
    let whole = play.run_in_time((beside(128.0), rate), &mut |_, _| pulse.cancel(), &mut ears);
    assert!(!whole.expect("read"));
    assert_eq!(ears.frames.len(), 0);
}

/// 作り直しているあいだも、答えている。答えないディスクとも、列がいっぱいで休んでいるのとも、取り違えない。
#[test]
fn rendering_in_the_tempo_of_the_song_is_work_and_not_a_rest() {
    struct Watch(Pulse, Vec<u64>);
    impl Listener for Watch {
        fn start(&mut self, _rate: u32) -> bool {
            true
        }
        fn hear(&mut self, _frames: &[[f32; 2]]) -> bool {
            self.1.push(self.0.answers());
            true
        }
    }
    let shelf = Shelfful::new("work");
    let play = play(&shelf.sound("Loop 150bpm.wav", clicks()));
    let pulse = play.pulse();
    let mut watch = Watch(pulse.clone(), Vec::new());
    let rate = SampleRate::new(RATE).expect("a rate");
    let whole = play.run_in_time((beside(128.0), rate), &mut |_, _| {}, &mut watch);
    assert!(whole.expect("read"));
    assert!(watch.1.len() > 10, "{} blocks", watch.1.len());
    assert!(watch.1.is_sorted_by(|before, after| before < after));
    assert_eq!(pulse.rests(), 0);
}

#[test]
fn a_sound_without_a_tempo_plays_as_it_is_and_says_why() {
    let shelf = Shelfful::new("none");
    let path = shelf.sound("Hit.wav", tone(4_800));
    let (ears, told, whole) = heard(&path, 128.0);
    assert!(whole);
    let why = OwnSpeed::NoTempo {
        why: NoTempo::TooShort,
    };
    assert_eq!(told, [PreviewTempo::Own { why }]);
    assert_eq!(bits(&ears), bits(&plain(&path)));
}

#[test]
fn a_sound_too_long_to_hold_plays_as_it_is_without_a_gap() {
    let shelf = Shelfful::new("long");
    let frames = usize::try_from(IN_TIME_BYTES / 8).expect("small") + 50_000;
    let path = shelf.sound(
        "Set 120bpm.wav",
        (0..frames).map(|at| i16::try_from(at % 997).expect("small")),
    );
    let (ears, told, whole) = heard(&path, 128.0);
    assert!(whole);
    let why = OwnSpeed::TooLong;
    assert_eq!(told, [PreviewTempo::Own { why }]);
    assert_eq!((ears.frames.len(), ears.starts), (frames, 1));
    assert!(bits(&ears) == bits(&plain(&path)), "途切れも、重なりもない");
}

/// 合わせて鳴らすのは 1,024 拍まで。置けるクリップの上限 (16,384 拍) より短い。
#[test]
fn a_sound_of_more_beats_than_it_renders_at_once_plays_as_it_is() {
    let shelf = Shelfful::new("beats");
    let told = |beats: u32| {
        let frames = beats * 60 * RATE / 400;
        let path = shelf.sound(
            &format!("Set {beats} 400bpm.wav"),
            (0..frames).map(|at| i16::try_from(at % 997).expect("small")),
        );
        heard(&path, 410.0).1
    };
    let why = OwnSpeed::TooLong;
    assert_eq!(told(1_030), [PreviewTempo::Own { why }]);
    assert!(matches!(told(1_000)[..], [PreviewTempo::Followed { .. }]));
}

#[test]
fn a_listener_that_has_enough_ends_it() {
    let shelf = Shelfful::new("enough");
    let path = shelf.sound("Loop.wav", clicks());
    for song in [128.0, 150.0] {
        let mut ears = Ears {
            most: 10_000,
            ..Ears::new()
        };
        let rate = SampleRate::new(RATE).expect("a rate");
        let ended = play(&path).run_in_time((beside(song), rate), &mut |_, _| {}, &mut ears);
        assert!(!ended.expect("read"), "{song}");
        assert!(ears.frames.len() < 20_000, "{song}: すぐにやめる");
    }
}

/// 弱起: 1 拍めの 1 つ前から始まる、150 BPM の太鼓。
#[expect(clippy::cast_possible_truncation, reason = "1.0 を超えない値")]
fn upbeat() -> impl Iterator<Item = i16> {
    let drums = aoto_cases::drums(RATE, 19_200, 9, 3);
    drums.into_iter().map(|own| (own * 30_000.0) as i16)
}

/// 言われた、はじめの拍のフレームと、鳴ったもの。
fn lead(path: &Path, song: Beside) -> (u64, Ears) {
    let (mut ears, mut leads) = (Ears::new(), Vec::new());
    let rate = SampleRate::new(RATE).expect("a rate");
    let whole = play(path).run_in_time((song, rate), &mut |_, lead| leads.push(lead), &mut ears);
    assert!(whole.expect("read"));
    assert_eq!(leads.len(), 1, "1 度だけ言う");
    (leads[0], ears)
}

fn waiting(song: f64) -> Beside {
    Beside {
        beat: Some(aoto_core::LaunchQuantize::Bar),
        ..beside(song)
    }
}

/// 弱起の音では、1 拍めが、言ったフレームで鳴る。名前にテンポがあっても同じ。
#[test]
fn the_first_beat_is_told_where_it_is_heard() {
    let shelf = Shelfful::new("upbeat");
    for name in ["Loop.wav", "Loop 150bpm.wav"] {
        let path = shelf.sound(name, upbeat());
        for song in [100.0, 150.0, 174.0] {
            let (told, ears) = lead(&path, waiting(song));
            let beat = f64::from(RATE) * 60.0 / song;
            let off = (told as f64 - beat).abs() * 1_000.0 / f64::from(RATE);
            assert!(off < 3.0, "{name}, {song}: {told}, {off} ms");
            let hits = onsets(&ears);
            let near = hits.iter().any(|hit| (hit - told as f64).abs() < 200.0);
            assert!(near, "{name}, {song}: {told} に打音がない: {hits:?}");
        }
    }
    // 頭が 1 拍めなら、頭から。
    let path = shelf.sound("Straight.wav", clicks());
    assert!(lead(&path, waiting(100.0)).0 < 150);
}

/// はじめの拍を信じられないときは、頭から鳴らす。
#[test]
fn a_first_beat_that_cannot_be_trusted_is_not_used() {
    let shelf = Shelfful::new("trust");
    let loops = shelf.sound("Loop.wav", upbeat());
    let short = Beside {
        bar: Beats::from_f64(0.9).expect("a bar"),
        ..waiting(100.0)
    };
    assert_eq!(lead(&loops, short).0, 0, "1 小節より後");
    let wrong = shelf.sound("Loop 97bpm.wav", upbeat());
    assert_eq!(lead(&wrong, waiting(100.0)).0, 0, "名前と合わない");
    let named = shelf.sound("Loop 150bpm.wav", upbeat());
    assert_eq!(lead(&named, beside(100.0)).0, 0, "待たないなら、推定しない");
}

/// ファイルのレートが出力と違っても、はじめの拍は、出力のフレームで言う。曲と同じテンポの音 (値のまま渡す) でも。
#[test]
fn the_first_beat_is_told_in_frames_of_the_output() {
    let shelf = Shelfful::new("upbeat-rate");
    let path = shelf.0.join("Loop 150bpm.wav");
    let drums = aoto_cases::drums(44_100, 17_640, 9, 3);
    let data: Vec<u8> = drums.iter().flat_map(|own| own.to_le_bytes()).collect();
    let shape = Shape {
        rate: 44_100,
        is_float: true,
        ..Shape::MONO
    };
    std::fs::write(&path, aoto_cases::wav(shape, &data)).expect("write");
    for song in [150.0, 100.0] {
        let beat = f64::from(RATE) * 60.0 / song;
        let (told, _) = lead(&path, waiting(song));
        assert!((told as f64 - beat).abs() < 150.0, "{song}: {told}");
    }
}

/// テンポがゆれる音の拍は、場所があっても使わない。
#[test]
fn the_first_beat_of_an_unsteady_sound_is_not_used() {
    let found = |steady| TempoEstimate::Known {
        bpm: bpm(150.0),
        half: bpm(75.0),
        double: bpm(300.0),
        first_frame: Some(19_200),
        steady,
    };
    let bar = beside(150.0).bar;
    assert_eq!(first_beat(&found(true), bpm(150.0), RATE, bar), Some(1.0));
    assert_eq!(first_beat(&found(false), bpm(150.0), RATE, bar), None);
}

/// 弱起は、小節がどれだけ長くても、32 拍まで。
#[test]
fn a_pickup_is_never_longer_than_32_beats() {
    let bar = Beats::from_f64(256.0).expect("a bar");
    let found = |beats: u64| TempoEstimate::Known {
        bpm: bpm(150.0),
        half: bpm(75.0),
        double: bpm(300.0),
        first_frame: Some(beats * 19_200),
        steady: true,
    };
    let beats = |beats| first_beat(&found(beats), bpm(150.0), RATE, bar);
    assert_eq!((beats(32), beats(33)), (Some(32.0), None));
}
