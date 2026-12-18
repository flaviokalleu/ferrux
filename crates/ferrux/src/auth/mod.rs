//! Autenticação do dispositivo: `ClientPayload` de registro e de login,
//! código QR e confirmação do pareamento (`pair-success`).

mod client_payload;
mod pair_code;
mod pairing;

pub use client_payload::{ClientConfig, DeviceRegistration, login_payload, registration_payload};
pub use pair_code::{
    CompanionFinish, CompanionHello, FinishRandom, PairCodeError, WRAPPED_KEY_LEN,
    companion_finish, companion_hello, normalize_phone,
};
pub use pairing::{
    PAIR_CLIENT_OTHER_WEB, PairError, PairSuccess, QR_LINK_PREFIX, pair_device_ack,
    pair_device_refs, pair_device_sign, pair_error, pair_success_jids, qr_code,
    verify_pair_success,
};
