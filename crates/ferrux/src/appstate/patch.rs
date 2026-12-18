//! Leitura e escrita de snapshots e patches `syncd` (whatsmeow
//! `appstate/decode.go`, `encode.go`, `hash.go`).

use hmac::{Hmac, Mac};
use prost::Message as _;
use sha2::{Sha256, Sha512};

use super::action::AppAction;
use super::hash::HashState;
use super::keys::AppStateKeys;
use super::proto::{
    Blob, KeyId, SyncActionData, SyncdMutation, SyncdPatch, SyncdRecord, SyncdSnapshot,
    SyncdVersion,
};
use crate::signal::ratchet::{cbc_decrypt, cbc_encrypt};

const MAC_LEN: usize = 32;
const IV_LEN: usize = 16;
const MAX_MUTATIONS: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Set,
    Remove,
}

impl Operation {
    fn from_proto(value: Option<i32>) -> Result<Self, AppStateError> {
        match value.unwrap_or(0) {
            0 => Ok(Self::Set),
            1 => Ok(Self::Remove),
            _ => Err(AppStateError::Malformed),
        }
    }

    fn to_proto(self) -> i32 {
        match self {
            Self::Set => 0,
            Self::Remove => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppStateError {
    Malformed,
    /// Não há a chave de App State com este ID.
    MissingKey(Vec<u8>),
    /// Versão igual ou anterior à atual.
    StaleVersion,
    /// LTHash recalculado não bate com o `snapshotMAC`: é preciso uma sincronização completa.
    LtHashMismatch,
    PatchMacMismatch,
    ContentMacMismatch,
    IndexMacMismatch,
    DecryptionFailed,
}

impl std::fmt::Display for AppStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Malformed => "patch de App State malformado",
            Self::MissingKey(_) => "chave de App State ausente",
            Self::StaleVersion => "versão de App State antiga",
            Self::LtHashMismatch => "LTHash do App State divergente",
            Self::PatchMacMismatch => "MAC do patch inválido",
            Self::ContentMacMismatch => "MAC do conteúdo inválido",
            Self::IndexMacMismatch => "MAC do índice inválido",
            Self::DecryptionFailed => "falha ao decifrar a mutação",
        })
    }
}

impl std::error::Error for AppStateError {}

/// Mutação decifrada e verificada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mutation {
    pub operation: Operation,
    /// Índice JSON, ex.: `["mute", "5511...@s.whatsapp.net"]`.
    pub index: Vec<String>,
    pub index_mac: [u8; 32],
    /// Guarde por `index_mac` para remoções futuras.
    pub value_mac: [u8; 32],
    pub version: i32,
    pub timestamp: Option<i64>,
    pub action: AppAction,
}

fn hmac256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac =
        <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(key).expect("HMAC aceita qualquer chave");
    parts.iter().for_each(|p| mac.update(p));
    mac.finalize().into_bytes().into()
}

/// HMAC-SHA512 truncado (whatsmeow `generateContentMAC`).
fn content_mac(operation: Operation, data: &[u8], key_id: &[u8], key: &[u8]) -> [u8; 32] {
    let mut mac =
        <Hmac<Sha512> as hmac::KeyInit>::new_from_slice(key).expect("HMAC aceita qualquer chave");
    mac.update(&[operation.to_proto() as u8 + 1]);
    mac.update(key_id);
    mac.update(data);
    mac.update(&(key_id.len() as u64 + 1).to_be_bytes());
    mac.finalize().into_bytes()[..32]
        .try_into()
        .expect("32 bytes")
}

fn snapshot_mac(state: &HashState, name: &str, keys: &AppStateKeys) -> [u8; 32] {
    hmac256(
        &*keys.snapshot_mac,
        &[&state.hash, &state.version.to_be_bytes(), name.as_bytes()],
    )
}

fn patch_mac(
    snapshot_mac: &[u8],
    value_macs: &[[u8; 32]],
    version: u64,
    name: &str,
    keys: &AppStateKeys,
) -> [u8; 32] {
    let mut parts: Vec<&[u8]> = vec![snapshot_mac];
    parts.extend(value_macs.iter().map(|m| m.as_slice()));
    let version = version.to_be_bytes();
    parts.push(&version);
    parts.push(name.as_bytes());
    hmac256(&*keys.patch_mac, &parts)
}

fn equal(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

struct RawRecord<'a> {
    operation: Operation,
    index_mac: [u8; 32],
    value: &'a [u8],
    key_id: &'a [u8],
}

impl<'a> RawRecord<'a> {
    fn parse(operation: Operation, record: &'a SyncdRecord) -> Result<Self, AppStateError> {
        let index_mac = record
            .index
            .as_ref()
            .and_then(|b| b.blob.as_deref())
            .ok_or(AppStateError::Malformed)?;
        let value = record
            .value
            .as_ref()
            .and_then(|b| b.blob.as_deref())
            .ok_or(AppStateError::Malformed)?;
        let key_id = record
            .key_id
            .as_ref()
            .and_then(|k| k.id.as_deref())
            .ok_or(AppStateError::Malformed)?;
        if value.len() < IV_LEN * 2 + MAC_LEN {
            return Err(AppStateError::Malformed);
        }
        Ok(Self {
            operation,
            index_mac: index_mac.try_into().map_err(|_| AppStateError::Malformed)?,
            value,
            key_id,
        })
    }

