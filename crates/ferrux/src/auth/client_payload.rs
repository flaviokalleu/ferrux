//! `ClientPayload` (whatsmeow `store/clientpayload.go`, campos de
//! `proto/waWa6/WAWebProtobufsWa6.proto`) e `DeviceProps`
//! (`proto/waCompanionReg`). Só os campos que o cliente preenche.

use md5::{Digest, Md5};
use prost::Message;

use crate::signal::DJB_TYPE;

/// Versão do cliente web e identificação do dispositivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    /// Versão do WhatsApp Web. O servidor recusa versões antigas; atualize
    /// quando a conexão for rejeitada por versão.
    pub wa_version: [u32; 3],
    /// Nome mostrado em "Dispositivos conectados" (`DeviceProps.os`).
    pub os_name: String,
    pub locale_language: String,
    pub locale_country: String,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            // Versão usada pelo whatsmeow @ 6986d870 (store.waVersion).
            wa_version: [2, 3000, 1_059_353_698],
            os_name: "Ferrux".to_owned(),
            locale_language: "en".to_owned(),
            locale_country: "US".to_owned(),
        }
    }
}

impl ClientConfig {
    fn version_string(&self) -> String {
        let [a, b, c] = self.wa_version;
        format!("{a}.{b}.{c}")
    }
}

/// Chaves públicas enviadas no registro de um novo dispositivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRegistration {
    pub registration_id: u32,
    pub identity_public: [u8; 32],
    pub signed_pre_key_id: u32,
    pub signed_pre_key_public: [u8; 32],
    pub signed_pre_key_signature: [u8; 64],
}

const PLATFORM_WEB: i32 = 14;
const RELEASE_CHANNEL_RELEASE: i32 = 0;
const WEB_SUB_PLATFORM_BROWSER: i32 = 0;
const CONNECT_TYPE_WIFI_UNKNOWN: i32 = 1;
const CONNECT_REASON_USER_ACTIVATED: i32 = 1;
const DEVICE_PLATFORM_UNKNOWN: i32 = 0;

#[derive(Clone, PartialEq, Message)]
struct AppVersion {
    #[prost(uint32, optional, tag = "1")]
    primary: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    secondary: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    tertiary: Option<u32>,
}

impl AppVersion {
    fn new([primary, secondary, tertiary]: [u32; 3]) -> Self {
        Self {
            primary: Some(primary),
            secondary: Some(secondary),
            tertiary: Some(tertiary),
        }
    }
}

#[derive(Clone, PartialEq, Message)]
struct UserAgent {
    #[prost(int32, optional, tag = "1")]
    platform: Option<i32>,
    #[prost(message, optional, tag = "2")]
    app_version: Option<AppVersion>,
    #[prost(string, optional, tag = "3")]
    mcc: Option<String>,
    #[prost(string, optional, tag = "4")]
    mnc: Option<String>,
    #[prost(string, optional, tag = "5")]
    os_version: Option<String>,
    #[prost(string, optional, tag = "6")]
    manufacturer: Option<String>,
    #[prost(string, optional, tag = "7")]
    device: Option<String>,
    #[prost(string, optional, tag = "8")]
    os_build_number: Option<String>,
    #[prost(int32, optional, tag = "10")]
    release_channel: Option<i32>,
    #[prost(string, optional, tag = "11")]
    locale_language: Option<String>,
    #[prost(string, optional, tag = "12")]
    locale_country: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
struct WebInfo {
    #[prost(int32, optional, tag = "4")]
    web_sub_platform: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
struct DevicePairingData {
    #[prost(bytes = "vec", optional, tag = "1")]
    e_regid: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    e_keytype: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "3")]
    e_ident: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "4")]
    e_skey_id: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "5")]
    e_skey_val: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "6")]
    e_skey_sig: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "7")]
    build_hash: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "8")]
    device_props: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
