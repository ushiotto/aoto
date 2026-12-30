//! 版 41 → 版 42: 音源にウェーブテーブル (`wavetable`) と、その設定 (`wt_*`) が増えた。
//!
//! 上げ方 ([`NewSynth`]) は、シンセが 1 つ増えるあとの版も同じ。
//! 音源のデバイスは、どの種類を選んでいても、すべてのシンセの設定を持つ (選び直しても、値が残るように)。前の版のファイルにはないので、
//! いまのチェーンと履歴のすべての音源に、既定の設定を書き込む。前の版にないものが、どこかに先にあれば断る。
//!
//! 音は変わらない。`revision` と `next_id` も変えない。

use serde_json::{json, Map, Value};

use super::v12_to_v13::each_source;
use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 41,
    check: Some(|session| SYNTH.check(session)),
    run: |session| SYNTH.migrate(session),
};

pub const SYNTH: NewSynth = NewSynth {
    name: "wavetable",
    called: "the wavetable synth",
    prefix: "wt_",
    added: || {
        vec![
            ("wt_table", json!("shapes")),
            ("wt_position", json!(0.0)),
            ("wt_warp", json!(0.0)),
            ("wt_amount", json!(0.0)),
            ("wt_attack_ms", json!(0.0)),
            ("wt_decay_ms", json!(500.0)),
            ("wt_sustain", json!(0.0)),
        ]
    },
};

/// 増えるシンセ。
pub struct NewSynth {
    /// 音源の種類の名前と、断るときの呼び方。
    pub name: &'static str,
    pub called: &'static str,
    /// 設定の名前の頭。
    pub prefix: &'static str,
    /// 増えた項目と、書き込む値。
    pub added: fn() -> Vec<(&'static str, Value)>,
}

impl NewSynth {
    pub fn check(&self, session: &Value) -> Result<(), Refusal> {
        self.find(session, "").map_or(Ok(()), |at| {
            Err(Refusal::Shape(format!(
                "{at} has {}, which that version does not have",
                self.called
            )))
        })
    }

    /// このシンセの設定か、それを選んだ音源か、どちらかを指すもの (変更、線と LFO の先、つまみの割り当て) のあるところ。
    fn find(&self, value: &Value, at: &str) -> Option<String> {
        match value {
            Value::Object(fields) => {
                if self.is_new(fields) {
                    return Some(at.to_owned());
                }
                let mut fields = fields.iter();
                fields.find_map(|(key, own)| self.find(own, &format!("{at}/{key}")))
            }
            Value::Array(items) => {
                let mut items = items.iter().enumerate();
                items.find_map(|(index, own)| self.find(own, &format!("{at}/{index}")))
            }
            _ => None,
        }
    }

    fn is_new(&self, fields: &Map<String, Value>) -> bool {
        let own = |key: &str| fields.get(key).and_then(Value::as_str).unwrap_or_default();
        // `before` と `after` は、名前の書き換えにもある。名前は、何と付けてあってもよい。
        let chosen =
            own("param") == "instrument" && [own("before"), own("after")].contains(&self.name);
        chosen
            || own("instrument") == self.name
            || own("param").starts_with(self.prefix)
            || fields.keys().any(|name| name.starts_with(self.prefix))
    }

    pub fn migrate(&self, session: &mut Value) {
        each_source(session, &mut |_, device| {
            if let Some(device) = device.as_object_mut() {
                for (name, value) in (self.added)() {
                    device.entry(name).or_insert(value);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings};
    use serde_json::{json, Value};

    use super::super::{v42_to_v43, Refusal};
    use super::{NewSynth, SYNTH};

    const SYNTHS: [&NewSynth; 2] = [&SYNTH, &v42_to_v43::SYNTH];

    fn session() -> Value {
        let source = || json!({"id": 2, "kind": "instrument", "instrument": "saw"});
        let gain = || json!({"id": 3, "kind": "gain", "gain_db": 0.0});
        let target = json!({"type": "device_param", "device": 2, "param": "fm_index"});
        let track =
            || json!({"id": 1, "devices": [gain(), source()], "lines": [{"target": target}]});
        let param =
            json!({"type": "param", "param": "instrument", "before": "saw", "after": "kick"});
        json!({
            "project": {"tracks": [track()]},
            "history": {
                "undo": [{"position": 1, "changes": [{"type": "track_added", "value": track()}, param]}],
                "redo": [{"position": 2, "changes": [{"type": "device_removed", "value": source()}]}],
            },
        })
    }

    const SOURCES: [&str; 3] = [
        "/project/tracks/0/devices/1",
        "/history/undo/0/changes/0/value/devices/1",
        "/history/redo/0/changes/0/value",
    ];
    const PARAM: &str = "/history/undo/0/changes/1";
    const TARGET: &str = "/project/tracks/0/lines/0/target";

    /// 書き込む値は、コアの既定の設定そのもの (片方だけを変えると、ここで落ちる)。ほかのところは何も変わらない。
    #[test]
    fn the_defaults_of_the_core_are_written_into_every_source_and_nowhere_else() {
        let fresh = serde_json::to_value(DeviceSettings::default_of(DeviceKind::Instrument));
        let fresh = fresh.expect("json");
        for synth in SYNTHS {
            let own = fresh.as_object().expect("object").keys();
            let own = own.filter(|name| name.starts_with(synth.prefix));
            assert_eq!(own.count(), (synth.added)().len());
            let mut migrated = session();
            synth.migrate(&mut migrated);
            for at in SOURCES {
                let device = migrated.pointer_mut(at).expect(at);
                for (name, _) in (synth.added)() {
                    assert_eq!(device[name], fresh[name], "{at} {name}");
                    device.as_object_mut().expect("object").remove(name);
                }
            }
            assert_eq!(migrated, session());
        }
    }

    #[test]
    fn an_older_file_with_anything_of_the_synth_is_refused_wherever_it_is() {
        for synth in SYNTHS {
            refuses_all_of(synth);
        }
    }

    fn refuses_all_of(synth: &NewSynth) {
        let added = (synth.added)();
        let param = added[1].0;
        assert_eq!(synth.check(&session()), Ok(()));
        let refused = |at: &str, key: &str, value: Value| {
            let mut file = session();
            file.pointer_mut(at).expect(at)[key] = value;
            let error = synth.check(&file);
            assert!(
                matches!(&error, Err(Refusal::Shape(why)) if why.starts_with(at)),
                "{at} {key}: {error:?}"
            );
        };
        for at in SOURCES {
            for (name, value) in added.clone() {
                refused(at, name, value);
            }
            refused(at, "instrument", json!(synth.name));
        }
        for (key, value) in [
            ("param", param),
            ("before", synth.name),
            ("after", synth.name),
        ] {
            refused(PARAM, key, json!(value));
        }
        refused(TARGET, "param", json!(param));
        let mut named = session();
        named["history"]["undo"][0]["changes"][1] =
            json!({"type": "track_name", "before": synth.name, "after": param});
        assert_eq!(synth.check(&named), Ok(()));
    }
}
