//! ラックを直す操作が通るか: まとめる・ほどく・チェーンを足す・複製する・消す。

use std::collections::BTreeSet;

use aoto_core::{
    Automation, ChainPlace, Command, CommandError, DeviceKind, EnvelopePoint, Host, HostRef,
    LineHome, MacroRef, ParamId, ParamValue, PointShape, RackError, Session, TrackRef,
};
use serde_json::{json, Value};

use super::{after, lines, name_of, run, shown, Row};

/// 画面が、操作を見せる前に答えるもの (`asked`) と、この表の操作では起きないもの (`elsewhere`)。どちらに入れるかを決めるまで、
/// `RackError` に足した variant は、コンパイルが通らない。`asked` のものは、表に出るまで、テストが落ちる。
macro_rules! rack_errors {
    (asked: $($asked:ident)*; elsewhere: $($other:ident)*;) => {
        const ASKED: &[&str] = &[$(stringify!($asked)),*];
        fn is_asked(error: &RackError) -> bool {
            match error {
                $(RackError::$asked { .. } => true,)*
                $(RackError::$other { .. } => false,)*
            }
        }
    };
}
rack_errors! {
    asked: TooManyRacks Grouped NotGrouped KeyedAlready Parallel NotAtUnity Silenced Bypassed
        TooManyChains OnlyChain LastDevices TooManyMacroTargets TooManyLines;
    // 壊れたプロジェクトの表 (コマンドでは作れない)、値と名前の範囲 (欄が確かめる)、マクロの操作、動かす・挿すところ (`rack_places.ts` の表)。
    elsewhere: Keyed NotAnEffect NoSuchDevice Twice Apart Empty Disordered
        Gain LongName LongMacroName MacroValue TooManyMacros MacroOutside MacroParam MacroNotLinear MacroRange
        MacroNotMapped MacroUnsorted MacroContested
        RackInRack Inside Leaves Beyond LastOut Backwards;
}

/// 表の舞台を作る手。どのトラックも、はじめは音源だけ。
struct Stage(Session);

impl Stage {
    fn new() -> Self {
        Self(Session::default())
    }

    fn run(&mut self, command: Command) {
        run(&mut self.0, command);
    }

    /// 音源のほかに何もないトラック。
    fn track(&mut self, name: &str) -> HostRef {
        self.run(Command::TrackAdd {
            name: name.to_owned(),
        });
        let track = self.0.project().tracks.last().expect("a track");
        let host = Host::Track(TrackRef::from(track.id));
        let extra = track.devices.iter();
        let extra: Vec<_> = extra
            .filter(|own| own.kind() != DeviceKind::Instrument)
            .map(|own| own.id)
            .collect();
        for device in extra {
            self.run(Command::DeviceRemove {
                track: host,
                device: device.into(),
            });
        }
        host
    }

    fn insert(&mut self, track: HostRef, position: usize, kind: DeviceKind) {
        self.run(Command::DeviceInsert {
            track,
            position,
            kind,
            chain: None,
        });
    }

    /// 2 番めから `count` 個のエフェクトを足し、1 つのラックにまとめる。
    fn rack(&mut self, track: HostRef, count: usize) {
        for at in 0..count {
            self.insert(track, 2 + at, DeviceKind::Eq);
        }
        self.run(Command::RackGroup {
            track,
            first: 2.into(),
            last: (1 + count).into(),
        });
    }

    fn chain(&mut self, track: HostRef) {
        self.run(Command::RackChainAdd {
            track,
            rack: 1.into(),
            name: None,
        });
    }

    /// 1 番めのラックのマクロの線と、ラックの外のデバイスの線を `others` 本、`scene` のクリップか、曲に置く。
    fn lines(&mut self, track: HostRef, scene: Option<usize>, others: usize) {
        if let Some(scene) = scene {
            if self.0.project().scenes.len() < scene {
                self.run(Command::SceneAdd { name: "A".into() });
            }
            let Host::Track(own) = track else {
                panic!("the master has no clips");
            };
            self.run(Command::ClipSet {
                track: own,
                scene: scene.into(),
                name: "Lines".into(),
            });
        }
        let mut targets = vec!["macro/1.1".to_owned()];
        for device in 3.. {
            let left = (others + 1).saturating_sub(targets.len());
            if left == 0 {
                break;
            }
            self.insert(track, device, DeviceKind::Eq);
            let params = DeviceKind::Eq.params().iter();
            let moving = params.filter(|own| own.descriptor().automation == Automation::Linear);
            let named = moving.map(|own| format!("device_param/{device}/{}", own.name()));
            targets.extend(named.take(left));
        }
        for target in targets {
            let value = match target.as_str() {
                "macro/1.1" => 0.5,
                _ if target.ends_with("_hz") => 1_000.0,
                _ => 1.0,
            };
            self.run(Command::EnvelopeSet {
                track,
                scene: scene.map_or(LineHome::Song, LineHome::from),
                target: target.parse().expect("a target"),
                points: vec![EnvelopePoint {
                    beat: 0.0,
                    value: ParamValue::Number(value),
                    shape: PointShape::Hold,
                }],
            });
        }
    }

