//! 取り込む前の音を、頭から順に読んで渡す (試し聞き)。
//!
//! 持つのは、ひとかたまりだけ: 使うメモリも、最初の音が渡るまでの時間も、ファイルの長さによらない。どれだけ先まで読むかは、
//! 受け取る側が決める ([`Listener::hear`] が返るまで、次は読まない)。中身の指紋は計算しない: 索引で見つけたときのしるしと比べる。

use std::ops::Range;
use std::path::Path;

use aoto_audiofile::WavReader;

use super::Token;
use crate::assets::Original;
use crate::{AssetError, FileError, Files, Progress};

/// 1 度に渡すフレーム数。
const BLOCK: usize = 1_024;
/// 渡す値の大きさの上限。32-bit float で足し合わせても、あふれない。
const LARGEST: f64 = 1e30;

/// 読んだ音を受け取るもの。どちらも、続けるなら `true` を返す。
pub trait Listener {
    /// 音のサンプリングレート。はじめに 1 度だけ呼ばれる。
    fn start(&mut self, rate: u32) -> bool;

    /// 続きの音 (左、右)。モノラルは両方に同じもの。値はファイルのままで、0 dBFS (1.0) を超えることがある。数でない値は 0。
    fn hear(&mut self, frames: &[[f32; 2]]) -> bool;
}

/// 音 `path` を、終わりまで `listener` に渡す。`seen` があれば、いまもそのしるしのファイルのときだけ。
/// `only` があれば、そのフレームだけを渡す (その前は、読まずに飛ばす)。音より後ろは、ないものとする。
/// 返すのは、終わりまで渡したか: `listener` が続けないと言ったら `false`。
///
/// # Errors
///
/// 音がない・変わった・手元にない・読めないとき、読んでいるあいだに変わったとき、やめると言われたとき。それまでに渡した音は、
/// 渡したまま。
pub fn hear<F: Files + ?Sized>(
    files: &F,
    progress: &Progress,
    path: &Path,
    seen: Option<&Token>,
    only: Option<Range<u64>>,
    listener: &mut dyn Listener,
) -> Result<bool, FileError> {
    let sound = match seen {
        Some(seen) => Original::listed(progress, path, seen),
        None => Original::open(progress, path),
    }?;
    let (channels, rate, _) = sound.shape();
    if !listener.start(rate) {
        return Ok(false);
    }
    let part = progress.part(sound.length());
    let reader = sound.reader(files, &part)?;
    let (mut wav, mut left) = match only {
        None => (sound.check(WavReader::forward(reader))?, u64::MAX),
        Some(only) => {
            let mut wav = sound.check(WavReader::new(reader))?;
            sound.check(wav.skip(only.start))?;
            (wav, only.end.saturating_sub(only.start))
        }
    };
    let mut values = vec![0.0; BLOCK * usize::from(channels)];
    let mut frames = Vec::with_capacity(BLOCK);
    loop {
        let now = usize::try_from(left).unwrap_or(BLOCK).min(BLOCK);
        let room = values.get_mut(..now * usize::from(channels));
        let read = sound.check(wav.read(room.unwrap_or_default()))?;
        left -= now as u64;
        if read == 0 {
            // 音のあとのチャンクは、鳴らすものを変えない。
            return Ok(true);
        }
        frames.clear();
        let whole = values.get(..read).unwrap_or_default();
        frames.extend(whole.chunks_exact(usize::from(channels)).map(stereo));
        if !listener.hear(&frames) {
            return Ok(false);
        }
    }
}

fn stereo(frame: &[f64]) -> [f32; 2] {
    let left = frame.first().copied().unwrap_or(0.0);
    let right = frame.get(1).copied().unwrap_or(left);
    [left, right].map(clean)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "鳴らす値は 32-bit float で持つ"
)]
fn clean(value: f64) -> f32 {
    if value.is_finite() {
        value.clamp(-LARGEST, LARGEST) as f32
    } else {
        0.0
    }
}

