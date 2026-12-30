//! エンジンの性能を測る。入口は `scripts/bench.sh` (引数の意味もそこに書いてある)。
//!
//! プロジェクトごとに自分自身を子プロセスとして起こし (`--case 名前`)、最大メモリをプロジェクト単位で測る。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use aoto_harness::bench::{self, CaseReport, Mode, Report};
use aoto_harness::versus::{self, Rounds, Spent, Verdict};

#[derive(Debug, Default)]
struct Args {
    smoke: bool,
    update: bool,
    ratio: bool,
    case: Option<String>,
    /// 比べる相手 (前) のプログラム。
    against: Option<PathBuf>,
    /// 比べるプロジェクト。空なら [`bench::COMPARED`]。
    only: Vec<String>,
    baseline: Option<PathBuf>,
    commit: String,
    cpu: String,
    os: String,
    date: String,
    load: Option<f64>,
}

impl Args {
    fn parse(mut raw: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut args = Self::default();
        while let Some(flag) = raw.next() {
            let mut value = || raw.next().ok_or_else(|| format!("{flag} には値が要ります"));
            match flag.as_str() {
                "--smoke" => args.smoke = true,
                "--update" => args.update = true,
                "--ratio" => args.ratio = true,
                "--against" => args.against = Some(PathBuf::from(value()?)),
                "--only" => args.only.push(value()?),
                "--case" => args.case = Some(value()?),
                "--baseline" => args.baseline = Some(PathBuf::from(value()?)),
                "--commit" => args.commit = value()?,
                "--cpu" => args.cpu = value()?,
                "--os" => args.os = value()?,
                "--date" => args.date = value()?,
                "--load" => args.load = value()?.parse().ok(),
                _ => {
                    return Err(format!(
                    "知らない引数です: {flag} (scripts/bench.sh で使えるのは --smoke と --update)"
                ))
                }
            }
        }
        if args.smoke && args.update {
            return Err(
                "--smoke の結果は基準値にできません。--update だけで実行してください".to_owned(),
            );
        }
        Ok(args)
    }

    fn mode(&self) -> Mode {
        if self.ratio {
            Mode::Ratio
        } else if self.smoke {
            Mode::Smoke
        } else {
            Mode::Full
        }
    }
}

/// 子プロセスの中身。プロジェクトを 1 つ組み立てて測る。
fn measure_case(name: &str, mode: Mode) -> Result<CaseReport, String> {
    let session = bench::session(name)
        .map_err(|e| format!("{name}: プロジェクトを組み立てられません ({e})"))?
        .ok_or_else(|| format!("{name}: 知らないプロジェクトです"))?;
    bench::measure(name, &session, bench::plan(name, mode)).map_err(|e| format!("{name}: {e}"))
}

/// `/usr/bin/time -l` の出力から、`what` の数 (最大メモリならバイト) を取り出す。
fn counted(time_output: &str, what: &str) -> Option<u64> {
    time_output
        .lines()
        .find(|line| line.contains(what))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn own_program() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("自分の場所が分かりません: {e}"))
}

/// プロジェクトを 1 つ、子プロセスで測る。
fn run_case(name: &str, mode: Mode) -> Result<CaseReport, String> {
    Ok(run_program(&own_program()?, name, mode)?.0)
}

/// プロジェクトを 1 つ、計測のプログラム `exe` で測る。返すのは結果と、使った周期と命令の数 (macOS だけ)。
fn run_program(exe: &Path, name: &str, mode: Mode) -> Result<(CaseReport, Option<Spent>), String> {
    // 最大メモリを答えてくれるのは macOS の time だけ。ほかの OS では測らない (null)。
    let mut command = if cfg!(target_os = "macos") {
        let mut time = Command::new("/usr/bin/time");
        time.arg("-l").arg(exe);
        time
    } else {
        Command::new(exe)
    };
    command.args(["--case", name]);
    match mode {
        Mode::Full => {}
        Mode::Smoke => {
            command.arg("--smoke");
        }
        Mode::Ratio => {
            command.arg("--ratio");
        }
    }
    let output = command
        .output()
        .map_err(|e| format!("{name}: 計測のプロセスを起こせません: {e}"))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(format!("{name}: 計測が失敗しました\n{stderr}"));
    }
    let mut case: CaseReport = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("{name}: 計測の結果を読めません: {e}"))?;
    case.peak_rss_bytes = counted(&stderr, "maximum resident set size");
    let cycles = counted(&stderr, "cycles elapsed");
    let instructions = counted(&stderr, "instructions retired");
    let spent = cycles.zip(instructions);
    let spent = spent.map(|(cycles, instructions)| Spent {
        cycles,
        instructions,
    });
    Ok((case, spent))
}