    /// 1 番めのラックの 1 番めのデバイスの、`count` 個のつまみを回すマクロ。
    fn aim(&mut self, track: HostRef, count: usize) {
        self.run(Command::MacroAdd {
            track,
            rack: 1.into(),
            name: None,
        });
        let params = [
            ParamId::EqBell1Hz,
            ParamId::EqBell1Db,
            ParamId::EqBell1Q,
            ParamId::EqBell2Hz,
            ParamId::EqBell2Db,
        ];
        for param in params.into_iter().take(count) {
            self.run(Command::MacroMap {
                track,
                r#macro: MacroRef::Within {
                    rack: 1.into(),
                    r#macro: 1.into(),
                },
                device: 2.into(),
                param,
                from: None,
                to: None,
            });
        }
    }
}

fn stage() -> Session {
    let mut stage = Stage::new();
    // まとめられるもの・られないもの: ノートのデバイス、音源、エフェクト、鍵のあるコンプレッサーと、ないもの。
    let own = stage.track("Loose");
    stage.track("Key");
    stage.insert(own, 1, DeviceKind::Chord);
    stage.insert(own, 3, DeviceKind::Eq);
    stage.insert(own, 4, DeviceKind::Compressor);
    stage.insert(own, 5, DeviceKind::Compressor);
    stage.run(Command::DeviceSetKey {
        track: own,
        device: 4.into(),
        source: Some(2.into()),
    });
    // ラックが 3 つと、もう 1 つ足せるデバイス / ラックが 4 つと、もう足せないデバイス。
    for racks in [3, 4] {
        let own = stage.track(&format!("{racks} racks"));
        for at in 0..=racks {
            stage.insert(own, 2 + at, DeviceKind::Eq);
        }
        for at in 0..racks {
            stage.run(Command::RackGroup {
                track: own,
                first: (2 + at).into(),
                last: (2 + at).into(),
            });
        }
    }
    // ほどくと音が変わるもの。
    let quiet = stage.track("Quiet");
    stage.rack(quiet, 1);
    stage.run(Command::RackChainSetGain {
        track: quiet,
        rack: 1.into(),
        chain: 1.into(),
        gain_db: -3.0,
    });
    let muted = stage.track("Muted");
    stage.rack(muted, 1);
    stage.run(Command::RackChainSetMute {
        track: muted,
        rack: 1.into(),
        chain: 1.into(),
        muted: true,
    });
    let off = stage.track("Bypassed");
    stage.rack(off, 1);
    stage.run(Command::RackSetBypass {
        track: off,
        rack: 1.into(),
        bypassed: true,
    });
    // チェーンの数: 3 本と 4 本。デバイスは 1 本めだけにある。
    for chains in [3, 4] {
        let own = stage.track(&format!("{chains} chains"));
        stage.rack(own, 1);
        for _ in 1..chains {
            stage.chain(own);
        }
    }
    // 2 本ともデバイスのあるチェーン。
    let both = stage.track("Both");
    stage.rack(both, 1);
    stage.chain(both);
    stage.run(Command::DeviceInsert {
        track: both,
        position: 3,
        kind: DeviceKind::Eq,
        chain: Some(ChainPlace::Within {
            rack: 1.into(),
            chain: 2.into(),
        }),
    });
    // 複製すると、ちょうど 15 個になるものと、16 個になるもの。
    for beside in [1, 2] {
        let own = stage.track(&format!("7 and {beside}"));
        stage.rack(own, 7);
        for at in 0..beside {
            stage.insert(own, 9 + at, DeviceKind::Eq);
        }
    }
    // 複製すると、マクロの先が、ちょうど 8 個になるものと、10 個になるもの。
    for targets in [4, 5] {
        let own = stage.track(&format!("{targets} targets"));
        stage.rack(own, 1);
        stage.aim(own, targets);
    }
    // ほどくと、マクロの線が先ごとの 2 本に分かれて、ちょうど 32 本になるものと、33 本になるもの: クリップと、曲。
    for (scene, others) in [(Some(1), 30), (Some(1), 31), (None, 30), (None, 31)] {
        let own = stage.track(&format!("{others} lines"));
        stage.rack(own, 1);
        stage.aim(own, 2);
        stage.lines(own, scene, others);
    }
    // マスターにも、同じ決まりが当たる。
    stage.insert(Host::Master, 1, DeviceKind::Eq);
    stage.insert(Host::Master, 2, DeviceKind::Eq);
    stage.run(Command::RackGroup {
        track: Host::Master,
        first: 1.into(),
        last: 1.into(),
    });
    stage.0
}

