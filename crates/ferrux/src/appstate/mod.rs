//! App State Sync: patches e snapshots `syncd` com LTHash e MACs, mutações
//! cifradas (whatsmeow `appstate/`). Validação estrita: um LTHash divergente
//! é erro (o whatsmeow tolera em alguns casos; ver `docs/auditoria.md`).

mod action;
mod hash;
mod keys;
mod patch;
mod proto;

pub use action::AppAction;
pub use hash::HashState;
pub use keys::AppStateKeys;
pub use patch::{
    AppStateError, Mutation, Operation, PendingMutation, decode_patch, decode_snapshot,
    encode_mutation, encode_patch,
};
