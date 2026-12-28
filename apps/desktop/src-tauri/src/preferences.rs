//! アプリの設定ファイル。音声の設定 ([`AudioSettings`])、使う MIDI の入力 ([`MidiInputs`])、試し聞きの設定 ([`PreviewSettings`])。
//!
//! 置き場所は、利用者の設定フォルダの `preferences.json` (macOS では
//! `~/Library/Application Support/dev.aoto.app/preferences.json`。`AOTO_PREFERENCES` で別のファイルを指せる)。
//! プロジェクトファイルとは別のもの: プロジェクトにも Undo の履歴にも、ここの中身は入らない。
//!
//! ```json
//! {"format":"aoto-preferences","version":1,"audio":{"device":"default","sample_rate":"default","buffer":"default","pair":"1/2"}}
//! ```
//!
//! - **読めなくても、起動は止めない。** ファイルがなければ既定の設定。壊れている・知らない版・知らない項目があるときも
//!   既定の設定で始め、理由を返す ([`Loaded::warning`]。呼ぶ側が、状態の出来事として知らせる)。読めなかったファイルは、
//!   次に設定を書くまで、そのまま残す。
//! - **`pair` (左右を出す組) が無いファイルは、`1/2` と読む** (組を選べる前の aoto が書いたもの)。
//! - **`midi` が無いファイルは「すべて」、`preview` が無いファイルは既定と読む。** 既定のままなら書かない: 選ばないうちは、前の aoto も読める。
//! - **書くときは、途中で切れても前の中身が残るようにする。** 隣に新しく作ったファイルに書き、ディスクまで届けて
//!   (`sync_all`) から置き換え、フォルダもディスクまで届ける。
//! - **設定ファイルは、利用者だけが読み書きできる (0600)。** 書きかけのファイルは、作るときから 0600 で、必ず新しく作る
//!   (既にあるものを開かない: 誰かが置いたリンクの先を切り詰めない)。消すのは、自分で作った書きかけだけ。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use aoto_ipc::{AudioSettings, MidiInputs, PreviewSettings};
use serde::{Deserialize, Serialize};

/// ファイルの種類の名前。
const FORMAT: &str = "aoto-preferences";
/// いまの版。形を変えたら上げる (古い版を読む手順を足すまで、古いファイルは既定の設定に戻る)。
const VERSION: u32 = 1;

/// 書きかけのファイルの名前を、いくつまで試すか (`.<名前>.<プロセス番号>.<0 から>.tmp`)。
const TEMPORARY_NAMES: usize = 8;

/// ファイルの中身。知らない項目があれば読まない (読み飛ばすと、次に書いたときに黙って消える)。
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    format: String,
    version: u32,
    audio: AudioSettings,
    #[serde(default, skip_serializing_if = "is_default")]
    midi: MidiInputs,
    #[serde(default, skip_serializing_if = "is_default")]
    preview: PreviewSettings,
}

fn is_default<T: Default + PartialEq>(setting: &T) -> bool {
    *setting == T::default()
}

/// ファイルに残す設定。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    pub audio: AudioSettings,
    pub midi: MidiInputs,
    pub preview: PreviewSettings,
}

/// 読んだ設定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub settings: Settings,
    /// 読めなかった理由。そのとき `settings` は既定の設定。
    pub warning: Option<String>,
}

/// 設定ファイルの場所。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preferences {
    /// `None` なら、どこにも残さない (読めば既定の設定、書けば何もしない)。
    path: Option<PathBuf>,
}