/// どのデバイス・ラック・チェーンにも、すべての操作を尋ねる。
fn questions(session: &Session) -> Vec<(&'static str, Value, Command)> {
    let project = session.project();
    let mut all = Vec::new();
    let master = (
        json!("master"),
        Host::Master,
        &project.master.devices,
        &project.master.racks,
    );
    let hosts = project.tracks.iter().map(|own| {
        let place = Host::Track(TrackRef::from(own.id));
        (json!(own.id), place, &own.devices, &own.racks)
    });
    for (host, track, devices, racks) in hosts.chain([master]) {
        for own in devices {
            let device = own.id.into();
            let command = Command::RackGroup {
                track,
                first: device,
                last: device,
            };
            all.push(("group", json!({ "host": host, "device": own.id }), command));
        }
        for own in racks {
            let (rack, on) = (own.id.into(), json!({ "host": host, "rack": own.id }));
            all.push(("ungroup", on.clone(), Command::RackUngroup { track, rack }));
            let add = Command::RackChainAdd {
                track,
                rack,
                name: None,
            };
            all.push(("add", on, add));
            for line in &own.chains {
                let chain = line.id.into();
                let on = json!({ "host": host, "rack": own.id, "chain": line.id });
                let copy = Command::RackChainDuplicate { track, rack, chain };
                all.push(("duplicate", on.clone(), copy));
                all.push((
                    "remove",
                    on,
                    Command::RackChainRemove { track, rack, chain },
                ));
            }
        }
    }
    all
}

pub fn table() -> (&'static str, String, Vec<Row>) {
    let session = stage();
    let mut met = BTreeSet::new();
    let rows: Vec<Row> = questions(&session)
        .into_iter()
        .map(|(rule, mut row, command)| {
            let error = after(&session, &command).err();
            if let Some(CommandError::Rack(error)) = &error {
                assert!(is_asked(error), "{command:?}: {error}");
            }
            let refused = error.as_ref().map(name_of);
            met.extend(
                refused
                    .iter()
                    .filter_map(|name| Some(name.strip_prefix("Rack.")?.to_owned())),
            );
            row["rule"] = json!(rule);
            row["refused"] = json!(refused);
            Row {
                rule,
                refused,
                told: row,
            }
        })
        .collect();
    let asked: BTreeSet<String> = ASKED.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(met, asked, "every refusal the window tells has a case");
    let text = format!(
        "import type {{ DeviceId, Project, RackChainId, RackId, TrackId }} from \"../../types\";\n\n\
         export const PROJECT: Project = {};\n\n\
         interface On {{\n  host: TrackId | \"master\";\n  /** 断られた理由の名前。 */\n  refused: string | null;\n}}\n\
         interface OnRack extends On {{\n  rack: RackId;\n}}\n\n\
         /** ラックを直す操作が通るか。 */\n\
         export const RACK_EDITS: readonly (\n  | (On & {{ rule: \"group\"; device: DeviceId }})\n  \
         | (OnRack & {{ rule: \"ungroup\" }})\n  | (OnRack & {{ rule: \"add\" }})\n  \
         | (OnRack & {{ rule: \"duplicate\" | \"remove\"; chain: RackChainId }})\n)[] = [\n{}];\n",
        shown(&session),
        lines(&rows)
    );
    ("rackEdits.ts", text, rows)
}