    fn value_mac(&self) -> [u8; 32] {
        self.value[self.value.len() - MAC_LEN..]
            .try_into()
            .expect("32 bytes")
    }

    fn decode(
        &self,
        keys: &dyn Fn(&[u8]) -> Option<AppStateKeys>,
    ) -> Result<Mutation, AppStateError> {
        let k = keys(self.key_id).ok_or_else(|| AppStateError::MissingKey(self.key_id.to_vec()))?;
        let (content, value_mac) = self.value.split_at(self.value.len() - MAC_LEN);
        if !equal(
            &content_mac(self.operation, content, self.key_id, &*k.value_mac),
            value_mac,
        ) {
            return Err(AppStateError::ContentMacMismatch);
        }
        let (iv, ciphertext) = content.split_at(IV_LEN);
        let plaintext = cbc_decrypt(
            &k.value_encryption,
            iv.try_into().expect("16 bytes"),
            ciphertext,
        )
        .map_err(|_| AppStateError::DecryptionFailed)?;
        let data =
            SyncActionData::decode(plaintext.as_slice()).map_err(|_| AppStateError::Malformed)?;
        let index_bytes = data.index.ok_or(AppStateError::Malformed)?;
        if !equal(&hmac256(&*k.index, &[&index_bytes]), &self.index_mac) {
            return Err(AppStateError::IndexMacMismatch);
        }
        let index: Vec<String> =
            serde_json::from_slice(&index_bytes).map_err(|_| AppStateError::Malformed)?;
        let (timestamp, action) =
            AppAction::decode(&data.value.unwrap_or_default()).ok_or(AppStateError::Malformed)?;
        Ok(Mutation {
            operation: self.operation,
            index,
            index_mac: self.index_mac,
            value_mac: self.value_mac(),
            version: data.version.unwrap_or(0),
            timestamp,
            action,
        })
    }
}

/// Lê um snapshot completo da coleção `name` e devolve as mutações e o estado.
pub fn decode_snapshot(
    name: &str,
    bytes: &[u8],
    keys: &dyn Fn(&[u8]) -> Option<AppStateKeys>,
) -> Result<(Vec<Mutation>, HashState), AppStateError> {
    let snapshot = SyncdSnapshot::decode(bytes).map_err(|_| AppStateError::Malformed)?;
    if snapshot.records.len() > MAX_MUTATIONS {
        return Err(AppStateError::Malformed);
    }
    let records = snapshot
        .records
        .iter()
        .map(|r| RawRecord::parse(Operation::Set, r))
        .collect::<Result<Vec<_>, _>>()?;
    let mut state = HashState {
        version: snapshot
            .version
            .and_then(|v| v.version)
            .ok_or(AppStateError::Malformed)?,
        ..HashState::default()
    };
    state.subtract_then_add(
        &[],
        &records.iter().map(RawRecord::value_mac).collect::<Vec<_>>(),
    );
    let key_id = snapshot
        .key_id
        .and_then(|k| k.id)
        .ok_or(AppStateError::Malformed)?;
    let k = keys(&key_id).ok_or(AppStateError::MissingKey(key_id))?;
    if !equal(
        &snapshot_mac(&state, name, &k),
        snapshot.mac.as_deref().unwrap_or_default(),
    ) {
        return Err(AppStateError::LtHashMismatch);
    }
    let mutations = records
        .iter()
        .map(|r| r.decode(keys))
        .collect::<Result<_, _>>()?;
    Ok((mutations, state))
}