struct ClientPayload {
    #[prost(uint64, optional, tag = "1")]
    username: Option<u64>,
    #[prost(bool, optional, tag = "3")]
    passive: Option<bool>,
    #[prost(message, optional, tag = "5")]
    user_agent: Option<UserAgent>,
    #[prost(message, optional, tag = "6")]
    web_info: Option<WebInfo>,
    #[prost(int32, optional, tag = "12")]
    connect_type: Option<i32>,
    #[prost(int32, optional, tag = "13")]
    connect_reason: Option<i32>,
    #[prost(uint32, optional, tag = "18")]
    device: Option<u32>,
    #[prost(message, optional, tag = "19")]
    device_pairing_data: Option<DevicePairingData>,
    #[prost(int32, optional, tag = "24")]
    lc: Option<i32>,
    #[prost(bool, optional, tag = "33")]
    pull: Option<bool>,
    #[prost(bool, optional, tag = "41")]
    lid_db_migrated: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
struct HistorySyncConfig {
    #[prost(uint32, optional, tag = "3")]
    storage_quota_mb: Option<u32>,
    #[prost(bool, optional, tag = "4")]
    inline_initial_payload_in_e2ee_msg: Option<bool>,
    #[prost(bool, optional, tag = "6")]
    support_call_log_history: Option<bool>,
    #[prost(bool, optional, tag = "7")]
    support_bot_user_agent_chat_history: Option<bool>,
    #[prost(bool, optional, tag = "8")]
    support_cag_reactions_and_polls: Option<bool>,
    #[prost(bool, optional, tag = "9")]
    support_biz_hosted_msg: Option<bool>,
    #[prost(bool, optional, tag = "10")]
    support_recent_sync_chunk_message_count_tuning: Option<bool>,
    #[prost(bool, optional, tag = "11")]
    support_hosted_group_msg: Option<bool>,
    #[prost(bool, optional, tag = "12")]
    support_fbid_bot_chat_history: Option<bool>,
    #[prost(bool, optional, tag = "14")]
    support_message_association: Option<bool>,
    #[prost(bool, optional, tag = "15")]
    support_group_history: Option<bool>,
    #[prost(uint32, optional, tag = "19")]
    thumbnail_sync_days_limit: Option<u32>,
    #[prost(bool, optional, tag = "21")]
    support_manus_history: Option<bool>,
    #[prost(bool, optional, tag = "22")]
    support_hatch_history: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
struct DeviceProps {
    #[prost(string, optional, tag = "1")]
    os: Option<String>,
    #[prost(message, optional, tag = "2")]
    version: Option<AppVersion>,
    #[prost(int32, optional, tag = "3")]
    platform_type: Option<i32>,
    #[prost(bool, optional, tag = "4")]
    require_full_sync: Option<bool>,
    #[prost(message, optional, tag = "5")]
    history_sync_config: Option<HistorySyncConfig>,
}

fn base_payload(config: &ClientConfig) -> ClientPayload {
    let text = |s: &str| Some(s.to_owned());
    ClientPayload {
        user_agent: Some(UserAgent {
            platform: Some(PLATFORM_WEB),
            app_version: Some(AppVersion::new(config.wa_version)),
            mcc: text("000"),
            mnc: text("000"),
            os_version: text("0.1"),
            manufacturer: text(""),
            device: text("Desktop"),
            os_build_number: text("0.1"),
            release_channel: Some(RELEASE_CHANNEL_RELEASE),
            locale_language: Some(config.locale_language.clone()),
            locale_country: Some(config.locale_country.clone()),
        }),
        web_info: Some(WebInfo {
            web_sub_platform: Some(WEB_SUB_PLATFORM_BROWSER),
        }),
        connect_type: Some(CONNECT_TYPE_WIFI_UNKNOWN),
        connect_reason: Some(CONNECT_REASON_USER_ACTIVATED),
        ..Default::default()
    }
}

/// Recursos de histórico anunciados ao celular (os mesmos do whatsmeow).
fn device_props(config: &ClientConfig) -> DeviceProps {
    let yes = Some(true);
    DeviceProps {
        os: Some(config.os_name.clone()),
        version: Some(AppVersion::new([0, 1, 0])),
        platform_type: Some(DEVICE_PLATFORM_UNKNOWN),
        require_full_sync: Some(false),
        history_sync_config: Some(HistorySyncConfig {
            storage_quota_mb: Some(10240),
            inline_initial_payload_in_e2ee_msg: yes,
            support_call_log_history: yes,
            support_bot_user_agent_chat_history: yes,
            support_cag_reactions_and_polls: yes,
            support_biz_hosted_msg: yes,
            support_recent_sync_chunk_message_count_tuning: yes,
            support_hosted_group_msg: yes,
            support_fbid_bot_chat_history: yes,
            support_message_association: yes,
            support_group_history: yes,
            thumbnail_sync_days_limit: Some(60),
            support_manus_history: yes,
            support_hatch_history: yes,
        }),
    }
}

/// Carga de um dispositivo ainda não pareado (leva as chaves públicas).
pub fn registration_payload(config: &ClientConfig, device: &DeviceRegistration) -> Vec<u8> {
    let build_hash = Md5::digest(config.version_string().as_bytes());
    let mut payload = base_payload(config);
    payload.passive = Some(false);
    payload.pull = Some(false);
    payload.device_pairing_data = Some(DevicePairingData {
        e_regid: Some(device.registration_id.to_be_bytes().to_vec()),
        e_keytype: Some(vec![DJB_TYPE]),
        e_ident: Some(device.identity_public.to_vec()),
        // O ID da prekey assinada vai em 3 bytes big-endian.
        e_skey_id: Some(device.signed_pre_key_id.to_be_bytes()[1..].to_vec()),
        e_skey_val: Some(device.signed_pre_key_public.to_vec()),
        e_skey_sig: Some(device.signed_pre_key_signature.to_vec()),
        build_hash: Some(build_hash.to_vec()),
        device_props: Some(device_props(config).encode_to_vec()),
    });
    payload.encode_to_vec()
}

/// Carga de login de um dispositivo já pareado.
pub fn login_payload(config: &ClientConfig, user: u64, device: u32) -> Vec<u8> {
    let mut payload = base_payload(config);
    payload.username = Some(user);
    payload.device = Some(device);
    payload.passive = Some(true);
    payload.pull = Some(true);
    payload.lid_db_migrated = Some(true);
    payload.lc = Some(1);
    payload.encode_to_vec()
}