/// 1 つのプロジェクトを比べる回数。前どうしが離れているか、遅く見えたら、外乱かもしれないので [`MOST_ROUNDS`] まで続ける。
const ROUNDS: usize = 4;
const MOST_ROUNDS: usize = 8;

/// `name` を、前 (`old`)・後 (自分)・前の順と、その逆の順で、交互に動かす。
fn compare_case(old: &Path, name: &str) -> Result<Rounds, String> {
    let new = own_program()?;
    let mut rounds = Rounds::new(name.to_owned());
    let mut heard: Option<CaseReport> = None;
    for round in 0..MOST_ROUNDS {
        if round >= ROUNDS && rounds.verdict() == Verdict::Same {
            break;
        }
        let Rounds {
            before,
            itself,
            after,
            ..
        } = &mut rounds;
        // 役は、プログラムの場所では見分けない: 同じプログラムどうしも比べられる。
        for (program, kept) in [(old, before), (&*new, after), (old, itself)] {
            let (case, spent) = run_program(program, name, Mode::Ratio)?;
            let spent = spent.ok_or("周期の数を答えるのは macOS の time だけです")?;
            let same = heard.get_or_insert_with(|| case.clone());
            // 仕事が違えば、比べても意味がない。
            let work = |own: &CaseReport| {
                (
                    own.tracks,
                    own.notes,
                    own.audio_seconds.to_bits(),
                    own.peak_db.map(f64::to_bits),
                )
            };
            if work(same) != work(&case) {
                return Err(format!(
                    "{name}: 前と後で、書き出す長さか、音のピークが違います。同じ仕事をするものだけを比べられます"
                ));
            }
            kept.push(spent);
        }
    }
    Ok(rounds)
}

/// 前のプログラム `old` と比べて、表を返す。遅くなったものか、判定できないものがあれば、表ごと失敗にする。
fn compare_with(old: &Path, only: &[String]) -> Result<String, String> {
    let usual = bench::COMPARED.map(str::to_owned);
    let names = if only.is_empty() { &usual[..] } else { only };
    let mut cases = Vec::with_capacity(names.len());
    for name in names {
        note(&format!("比較中: {name}"));
        cases.push(compare_case(old, name)?);
    }
    let table = versus::table(&cases);
    let any = |verdict| cases.iter().any(|case| case.verdict() == verdict);
    if any(Verdict::Slower) {
        return Err(format!("遅くなったものがあります\n\n{table}"));
    }
    if any(Verdict::Unsure) {
        return Err(format!(
            "判定できないものがあります (同じプログラムどうしが離れています)。ほかの重い処理が減ってから、もう 1 度\n\n{table}"
        ));
    }
    Ok(table)
}