/// Aplica um patch ao estado `current`. `previous_value_mac` devolve o MAC de
/// valor gravado para um `index_mac` (de snapshots ou patches anteriores).
pub fn decode_patch(
    name: &str,
    bytes: &[u8],
    current: &HashState,
    keys: &dyn Fn(&[u8]) -> Option<AppStateKeys>,
    previous_value_mac: &dyn Fn(&[u8; 32]) -> Option<[u8; 32]>,
) -> Result<(Vec<Mutation>, HashState), AppStateError> {
    let patch = SyncdPatch::decode(bytes).map_err(|_| AppStateError::Malformed)?;
    if patch.mutations.len() > MAX_MUTATIONS {
        return Err(AppStateError::Malformed);
    }
    let version = patch
        .version
        .and_then(|v| v.version)
        .ok_or(AppStateError::Malformed)?;
    if version <= current.version {
        return Err(AppStateError::StaleVersion);
    }
    let records = patch
        .mutations
        .iter()
        .map(|m| {
            RawRecord::parse(
                Operation::from_proto(m.operation)?,
                m.record.as_ref().ok_or(AppStateError::Malformed)?,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut state = current.clone();
    state.version = version;
    let (removed, added) = hash_changes(&records, previous_value_mac);
    state.subtract_then_add(&removed, &added);

    let key_id = patch
        .key_id
        .and_then(|k| k.id)
        .ok_or(AppStateError::Malformed)?;
    let k = keys(&key_id).ok_or(AppStateError::MissingKey(key_id))?;
    let expected_snapshot = patch
        .snapshot_mac
        .as_deref()
        .ok_or(AppStateError::Malformed)?;
    if !equal(&snapshot_mac(&state, name, &k), expected_snapshot) {
        return Err(AppStateError::LtHashMismatch);
    }
    let value_macs: Vec<[u8; 32]> = records.iter().map(RawRecord::value_mac).collect();
    if !equal(
        &patch_mac(expected_snapshot, &value_macs, version, name, &k),
        patch.patch_mac.as_deref().unwrap_or_default(),
    ) {
        return Err(AppStateError::PatchMacMismatch);
    }
    let mutations = records
        .iter()
        .map(|r| r.decode(keys))
        .collect::<Result<_, _>>()?;
    Ok((mutations, state))
}

/// MACs a tirar e a somar no LTHash (whatsmeow `updateHash`): cada mutação
/// tira o valor anterior do mesmo índice, buscado antes no próprio patch.
fn hash_changes(
    records: &[RawRecord<'_>],
    previous_value_mac: &dyn Fn(&[u8; 32]) -> Option<[u8; 32]>,
) -> (Vec<[u8; 32]>, Vec<[u8; 32]>) {
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for (i, record) in records.iter().enumerate() {
        if record.operation == Operation::Set {
            added.push(record.value_mac());
        }
        let earlier = records[..i]
            .iter()
            .rev()
            .find(|r| r.index_mac == record.index_mac);
        let previous = match earlier {
            Some(r) if r.operation == Operation::Set => Some(r.value_mac()),
            Some(_) => None,
            None => previous_value_mac(&record.index_mac),
        };
        removed.extend(previous);
    }
    (removed, added)
}

/// Mutação a enviar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMutation {
    pub operation: Operation,
    pub index: Vec<String>,
    pub action: AppAction,
    pub version: i32,
    pub timestamp_ms: i64,
}

/// Cifra uma mutação (whatsmeow `EncodePatch`). `iv` deve ser aleatório.
pub fn encode_mutation(
    keys: &AppStateKeys,
    key_id: &[u8],
    mutation: &PendingMutation,
    iv: [u8; 16],
) -> Vec<u8> {
    let index = serde_json::to_vec(&mutation.index).expect("lista de strings serializa");
    let data = SyncActionData {
        index: Some(index.clone()),
        value: Some(mutation.action.encode(mutation.timestamp_ms)),
        padding: Some(Vec::new()),
        version: Some(mutation.version),
    };
    let mut content = iv.to_vec();
    content.extend(cbc_encrypt(
        &keys.value_encryption,
        &iv,
        &data.encode_to_vec(),
    ));
    let value_mac = content_mac(mutation.operation, &content, key_id, &*keys.value_mac);
    content.extend_from_slice(&value_mac);
    SyncdMutation {
        operation: Some(mutation.operation.to_proto()),
        record: Some(SyncdRecord {
            index: Some(Blob {
                blob: Some(hmac256(&*keys.index, &[&index]).to_vec()),
            }),
            value: Some(Blob {
                blob: Some(content),
            }),
            key_id: Some(KeyId {
                id: Some(key_id.to_vec()),
            }),
        }),
    }
    .encode_to_vec()
}

/// Monta um patch de saída sobre `current` (sem o campo de versão, que o
/// servidor atribui) e devolve o estado seguinte.
pub fn encode_patch(
    name: &str,
    keys: &AppStateKeys,
    key_id: &[u8],
    current: &HashState,
    mutations: &[PendingMutation],
    iv: &mut dyn FnMut() -> [u8; 16],
    previous_value_mac: &dyn Fn(&[u8; 32]) -> Option<[u8; 32]>,
) -> Result<(Vec<u8>, HashState), AppStateError> {
    let encoded: Vec<SyncdMutation> = mutations
        .iter()
        .map(|m| SyncdMutation::decode(encode_mutation(keys, key_id, m, iv()).as_slice()))
        .collect::<Result<_, _>>()
        .map_err(|_| AppStateError::Malformed)?;
    let records = encoded
        .iter()
        .map(|m| {
            RawRecord::parse(
                Operation::from_proto(m.operation)?,
                m.record.as_ref().ok_or(AppStateError::Malformed)?,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut state = current.clone();
    let (removed, added) = hash_changes(&records, previous_value_mac);
    state.subtract_then_add(&removed, &added);
    state.version += 1;
    let snapshot = snapshot_mac(&state, name, keys);
    let value_macs: Vec<[u8; 32]> = records.iter().map(RawRecord::value_mac).collect();
    let patch = SyncdPatch {
        version: None::<SyncdVersion>,
        patch_mac: Some(patch_mac(&snapshot, &value_macs, state.version, name, keys).to_vec()),
        snapshot_mac: Some(snapshot.to_vec()),
        key_id: Some(KeyId {
            id: Some(key_id.to_vec()),
        }),
        mutations: encoded.clone(),
    };
    Ok((patch.encode_to_vec(), state))
}