impl Original {
    /// 読んだ結果 `read` を、開いたファイルが変わっていないときだけ通す。変わったための失敗を、音のせいにしない。
    fn check<T>(&self, read: Result<T, aoto_audiofile::Error>) -> Result<T, FileError> {
        let path = self.path();
        if !self.is_untouched().map_err(FileError::io(path))? {
            return Err(AssetError::SoundChanged {
                path: path.to_owned(),
            }
            .into());
        }
        read.map_err(|error| match error {
            aoto_audiofile::Error::Io(error)
                if error.kind() != std::io::ErrorKind::UnexpectedEof =>
            {
                FileError::io(path)(error)
            }
            _ => AssetError::Broken {
                path: path.to_owned(),
            }
            .into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::Disk;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("aoto-hear-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("dir");
            Self(dir)
        }

        /// 32-bit float の音。
        fn sound(&self, channels: u16, values: &[f32]) -> PathBuf {
            let path = self.0.join("a.wav");
            std::fs::write(&path, wav(channels, values)).expect("wav");
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wav(channels: u16, values: &[f32]) -> Vec<u8> {
        let bytes = u32::try_from(values.len() * 4).expect("short");
        let format = aoto_audiofile::Format::F32;
        let mut out = aoto_audiofile::header(channels, 48_000, format, bytes).expect("a header");
        out.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        out
    }

    /// 受け取ったものをすべて持つ。`then` は、ひとかたまりごとに、続けるかを決める。
    struct Ear<F> {
        rate: u32,
        heard: Vec<[f32; 2]>,
        then: F,
    }

    impl<F: FnMut() -> bool> Listener for Ear<F> {
        fn start(&mut self, rate: u32) -> bool {
            self.rate = rate;
            true
        }

        fn hear(&mut self, frames: &[[f32; 2]]) -> bool {
            self.heard.extend(frames);
            (self.then)()
        }
    }

    fn ear<F: FnMut() -> bool>(then: F) -> Ear<F> {
        Ear {
            rate: 0,
            heard: Vec::new(),
            then,
        }
    }

    #[test]
    fn every_value_arrives_in_order_and_what_is_not_a_number_is_silence() {
        let folder = Folder::new("order");
        let mut values: Vec<f32> = (0..5_001).map(|n| n as f32 - 2_000.0).collect();
        values[7] = f32::NAN;
        values[4_000] = f32::NEG_INFINITY;
        let path = folder.sound(1, &values);
        let mut mono = ear(|| true);
        let progress = Progress::default();
        let whole = hear(&Disk, &progress, &path, None, None, &mut mono).expect("heard");
        assert!(whole);
        assert_eq!(mono.rate, 48_000);
        (values[7], values[4_000]) = (0.0, 0.0);
        let wanted: Vec<_> = values.iter().map(|value| [*value; 2]).collect();
        assert_eq!(mono.heard, wanted);

        let path = folder.sound(2, &values[..5_000]);
        let mut stereo = ear(|| true);
        hear(&Disk, &progress, &path, None, None, &mut stereo).expect("heard");
        assert_eq!(stereo.heard.as_flattened(), &values[..5_000]);
    }

    #[test]
    fn a_listener_that_has_enough_is_read_no_further() {
        let folder = Folder::new("enough");
        let path = folder.sound(1, &vec![0.5; 10_000]);
        let mut ear = ear(|| false);
        let whole = hear(&Disk, &Progress::default(), &path, None, None, &mut ear);
        assert!(!whole.expect("stopped"));
        assert_eq!(ear.heard.len(), BLOCK);
    }

    #[test]
    fn a_file_that_changes_or_is_cancelled_or_ends_early_is_said() {
        let folder = Folder::new("changed");
        let path = folder.sound(1, &vec![0.5; 10_000]);
        let progress = Progress::default();
        let mut rewriting = ear(|| std::fs::write(&path, wav(1, &[0.25; 10])).is_ok());
        let changed = hear(&Disk, &progress, &path, None, None, &mut rewriting);
        assert!(matches!(
            changed,
            Err(FileError::Asset(AssetError::SoundChanged { .. }))
        ));
        assert_eq!(rewriting.heard.len(), BLOCK);

        let path = folder.sound(1, &vec![0.5; 100_000]);
        let mut cancelling = ear(|| progress.cancel());
        assert!(hear(&Disk, &progress, &path, None, None, &mut cancelling).is_err());
        assert!(cancelling.heard.len() < 100_000);

        let mut cut = wav(1, &vec![0.5; 10_000]);
        cut.truncate(20_000);
        std::fs::write(&path, cut).expect("cut");
        let broken = hear(
            &Disk,
            &Progress::default(),
            &path,
            None,
            None,
            &mut ear(|| true),
        );
        assert!(matches!(
            broken,
            Err(FileError::Asset(AssetError::Broken { .. }))
        ));
    }

    #[test]
    fn only_the_file_that_was_seen_is_heard() {
        let folder = Folder::new("seen");
        let path = folder.sound(1, &[0.5; 10]);
        let mut ear = ear(|| true);
        let seen = Token::from("0");
        let heard = hear(
            &Disk,
            &Progress::default(),
            &path,
            Some(&seen),
            None,
            &mut ear,
        );
        assert!(matches!(
            heard,
            Err(FileError::Asset(AssetError::SoundChanged { .. }))
        ));
        assert_eq!(ear.heard, [[0.0; 2]; 0]);
    }

    /// 一部だけなら、そこから、そこまで。はみ出したぶんは、ない。
    #[test]
    fn a_part_is_exactly_its_frames() {
        let folder = Folder::new("part");
        let values: Vec<f32> = (0_u16..5_000).flat_map(|at| [f32::from(at), 0.5]).collect();
        let path = folder.sound(2, &values);
        for (start, end) in [
            (0, 1),
            (0, 5_000),
            (1_023, 1_025),
            (3_000, 5_000),
            (4_999, 9_000),
            (7_000, 9_000),
            (9, 9),
        ] {
            let mut part = ear(|| true);
            let only = Some(start..end);
            let progress = Progress::default();
            assert!(hear(&Disk, &progress, &path, None, only, &mut part).expect("heard"));
            let wanted: Vec<[f32; 2]> = (start..end.min(5_000))
                .map(|at| [f32::from(u16::try_from(at).expect("small")), 0.5])
                .collect();
            assert_eq!(part.heard, wanted, "{start}..{end}");
        }
    }
}