fn note(line: &str) {
    // 標準エラーが閉じていても、計測は続ける。
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// 基準より落ちて見えたプロジェクトを測り直す回数の上限。基準値を作るときは、全部をこの回数だけ測り直す。
const RETRIES: usize = 2;

/// `names` のプロジェクトを測り直し、項目ごとに良いほうを `report` に残す。
fn measure_again(report: &mut Report, names: &[String]) -> Result<(), String> {
    for case in &mut report.cases {
        if names.contains(&case.name) {
            note(&format!("測り直し: {}", case.name));
            case.keep_best(&run_case(&case.name, report.mode)?);
        }
    }
    Ok(())
}

/// `names` の、計画を作る時間を測り直し、良いほうを `report` に残す。
fn measure_builds_again(report: &mut Report, names: &[String]) -> Result<(), String> {
    for build in bench::Build::ALL {
        let Some(kept) = report
            .builds
            .iter_mut()
            .find(|kept| kept.name == build.name() && names.contains(&kept.name))
        else {
            continue;
        };
        note(&format!("測り直し: {}", kept.name));
        kept.keep_best(&bench::measure_build(build, report.mode).map_err(|e| e.to_string())?);
    }
    Ok(())
}

fn run_all(args: &Args) -> Result<String, String> {
    let mode = args.mode();
    let names = bench::case_names().map_err(|e| e.to_string())?;
    let mut cases = Vec::with_capacity(names.len());
    for name in &names {
        note(&format!("計測中: {name}"));
        cases.push(run_case(name, mode)?);
    }
    let mut builds = Vec::with_capacity(bench::Build::ALL.len());
    for build in bench::Build::ALL {
        note(&format!("計測中: {}", build.name()));
        builds.push(bench::measure_build(build, mode).map_err(|e| e.to_string())?);
    }
    let mut report = Report {
        schema: bench::SCHEMA,
        mode,
        date: args.date.clone(),
        commit: args.commit.clone(),
        cpu: args.cpu.clone(),
        os: args.os.clone(),
        load_average: args.load,
        sample_rate: bench::SAMPLE_RATE,
        cases,
        builds,
    };
    let to_json = |report: &Report| serde_json::to_string_pretty(report).map_err(|e| e.to_string());
    let Some(path) = &args.baseline else {
        return to_json(&report);
    };
    let shown = path.display();
    if args.update {
        let build_names: Vec<String> = report
            .builds
            .iter()
            .map(|build| build.name.clone())
            .collect();
        for _ in 0..RETRIES {
            measure_again(&mut report, &names)?;
            measure_builds_again(&mut report, &build_names)?;
        }
        let markdown = bench::baseline_markdown(&report).map_err(|e| e.to_string())?;
        std::fs::write(path, markdown).map_err(|e| format!("{shown}: {e}"))?;
        note(&format!(
            "基準値を書きました: {shown} (差分をコミットしてください)"
        ));
    } else if mode == Mode::Smoke {
        note(
            "ok: 計測は動きました (smoke。時間は短すぎて比べられないので、基準とは比べていません)",
        );
    } else {
        match std::fs::read_to_string(path) {
            Ok(markdown) => {
                let baseline =
                    bench::parse_baseline(&markdown).map_err(|e| format!("{shown}: {e}"))?;
                for _ in 0..RETRIES {
                    let comparison = bench::compare(&baseline, &report);
                    if comparison.regressed_cases.is_empty()
                        && comparison.regressed_builds.is_empty()
                    {
                        break;
                    }
                    note("基準より落ちて見える項目があります。外乱かどうかを確かめます");
                    measure_again(&mut report, &comparison.regressed_cases)?;
                    measure_builds_again(&mut report, &comparison.regressed_builds)?;
                }
                note(&bench::comparison_text(
                    &baseline,
                    &report,
                    &shown.to_string(),
                ));
            }
            Err(e) => note(&format!(
                "note: 基準値がありません ({shown}: {e})。scripts/bench.sh --update で作ってください"
            )),
        }
    }
    to_json(&report)
}

fn run() -> Result<String, String> {
    let args = Args::parse(std::env::args().skip(1))?;
    if let Some(old) = &args.against {
        return compare_with(old, &args.only);
    }
    match &args.case {
        Some(name) => {
            serde_json::to_string(&measure_case(name, args.mode())?).map_err(|e| e.to_string())
        }
        None => run_all(&args),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(json) => match writeln!(std::io::stdout(), "{json}") {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Err(message) => {
            note(&format!("error: {message}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        Args::parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn arguments_select_the_mode_and_reject_what_makes_no_sense() {
        let args = parse(&["--smoke", "--commit", "abc", "--baseline", "b.md"]).expect("parse");
        assert_eq!(args.mode(), Mode::Smoke);
        assert_eq!(
            (args.commit.as_str(), args.baseline),
            ("abc", Some(PathBuf::from("b.md")))
        );
        assert_eq!(parse(&[]).expect("parse").mode(), Mode::Full);
        assert!(parse(&["--smoke", "--update"]).is_err());
        assert!(parse(&["--case"]).is_err());
        assert!(parse(&["--fast"]).is_err());
    }

    #[test]
    fn peak_rss_is_read_from_the_output_of_time() {
        let output = "        0.01 real         0.00 user         0.00 sys\n\
                      \x20            1589248  maximum resident set size\n\
                      \x20                  0  average shared memory size\n";
        assert_eq!(counted(output, "maximum resident"), Some(1_589_248));
        assert_eq!(counted("no such line", "maximum resident"), None);
    }
}
