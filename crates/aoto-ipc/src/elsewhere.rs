//! 自分の版の場所で誰も待っていないときに、別の版のアプリが動いていないかを見る。
//!
//! 版が違えばソケットの名前も違うので、そのままでは「アプリが見つからない」としか言えない。同じフォルダの、別の版の名前の
//! ソケットに**名乗るだけ名乗って** (依頼は送らない)、返ってきた断りから、どちらが古いかを言えるようにする。

use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::client::Connection;
use crate::{default_socket_name, Failure, Response, PROTOCOL_VERSION};

/// 1 つの相手の答えを待つ時間。終わったアプリが残したソケットは、待たずに断られる。
const EACH: Duration = Duration::from_millis(300);
/// すべての相手を合わせて待つ時間。
const TOGETHER: Duration = Duration::from_millis(800);
/// 名乗ってみる相手の数。新しいものから。
const AT_MOST: usize = 8;

/// 動いている、別の版のアプリ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elsewhere {
    pub path: PathBuf,
    /// そのアプリとの版の違い ([`Failure::ProtocolMismatch`])。どちらが古いかを言う。
    pub refusal: Failure,
}

/// `path` が、このビルドの既定の名前のソケットなら、同じフォルダで待っている、別の版のアプリ (新しく待ち始めたものから)。
///
/// 見るのは、この利用者のソケットだけ。依頼は、どこにも送らない。
#[must_use]
pub fn elsewhere(path: &Path) -> Vec<Elsewhere> {
    of(path, rustix::process::geteuid().as_raw())
}

fn of(path: &Path, user: u32) -> Vec<Elsewhere> {
    let own = default_socket_name(PROTOCOL_VERSION);
    let folder = path.parent().filter(|_| path.ends_with(&own));
    let mut found: Vec<(SystemTime, PathBuf)> = folder
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            let version = name.strip_prefix("aoto-v")?.strip_suffix(".sock")?;
            let named = !version.is_empty() && name != own;
            // リンクは、たどらずに外す。
            let about = named.then(|| entry.metadata().ok()).flatten()?;
            let ours = about.file_type().is_socket() && about.uid() == user;
            ours.then_some((about.modified().ok()?, entry.path()))
        })
        .collect();
    found.sort_by(|one, other| other.cmp(one));
    let start = Instant::now();
    let greeted = found.into_iter().take(AT_MOST).filter_map(|(_, path)| {
        let left = TOGETHER.checked_sub(start.elapsed())?;
        if left.is_zero() {
            return None;
        }
        match Connection::greet(&path, left.min(EACH)) {
            Ok(Err(Response::Error(refusal @ Failure::ProtocolMismatch { .. }))) => {
                Some(Elsewhere { path, refusal })
            }
            _ => None,
        }
    });
    greeted.collect()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::os::unix::net::UnixListener;
    use std::thread;

    use super::*;
    use crate::{Greeting, Hello, PROTOCOL_MADE};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let own = format!("aoto-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(own);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir(&path).expect("folder");
            Self(path)
        }

        /// このビルドの場所。
        fn own(&self) -> PathBuf {
            self.0.join(default_socket_name(PROTOCOL_VERSION))
        }

        fn listen(&self, name: &str) -> UnixListener {
            UnixListener::bind(self.0.join(name)).expect("bind")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn me() -> u32 {
        rustix::process::geteuid().as_raw()
    }

    /// 1 度だけ `answer` と答えるアプリ。返すのは、届いたものすべて。
    fn app(listener: UnixListener, answer: String) -> thread::JoinHandle<String> {
        thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(&stream);
            let mut heard = String::new();
            reader.read_line(&mut heard).expect("hello");
            (&stream).write_all(answer.as_bytes()).expect("answer");
            reader.read_to_string(&mut heard).expect("the end");
            heard
        })
    }

    fn mismatch(server: u32, server_made: Option<u64>) -> Failure {
        Failure::ProtocolMismatch {
            server,
            client: Some(PROTOCOL_VERSION),
            server_made,
            client_made: PROTOCOL_MADE,
        }
    }

    #[test]
    fn every_other_app_is_named_and_hears_only_the_greeting() {
        let folder = Folder::new("two");
        let newer = PROTOCOL_VERSION ^ 1;
        let mut apps = Vec::new();
        for (server, made) in [(105, None), (newer, Some(u64::MAX))] {
            let refusal = Greeting::Error(mismatch(server, made));
            let answer = serde_json::to_string(&refusal).expect("json") + "\n";
            let listener = folder.listen(&default_socket_name(server));
            apps.push(app(listener, answer));
        }
        // 終わったアプリが残したソケット、ソケットでないもの、ほかの名前。
        drop(folder.listen("aoto-v104.sock"));
        std::fs::write(folder.0.join("aoto-v103.sock"), "").expect("write");
        let _other = folder.listen("other.sock");
        let found = of(&folder.own(), me());
        let mut refusals: Vec<_> = found.iter().map(|own| own.refusal.to_string()).collect();
        refusals.sort();
        let mut expected =
            [mismatch(105, None), mismatch(newer, Some(u64::MAX))].map(|own| own.to_string());
        expected.sort();
        assert_eq!(refusals, expected);
        let hello = serde_json::to_string(&Greeting::Hello(Hello::ours(None))).expect("json");
        for app in apps {
            assert_eq!(app.join().expect("app"), format!("{hello}\n"));
        }
    }

    #[test]
    fn apps_that_say_nothing_do_not_hold_the_command_for_long() {
        let folder = Folder::new("mute");
        let mute: Vec<_> = (1..=20)
            .map(|version| folder.listen(&default_socket_name(version)))
            .collect();
        let start = Instant::now();
        assert_eq!(of(&folder.own(), me()), []);
        let took = start.elapsed();
        assert!(took < TOGETHER * 3, "{took:?}");
        let greeted = mute.iter().filter(|own| {
            own.set_nonblocking(true).expect("nonblocking");
            own.accept().is_ok()
        });
        let greeted = greeted.count();
        assert!((1..=AT_MOST).contains(&greeted), "{greeted}");
    }

    #[test]
    fn nobody_is_greeted_for_another_user_or_from_a_place_the_user_chose() {
        let folder = Folder::new("not");
        let other = folder.listen("aoto-v105.sock");
        let link = folder.0.join("aoto-v104.sock");
        std::os::unix::fs::symlink(folder.0.join("aoto-v105.sock"), link).expect("link");
        assert_eq!(of(&folder.own(), me().wrapping_add(1)), []);
        assert_eq!(of(&folder.0.join("chosen.sock"), me()), []);
        assert_eq!(
            of(
                &folder
                    .0
                    .join("gone")
                    .join(default_socket_name(PROTOCOL_VERSION)),
                me()
            ),
            []
        );
        other.set_nonblocking(true).expect("nonblocking");
        assert!(other.accept().is_err(), "名乗った");
        // 数えるのは本物だけ: リンクは、たどらない。
        assert_eq!(of(&folder.own(), me()), []);
        assert!(other.accept().is_ok());
        assert!(other.accept().is_err(), "リンクをたどった");
    }
}