impl Preferences {
    /// `path` のファイルに残す。
    #[must_use]
    pub const fn at(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    /// どこにも残さない (設定フォルダが分からないとき)。
    #[must_use]
    pub const fn nowhere() -> Self {
        Self { path: None }
    }

    /// 読む。読めなければ、既定の設定と、その理由。
    #[must_use]
    pub fn load(&self) -> Loaded {
        let defaults = |warning| Loaded {
            settings: Settings::default(),
            warning,
        };
        let Some(path) = &self.path else {
            return defaults(None);
        };
        let text = match fs::read(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return defaults(None),
            Err(error) => return defaults(Some(format!("{}: {error}", path.display()))),
        };
        match parse(&text) {
            Ok(settings) => Loaded {
                settings,
                warning: None,
            },
            Err(reason) => defaults(Some(format!("{}: {reason}", path.display()))),
        }
    }

    /// 書く。途中で失敗しても、前のファイルは残る。
    ///
    /// 隣に、利用者だけが読み書きできる (0600) 書きかけのファイルを**新しく**作って書き、ディスクまで届けてから、
    /// 置き換える。書きかけの名前に、すでに何かがあれば (前に落ちたときの残りか、ほかの誰かが置いたリンク)、それには
    /// 触らず、別の名前を試す: 既にあるものを開いて切り詰めることも、消すこともしない。消すのは、ここで作ったものだけ。
    ///
    /// # Errors
    ///
    /// フォルダを作れない、書きかけの名前がどれもふさがっている、書けない、置き換えられないとき。
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let stored = Stored {
            format: FORMAT.to_owned(),
            version: VERSION,
            audio: settings.audio.clone(),
            midi: settings.midi.clone(),
            preview: settings.preview,
        };
        let mut text = serde_json::to_vec(&stored)?;
        text.push(b'\n');
        let folder = path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty());
        if let Some(folder) = folder {
            fs::create_dir_all(folder)?;
        }
        let (temporary, file) = create_beside(path)?;
        let written = write_through(file, &text).and_then(|()| fs::rename(&temporary, path));
        if written.is_err() {
            // 置き換えられなかった書きかけ (ここで作ったもの) は、残さない。
            let _ = fs::remove_file(&temporary);
        }
        written?;
        // 置き換えたことを、フォルダごとディスクまで届ける。
        File::open(folder.unwrap_or_else(|| Path::new(".")))?.sync_all()
    }
}

