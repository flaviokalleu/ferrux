//! Subconjunto de `waServerSync` e `waSyncAction` (whatsmeow `proto/`).

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SyncdVersion {
    #[prost(uint64, optional, tag = "1")]
    pub version: Option<u64>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct KeyId {
    #[prost(bytes = "vec", optional, tag = "1")]
    pub id: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct Blob {
    #[prost(bytes = "vec", optional, tag = "1")]
    pub blob: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SyncdRecord {
    #[prost(message, optional, tag = "1")]
    pub index: Option<Blob>,
    #[prost(message, optional, tag = "2")]
    pub value: Option<Blob>,
    #[prost(message, optional, tag = "3")]
    pub key_id: Option<KeyId>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SyncdMutation {
    #[prost(int32, optional, tag = "1")]
    pub operation: Option<i32>,
    #[prost(message, optional, tag = "2")]
    pub record: Option<SyncdRecord>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SyncdPatch {
    #[prost(message, optional, tag = "1")]
    pub version: Option<SyncdVersion>,
    #[prost(message, repeated, tag = "2")]
    pub mutations: Vec<SyncdMutation>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub snapshot_mac: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "5")]
    pub patch_mac: Option<Vec<u8>>,
    #[prost(message, optional, tag = "6")]
    pub key_id: Option<KeyId>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SyncdSnapshot {
    #[prost(message, optional, tag = "1")]
    pub version: Option<SyncdVersion>,
    #[prost(message, repeated, tag = "2")]
    pub records: Vec<SyncdRecord>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub mac: Option<Vec<u8>>,
    #[prost(message, optional, tag = "4")]
    pub key_id: Option<KeyId>,
}

/// `SyncActionData`; o valor fica em bytes e é lido em `action.rs`.
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SyncActionData {
    #[prost(bytes = "vec", optional, tag = "1")]
    pub index: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub value: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub padding: Option<Vec<u8>>,
    #[prost(int32, optional, tag = "4")]
    pub version: Option<i32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SyncActionValue {
    #[prost(int64, optional, tag = "1")]
    pub timestamp: Option<i64>,
    #[prost(message, optional, tag = "3")]
    pub contact: Option<ContactAction>,
    #[prost(message, optional, tag = "4")]
    pub mute: Option<MuteAction>,
    #[prost(message, optional, tag = "5")]
    pub pin: Option<Flag>,
    #[prost(message, optional, tag = "7")]
    pub push_name: Option<PushNameSetting>,
    #[prost(message, optional, tag = "17")]
    pub archive: Option<Flag>,
    #[prost(message, optional, tag = "20")]
    pub mark_read: Option<Flag>,
}

/// `PinAction`, `ArchiveChatAction` e `MarkChatAsReadAction` têm o booleano no campo 1.
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct Flag {
    #[prost(bool, optional, tag = "1")]
    pub value: Option<bool>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct MuteAction {
    #[prost(bool, optional, tag = "1")]
    pub muted: Option<bool>,
    #[prost(int64, optional, tag = "2")]
    pub mute_end_timestamp: Option<i64>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct ContactAction {
    #[prost(string, optional, tag = "1")]
    pub full_name: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub first_name: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct PushNameSetting {
    #[prost(string, optional, tag = "1")]
    pub name: Option<String>,
}
