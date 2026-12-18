//! Ações de App State reconhecidas (`SyncActionValue`).

use prost::Message as _;

use super::proto::{ContactAction, Flag, MuteAction, PushNameSetting, SyncActionValue};

/// Ação de uma mutação. `Unsupported` guarda os bytes para o chamador.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppAction {
    Mute {
        muted: bool,
        until: Option<i64>,
    },
    Pin(bool),
    Archive(bool),
    MarkRead(bool),
    Contact {
        full_name: Option<String>,
        first_name: Option<String>,
    },
    PushName(String),
    Unsupported,
}

impl AppAction {
    pub(super) fn decode(bytes: &[u8]) -> Option<(Option<i64>, Self)> {
        let v = SyncActionValue::decode(bytes).ok()?;
        let flag = |f: Option<Flag>| f.map(|f| f.value.unwrap_or(false));
        let action = if let Some(m) = v.mute {
            Self::Mute {
                muted: m.muted.unwrap_or(false),
                until: m.mute_end_timestamp,
            }
        } else if let Some(p) = flag(v.pin) {
            Self::Pin(p)
        } else if let Some(a) = flag(v.archive) {
            Self::Archive(a)
        } else if let Some(r) = flag(v.mark_read) {
            Self::MarkRead(r)
        } else if let Some(c) = v.contact {
            Self::Contact {
                full_name: c.full_name,
                first_name: c.first_name,
            }
        } else if let Some(n) = v.push_name {
            Self::PushName(n.name.unwrap_or_default())
        } else {
            Self::Unsupported
        };
        Some((v.timestamp, action))
    }

    pub(super) fn encode(&self, timestamp_ms: i64) -> Vec<u8> {
        let flag = |value: bool| Some(Flag { value: Some(value) });
        let mut v = SyncActionValue {
            timestamp: Some(timestamp_ms),
            ..Default::default()
        };
        match self {
            Self::Mute { muted, until } => {
                v.mute = Some(MuteAction {
                    muted: Some(*muted),
                    mute_end_timestamp: *until,
                });
            }
            Self::Pin(p) => v.pin = flag(*p),
            Self::Archive(a) => v.archive = flag(*a),
            Self::MarkRead(r) => v.mark_read = flag(*r),
            Self::Contact {
                full_name,
                first_name,
            } => {
                v.contact = Some(ContactAction {
                    full_name: full_name.clone(),
                    first_name: first_name.clone(),
                });
            }
            Self::PushName(name) => {
                v.push_name = Some(PushNameSetting {
                    name: Some(name.clone()),
                })
            }
            Self::Unsupported => {}
        }
        v.encode_to_vec()
    }
}
