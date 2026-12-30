//! アプリと CLI の、版の話: どの形の JSON を話すか、どちらが古いか。

include!(concat!(env!("OUT_DIR"), "/protocol.rs"));

/// アプリと CLI が交わす JSON ([`crate::Greeting`] / [`crate::Envelope`] / [`crate::Response`] と、その中の型) の形の版。
///
/// 接続の最初に交わし、違えばサーバーが依頼を読まずに断る ([`crate::Failure::ProtocolMismatch`])。
/// 既定のソケットの名前にも入る ([`crate::default_socket_name`]) ので、版の違う CLI とアプリは、同じ場所で会わない。
///
/// 形の指紋で、ビルドのときに作る (`build.rs`)。上げ下げする人はいない。順番もないので、どちらが古いかは [`PROTOCOL_MADE`] で決める。
pub const PROTOCOL_VERSION: u32 = VERSION;

/// 形が最後に変わった日時 (1970 年からの秒)。分からないビルド (git の外、履歴の浅い写し) では `None`。
pub const PROTOCOL_MADE: Option<u64> = MADE;

/// 指紋から作った版の、いちばん小さい数 (`build/shape.rs` の `FIRST`)。これより小さい版は、手で上げていたころのもの。
const FIRST_FINGERPRINT: u32 = 1 << 31;

/// どちらが古いか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Older {
    Client,
    App,
    /// 指紋どうしで、日時が分からないか、同じ。
    Unknown,
}

/// 片方の側の版と、その日時。
pub(crate) type Side = (u32, Option<u64>);

fn older((server, server_made): Side, (client, client_made): Side) -> Older {
    let by_order = |own: std::cmp::Ordering| match own {
        std::cmp::Ordering::Less => Older::Client,
        std::cmp::Ordering::Equal => Older::Unknown,
        std::cmp::Ordering::Greater => Older::App,
    };
    if server.min(client) < FIRST_FINGERPRINT {
        return by_order(client.cmp(&server));
    }
    match (client_made, server_made) {
        (Some(client), Some(server)) => by_order(client.cmp(&server)),
        _ => Older::Unknown,
    }
}

/// 版の書き方。指紋は 16 進 8 桁、手で上げていたころの版は 10 進。
#[must_use]
pub fn written(version: u32) -> String {
    if version < FIRST_FINGERPRINT {
        version.to_string()
    } else {
        format!("{version:08x}")
    }
}

/// 版と、分かっていれば、その日時。
fn dated((version, made): Side) -> String {
    let version = written(version);
    match made.and_then(utc) {
        Some(day) => format!("{version} (of {day})"),
        None => version,
    }
}

/// 1970 年からの秒を、協定世界時の日付と時刻にする。遠すぎる未来なら `None`。
fn utc(seconds: u64) -> Option<String> {
    let (mut days, minutes) = (seconds / 86_400, seconds % 86_400 / 60);
    let leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let year = (1970..10_000).find(|year| {
        let long = 365 + u64::from(leap(*year));
        let here = days < long;
        days = if here { days } else { days - long };
        here
    })?;
    let months = [
        31,
        28 + u64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1;
    for long in months {
        if days < long {
            break;
        }
        (days, month) = (days - long, month + 1);
    }
    let (day, hour, minute) = (days + 1, minutes / 60, minutes % 60);
    Some(format!(
        "{year}-{month:02}-{day:02} {hour:02}:{minute:02} UTC"
    ))
}

/// 版が合わないときの文。どちらが古いかを言う。
pub(crate) fn mismatch(server: Side, client: Option<Side>) -> String {
    let app = dated(server);
    let Some(client) = client else {
        return format!(
            "the app speaks IPC protocol {app} and expects a handshake before any request: \
             the client is older than the app (nothing was carried out). \
             Use the aoto command line that came with the running app"
        );
    };
    let advice = match older(server, client) {
        Older::Client => {
            "the aoto command line is older than the app: use the one that came with the running app"
        }
        Older::App => {
            "the app is older than the aoto command line: update the app, or use the aoto that came with it"
        }
        Older::Unknown => {
            "they are of different builds, and which one is older cannot be told: \
             use the aoto command line that came with the running app"
        }
    };
    format!(
        "the app speaks IPC protocol {app}, the aoto command line speaks {} \
         (nothing was carried out). {advice}",
        dated(client)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: u32 = FIRST_FINGERPRINT + 7;
    const OTHER: u32 = u32::MAX;

    #[test]
    fn an_old_number_is_always_older_than_a_fingerprint() {
        for made in [None, Some(0), Some(u64::MAX)] {
            assert_eq!(older((NEW, made), (105, None)), Older::Client);
            assert_eq!(older((105, None), (NEW, made)), Older::App);
        }
        assert_eq!(older((9, None), (4, None)), Older::Client);
        assert_eq!(older((4, None), (9, None)), Older::App);
    }

    #[test]
    fn two_fingerprints_are_ordered_by_their_dates_and_never_by_their_size() {
        for (server, client) in [(NEW, OTHER), (OTHER, NEW)] {
            let of = |server_made, client_made| older((server, server_made), (client, client_made));
            assert_eq!(of(Some(2), Some(1)), Older::Client);
            assert_eq!(of(Some(1), Some(2)), Older::App);
            for unknown in [
                (None, Some(1)),
                (Some(1), None),
                (None, None),
                (Some(1), Some(1)),
            ] {
                assert_eq!(of(unknown.0, unknown.1), Older::Unknown);
            }
        }
    }

    #[test]
    fn the_refusal_names_both_versions_their_dates_and_what_to_do() {
        let day = 1_767_139_200;
        let told = mismatch((NEW, Some(day)), Some((OTHER, Some(day + 90_060))));
        for part in [
            "80000007 (of 2025-12-31 00:00 UTC)",
            "ffffffff (of 2026-01-01 01:01 UTC)",
            "nothing was carried out",
            "the app is older than the aoto command line: update the app",
        ] {
            assert!(told.contains(part), "{told}");
        }
        let told = mismatch((NEW, None), Some((OTHER, Some(day))));
        assert!(
            told.contains("cannot be told: use the aoto command line that came"),
            "{told}"
        );
        let told = mismatch((NEW, None), Some((105, None)));
        assert!(told.contains("speaks 105 "), "{told}");
        assert!(mismatch((NEW, None), None).contains("the client is older than the app"));
    }

    #[test]
    fn a_date_is_written_as_the_calendar_has_it() {
        for (seconds, expected) in [
            (0, "1970-01-01 00:00 UTC"),
            (951_782_400, "2000-02-29 00:00 UTC"),
            (951_868_799, "2000-02-29 23:59 UTC"),
            (951_868_800, "2000-03-01 00:00 UTC"),
            (1_709_164_800, "2024-02-29 00:00 UTC"),
            (4_107_542_400, "2100-03-01 00:00 UTC"),
        ] {
            assert_eq!(utc(seconds).as_deref(), Some(expected));
        }
        assert_eq!(utc(u64::MAX), None);
    }
}