/// `path` の隣に、書きかけのファイルを新しく作る。利用者だけが読み書きできる (作るときから 0600)。
/// 同じ名前のものが既にあれば、開かずに、次の名前を試す ([`TEMPORARY_NAMES`] 個まで)。
fn create_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut taken = None;
    for n in 0..TEMPORARY_NAMES {
        let temporary = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
        match options.open(&temporary) {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => taken = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(taken.unwrap_or_else(|| io::ErrorKind::AlreadyExists.into()))
}

/// `text` を `file` に書いて、ディスクまで届ける。
fn write_through(mut file: File, text: &[u8]) -> io::Result<()> {
    file.write_all(text)?;
    file.sync_all()
}

/// ファイルの中身を読む。読めなければ、理由。
fn parse(text: &[u8]) -> Result<Settings, String> {
    /// 版だけを先に読む (知らない版の中身は、いまの形では読めない)。
    #[derive(Deserialize)]
    struct Envelope {
        format: Option<String>,
        version: Option<u32>,
    }
    let envelope: Envelope = serde_json::from_slice(text)
        .map_err(|error| format!("not a preferences file ({error})"))?;
    if envelope.format.as_deref() != Some(FORMAT) {
        return Err(format!(
            "not a preferences file (\"format\" is not \"{FORMAT}\")"
        ));
    }
    match envelope.version {
        Some(VERSION) => {}
        Some(version) => {
            return Err(format!(
                "preferences version {version} is not version {VERSION}, the one this aoto reads"
            ));
        }
        None => return Err("the preferences file has no \"version\"".to_owned()),
    }
    let stored: Stored = serde_json::from_slice(text)
        .map_err(|error| format!("cannot read the preferences ({error})"))?;
    let preview = stored.preview;
    if !PreviewSettings::LEVELS.contains(&preview.level_db) {
        return Err(format!(
            "the level of a preview cannot be {} dB",
            preview.level_db
        ));
    }
    Ok(Settings {
        audio: stored.audio,
        midi: stored.midi,
        preview,
    })
}

#[cfg(test)]
mod tests {
    use aoto_ipc::{BufferChoice, ChannelPair, DeviceChoice, RateChoice};

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aoto-preferences-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn chosen() -> Settings {
        let midi = MidiInputs::Only(vec!["-7".to_owned()]);
        let audio = AudioSettings {
            device: DeviceChoice::Id("coreaudio:some device".to_owned()),
            sample_rate: RateChoice::Hz(96_000),
            buffer: BufferChoice::Frames(256),
            pair: "3/4".parse().expect("pair"),
            input: aoto_ipc::InputSettings::default(),
        };
        let preview = PreviewSettings {
            level_db: -20,
            on_choosing: true,
        };
        Settings {
            audio,
            midi,
            preview,
        }
    }

    #[test]
    fn settings_come_back_as_they_were_written_and_a_missing_file_is_the_defaults() {
        let dir = folder("round-trip");
        // フォルダがまだなくても、読める (既定の設定) し、書ける (フォルダを作る)。
        let preferences = Preferences::at(dir.join("nested/preferences.json"));
        assert_eq!(
            preferences.load(),
            Loaded {
                settings: Settings::default(),
                warning: None
            }
        );
        for settings in [chosen(), Settings::default(), chosen()] {
            preferences.save(&settings).expect("save");
            assert_eq!(
                preferences.load(),
                Loaded {
                    settings,
                    warning: None
                }
            );
        }
        // 書きかけのファイルは残らない。
        let left: Vec<_> = fs::read_dir(dir.join("nested"))
            .expect("dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(left, ["preferences.json"]);
        // 書いた形 (ほかの版の aoto が読む)。
        let text = fs::read_to_string(dir.join("nested/preferences.json")).expect("read");
        assert_eq!(
            text,
            "{\"format\":\"aoto-preferences\",\"version\":1,\"audio\":{\"device\":{\"id\":\"coreaudio:some device\"},\
             \"sample_rate\":{\"hz\":96000},\"buffer\":{\"frames\":256},\"pair\":\"3/4\"},\"midi\":{\"only\":[\"-7\"]},\
             \"preview\":{\"level_db\":-20,\"on_choosing\":true}}\n"
        );
        // 選んでいなければ、書かない (前の aoto も読める)。
        preferences.save(&Settings::default()).expect("save");
        let text = fs::read_to_string(dir.join("nested/preferences.json")).expect("read");
        assert!(!text.contains("midi"), "{text}");
        assert!(!text.contains("preview"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cannot_be_read_gives_the_defaults_and_says_why_and_is_left_alone() {
        let dir = folder("corrupt");
        fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("preferences.json");
        let good =
            "{\"format\":\"aoto-preferences\",\"version\":1,\"audio\":{\"device\":\"default\",\
                    \"sample_rate\":{\"hz\":44100},\"buffer\":\"default\"}}";
        let cases = [
            ("", "not a preferences file"),
            ("{\"format\":\"aoto-pref", "not a preferences file"),
            ("[1,2,3]", "not a preferences file"),
            ("{\"version\":1,\"audio\":{}}", "\"format\" is not"),
            (
                &good.replace("aoto-preferences", "aoto-project"),
                "\"format\" is not",
            ),
            (
                &good.replace("\"version\":1", "\"version\":2"),
                "version 2 is not version 1",
            ),
            (&good.replace("\"version\":1,", ""), "has no \"version\""),
            (
                &good.replace("44100", "\"fast\""),
                "cannot read the preferences",
            ),
            (
                &good.replace(
                    "\"buffer\":\"default\"",
                    "\"buffer\":\"default\",\"video\":1",
                ),
                "cannot read the preferences",
            ),
            (
                &good.replace(",\"buffer\":\"default\"", ""),
                "cannot read the preferences",
            ),
        ];
        let preview = |level: &str| {
            let preview = format!("\"preview\":{{\"level_db\":{level},\"on_choosing\":false}}");
            good.replace("\"version\":1,", &format!("\"version\":1,{preview},"))
        };
        let (loud, half) = (preview("1"), preview("-1.5"));
        let cases = cases.into_iter().chain([
            (loud.as_str(), "cannot be 1 dB"),
            (half.as_str(), "cannot read the preferences"),
        ]);
        // 出力チャンネルの組として読めないもの。
        let pairs = [
            "\"2/3\"",
            "\"3/5\"",
            "\"0/1\"",
            "\"4/3\"",
            "\"03/4\"",
            "\"65535/65536\"",
            "\"\"",
            "\"default\"",
            "3",
            "null",
            "[3,4]",
            "{\"left\":3}",
        ]
        .map(|pair| {
            good.replace(
                "\"buffer\":\"default\"",
                &format!("\"buffer\":\"default\",\"pair\":{pair}"),
            )
        });
        let cases = cases.chain(
            pairs
                .iter()
                .map(|text| (text.as_str(), "cannot read the preferences")),
        );
        let preferences = Preferences::at(path.clone());
        for (text, reason) in cases {
            fs::write(&path, text).expect("write");
            let loaded = preferences.load();
            assert_eq!(loaded.settings, Settings::default(), "{text}");
            let warning = loaded.warning.expect("a warning");
            assert!(warning.contains(reason), "{text}: {warning}");
            assert!(warning.contains("preferences.json"), "{warning}");
            // 読めなかったファイルは、そのまま。
            assert_eq!(fs::read_to_string(&path).expect("read"), text);
        }
        // 読めるものは、読める (上の例は、これを 1 か所ずつ壊したもの)。
        fs::write(&path, good).expect("write");
        let loaded = preferences.load();
        assert_eq!(loaded.warning, None);
        assert_eq!(loaded.settings.audio.sample_rate, RateChoice::Hz(44_100));
        // (これは、組を選べる前の aoto が書いた形でもある: 組は 1/2。)
        assert_eq!(loaded.settings.audio.pair, ChannelPair::FIRST);
        // 次に書けば、読めるファイルになる。
        fs::write(&path, "garbage").expect("write");
        preferences.save(&chosen()).expect("save");
        assert_eq!(preferences.load().settings, chosen());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_keeps_the_previous_file_and_leaves_nothing_behind() {
        let dir = folder("failed-write");
        fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("preferences.json");
        let preferences = Preferences::at(path.clone());
        preferences.save(&chosen()).expect("save");
        // 置き換える先がフォルダだと、置き換えは失敗する。
        let blocked = Preferences::at(dir.clone());
        assert!(blocked.save(&Settings::default()).is_err());
        assert_eq!(preferences.load().settings, chosen());
        let mut left: Vec<_> = fs::read_dir(&dir)
            .expect("dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["preferences.json"]);
        let _ = fs::remove_dir_all(&dir);
    }

    /// 設定ファイルは、利用者だけが読み書きできる (0600): 書き直しても、広げない。隣に、同じ名前の書きかけ
    /// (ほかの誰かが置いたリンクかもしれない) があっても、それには触らない: リンクの先を切り詰めず、消しもしない。
    #[cfg(unix)]
    #[test]
    fn saving_keeps_the_file_private_and_never_touches_a_temporary_file_it_did_not_create() {
        use std::os::unix::fs::PermissionsExt;

        let dir = folder("private");
        fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("preferences.json");
        let preferences = Preferences::at(path.clone());
        let mode = |path: &Path| fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
        // 新しく作るときから、0600。
        preferences.save(&chosen()).expect("save");
        assert_eq!(mode(&path), 0o600);
        // 利用者が 0600 にしてあるファイルを、書き直しても、0600 のまま。
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
        preferences.save(&Settings::default()).expect("save");
        assert_eq!(mode(&path), 0o600);

        // 書きかけの名前に、別のファイルへのリンクが置いてある。
        let victim = dir.join("victim.txt");
        fs::write(&victim, "do not truncate me").expect("write");
        let planted = dir.join(format!(".preferences.json.{}.0.tmp", std::process::id()));
        std::os::unix::fs::symlink(&victim, &planted).expect("symlink");
        preferences.save(&chosen()).expect("save");
        assert_eq!(preferences.load().settings, chosen());
        assert_eq!(
            fs::read_to_string(&victim).expect("read"),
            "do not truncate me"
        );
        assert!(
            fs::symlink_metadata(&planted)
                .expect("still there")
                .file_type()
                .is_symlink(),
            "自分で作っていない書きかけを、消した"
        );
        assert_eq!(mode(&path), 0o600);
        // 書きかけの名前が、どれもふさがっていたら、書けない (前のファイルは、そのまま。ふさいでいるものにも触らない)。
        for n in 1..TEMPORARY_NAMES {
            fs::write(
                dir.join(format!(".preferences.json.{}.{n}.tmp", std::process::id())),
                "busy",
            )
            .expect("write");
        }
        let error = preferences
            .save(&Settings::default())
            .expect_err("no name left");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(preferences.load().settings, chosen());
        assert_eq!(
            fs::read_dir(&dir).expect("dir").count(),
            2 + TEMPORARY_NAMES
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_place_nothing_is_read_or_written() {
        let preferences = Preferences::nowhere();
        preferences.save(&chosen()).expect("save");
        assert_eq!(preferences.load().settings, Settings::default());
        assert_eq!(preferences.load().warning, None);
    }
}
