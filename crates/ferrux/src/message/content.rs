//! Conteúdo da mensagem: conversão entre os tipos do Ferrux e `waE2E.Message`
//! (whatsmeow `send.go` `BuildEdit`, `BuildRevoke`, `BuildReaction`).

use prost::Message as _;

use super::proto::*;

/// Identifica a mensagem alvo de reação, edição ou exclusão.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MessageKey {
    pub remote_jid: String,
    pub from_me: bool,
    pub id: String,
    pub participant: Option<String>,
}

/// Citação de uma mensagem anterior.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    pub stanza_id: String,
    pub participant: String,
    /// Texto da mensagem citada.
    pub text: String,
}

/// Contexto opcional de um texto.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextContext {
    /// JIDs mencionados.
    pub mentions: Vec<String>,
    pub quote: Option<Quote>,
    /// Vezes que foi encaminhada; 0 = não encaminhada.
    pub forwarding_score: u32,
    /// Duração da mensagem temporária em segundos; 0 = permanente.
    pub expiration: u32,
}

impl TextContext {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Aviso de um bloco de histórico a baixar do servidor de mídia
/// (`HistorySyncNotification`). Contém a chave do arquivo.
#[derive(Clone, PartialEq, Eq)]
pub struct HistoryNotification {
    pub direct_path: String,
    pub media_key: [u8; 32],
    pub file_sha256: [u8; 32],
    pub file_enc_sha256: [u8; 32],
    pub file_length: u64,
    pub sync_type: i32,
    pub chunk_order: u32,
    pub progress: u32,
}

impl std::fmt::Debug for HistoryNotification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryNotification")
            .field("sync_type", &self.sync_type)
            .field("chunk_order", &self.chunk_order)
            .finish_non_exhaustive()
    }
}

impl HistoryNotification {
    fn parse(p: HistorySyncNotificationProto) -> Option<Self> {
        let fixed = |b: Option<Vec<u8>>| -> Option<[u8; 32]> { b?.as_slice().try_into().ok() };
        Some(Self {
            direct_path: p.direct_path?,
            media_key: fixed(p.media_key)?,
            file_sha256: fixed(p.file_sha256)?,
            file_enc_sha256: fixed(p.file_enc_sha256)?,
            file_length: p.file_length.unwrap_or(0),
            sync_type: p.sync_type.unwrap_or(0),
            chunk_order: p.chunk_order.unwrap_or(0),
            progress: p.progress.unwrap_or(0),
        })
    }
}

/// Coordenadas em graus, validadas na leitura.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
}

impl Coordinates {
    fn parse(latitude: Option<f64>, longitude: Option<f64>) -> Option<Self> {
        let (latitude, longitude) = (latitude?, longitude?);
        ((-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude)).then_some(
            Self {
                latitude,
                longitude,
            },
        )
    }
}

/// Conteúdo reconhecido pelo Ferrux.
#[derive(Clone, PartialEq)]
pub enum MessageContent {
    Text {
        text: String,
        context: TextContext,
    },
    /// Reação; `emoji` vazio remove a reação.
    Reaction {
        key: MessageKey,
        emoji: String,
        timestamp_ms: i64,
    },
    /// Novo texto para uma mensagem própria.
    Edit {
        key: MessageKey,
        text: String,
        timestamp_ms: i64,
    },
    /// Exclusão para todos (`from_me` falso = exclusão por administrador).
    Revoke {
        key: MessageKey,
    },
    Contact {
        display_name: String,
        vcard: String,
    },
    Location {
        at: Coordinates,
        name: Option<String>,
        address: Option<String>,
    },
    LiveLocation {
        at: Coordinates,
        caption: Option<String>,
        sequence: i64,
    },
    /// Bloco de histórico disponível (só leitura; vem dos próprios dispositivos).
    HistorySync(Box<HistoryNotification>),
    /// Pedido ao aparelho principal das mensagens que não deu para decifrar
    /// (whatsmeow `BuildUnavailableMessageRequest`).
    RequestUnavailable {
        keys: Vec<MessageKey>,
    },
    /// Resposta do aparelho principal a esse pedido (`request_id` = ID da
    /// stanza do pedido), com as mensagens já decifradas.
    UnavailableResponse {
        request_id: String,
        messages: Vec<crate::history::HistoryMessage>,
    },
    /// Tipo ainda não tratado.
    Unsupported,
}

impl std::fmt::Debug for MessageContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Text { .. } => "Text(..)",
            Self::Reaction { .. } => "Reaction(..)",
            Self::Edit { .. } => "Edit(..)",
            Self::Revoke { .. } => "Revoke(..)",
            Self::Contact { .. } => "Contact(..)",
            Self::Location { .. } => "Location(..)",
            Self::LiveLocation { .. } => "LiveLocation(..)",
            Self::HistorySync(_) => "HistorySync(..)",
            Self::RequestUnavailable { .. } => "RequestUnavailable(..)",
            Self::UnavailableResponse { .. } => "UnavailableResponse(..)",
            Self::Unsupported => "Unsupported",
        })
    }
}

fn key_to_proto(key: &MessageKey) -> MessageKeyProto {
    MessageKeyProto {
        remote_jid: Some(key.remote_jid.clone()),
        from_me: Some(key.from_me),
        id: Some(key.id.clone()),
        participant: key.participant.clone(),
    }
}

fn key_from_proto(key: Option<MessageKeyProto>) -> MessageKey {
    let key = key.unwrap_or_default();
    MessageKey {
        remote_jid: key.remote_jid.unwrap_or_default(),
        from_me: key.from_me.unwrap_or(false),
        id: key.id.unwrap_or_default(),
        participant: key.participant,
    }
}

fn conversation(text: &str) -> MessageProto {
    MessageProto {
        conversation: Some(text.to_owned()),
        ..Default::default()
    }
}

fn text_proto(text: &str, context: &TextContext) -> MessageProto {
    if context.is_empty() {
        return conversation(text);
    }
    let quote = context.quote.as_ref();
    let nonzero = |v: u32| (v != 0).then_some(v);
    MessageProto {
        extended_text: Some(ExtendedTextProto {
            text: Some(text.to_owned()),
            context: Some(ContextInfoProto {
                stanza_id: quote.map(|q| q.stanza_id.clone()),
                participant: quote.map(|q| q.participant.clone()),
                quoted_message: quote.map(|q| Box::new(conversation(&q.text))),
                mentioned_jid: context.mentions.clone(),
                forwarding_score: nonzero(context.forwarding_score),
                is_forwarded: (context.forwarding_score != 0).then_some(true),
                expiration: nonzero(context.expiration),
            }),
        }),
        ..Default::default()
    }
}

fn plain_text(message: &MessageProto) -> Option<String> {
    message
        .conversation
        .clone()
        .or_else(|| message.extended_text.as_ref()?.text.clone())
}

fn protocol(key: &MessageKey, kind: i32) -> ProtocolProto {
    ProtocolProto {
        key: Some(key_to_proto(key)),
        kind: Some(kind),
        ..Default::default()
    }
}

impl MessageContent {
    pub fn encode(&self) -> Vec<u8> {
        let proto = match self {
            Self::Text { text, context } => text_proto(text, context),
            Self::Reaction {
                key,
                emoji,
                timestamp_ms,
            } => MessageProto {
                reaction: Some(ReactionProto {
                    key: Some(key_to_proto(key)),
                    text: Some(emoji.clone()),
                    sender_timestamp_ms: Some(*timestamp_ms),
                }),
                ..Default::default()
            },
            Self::Edit {
                key,
                text,
                timestamp_ms,
            } => MessageProto {
                edited: Some(Box::new(FutureProofProto {
                    message: Some(MessageProto {
                        protocol: Some(Box::new(ProtocolProto {
                            edited_message: Some(conversation(text)),
                            timestamp_ms: Some(*timestamp_ms),
                            ..protocol(key, PROTOCOL_MESSAGE_EDIT)
                        })),
                        ..Default::default()
                    }),
                })),
                ..Default::default()
            },
            Self::Revoke { key } => MessageProto {
                protocol: Some(Box::new(protocol(key, PROTOCOL_REVOKE))),
                ..Default::default()
            },
            Self::Contact {
                display_name,
                vcard,
            } => MessageProto {
                contact: Some(ContactProto {
                    display_name: Some(display_name.clone()),
                    vcard: Some(vcard.clone()),
                }),
                ..Default::default()
            },
            Self::Location { at, name, address } => MessageProto {
                location: Some(LocationProto {
                    latitude: Some(at.latitude),
                    longitude: Some(at.longitude),
                    name: name.clone(),
                    address: address.clone(),
                }),
                ..Default::default()
            },
            Self::LiveLocation {
                at,
                caption,
                sequence,
            } => MessageProto {
                live_location: Some(LiveLocationProto {
                    latitude: Some(at.latitude),
                    longitude: Some(at.longitude),
                    caption: caption.clone(),
                    sequence_number: Some(*sequence),
                }),
                ..Default::default()
            },
            Self::RequestUnavailable { keys } => MessageProto {
                protocol: Some(Box::new(ProtocolProto {
                    kind: Some(PROTOCOL_PEER_REQUEST),
                    peer_request: Some(PeerRequestProto {
                        kind: Some(PEER_PLACEHOLDER_RESEND),
                        placeholder_resend: keys
                            .iter()
                            .map(|k| PlaceholderResendRequestProto {
                                key: Some(key_to_proto(k)),
                            })
                            .collect(),
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            },
            Self::UnavailableResponse {
                request_id,
                messages,
            } => MessageProto {
                protocol: Some(Box::new(ProtocolProto {
                    kind: Some(PROTOCOL_PEER_RESPONSE),
                    peer_response: Some(PeerResponseProto {
                        kind: Some(PEER_PLACEHOLDER_RESEND),
                        stanza_id: Some(request_id.clone()),
                        results: messages
                            .iter()
                            .map(|m| PeerResultProto {
                                placeholder_resend: Some(PlaceholderResendResponseProto {
                                    web_message_info: Some(crate::history::encode_web_message(m)),
                                }),
                            })
                            .collect(),
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            },
            Self::HistorySync(_) | Self::Unsupported => MessageProto::default(),
        };
        proto.encode_to_vec()
    }

    /// Lê o conteúdo; `None` se os bytes não forem um `Message` válido.
    /// Mensagens temporárias e de visualização única são desembrulhadas.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        MessageProto::decode(bytes).ok().map(Self::from_proto)
    }

    fn from_proto(proto: MessageProto) -> Self {
        let wrapped = proto.ephemeral.or(proto.view_once).or(proto.view_once_v2);
        if let Some(inner) = wrapped.and_then(|w| w.message) {
            return Self::from_proto(inner);
        }
        if let Some(inner) = proto.edited.and_then(|w| w.message) {
            return Self::from_proto(inner);
        }
        if let Some(text) = proto.conversation {
            return Self::Text {
                text,
                context: TextContext::default(),
            };
        }
        if let Some(ext) = proto.extended_text {
            let c = ext.context.unwrap_or_default();
            let quote = match (c.stanza_id, c.participant) {
                (Some(stanza_id), Some(participant)) => Some(Quote {
                    stanza_id,
                    participant,
                    text: c
                        .quoted_message
                        .and_then(|m| plain_text(&m))
                        .unwrap_or_default(),
                }),
                _ => None,
            };
            let forwarding_score = match (c.is_forwarded, c.forwarding_score) {
                (_, Some(score)) if score > 0 => score,
                (Some(true), _) => 1,
                _ => 0,
            };
            let context = TextContext {
                mentions: c.mentioned_jid,
                quote,
                forwarding_score,
                expiration: c.expiration.unwrap_or(0),
            };
            return Self::Text {
                text: ext.text.unwrap_or_default(),
                context,
            };
        }
        if let Some(reaction) = proto.reaction {
            return Self::Reaction {
                key: key_from_proto(reaction.key),
                emoji: reaction.text.unwrap_or_default(),
                timestamp_ms: reaction.sender_timestamp_ms.unwrap_or(0),
            };
        }
        if let Some(p) = proto.protocol {
            let p = *p;
            return match p.kind {
                Some(PROTOCOL_REVOKE) if p.key.is_some() => Self::Revoke {
                    key: key_from_proto(p.key),
                },
                Some(PROTOCOL_MESSAGE_EDIT) => match p.edited_message.as_ref().and_then(plain_text)
                {
                    Some(text) => Self::Edit {
                        key: key_from_proto(p.key),
                        text,
                        timestamp_ms: p.timestamp_ms.unwrap_or(0),
                    },
                    None => Self::Unsupported,
                },
                Some(PROTOCOL_PEER_REQUEST) => match p.peer_request {
                    Some(r) if r.kind == Some(PEER_PLACEHOLDER_RESEND) => {
                        Self::RequestUnavailable {
                            keys: r
                                .placeholder_resend
                                .into_iter()
                                .map(|x| key_from_proto(x.key))
                                .collect(),
                        }
                    }
                    _ => Self::Unsupported,
                },
                // Itens ilegíveis são omitidos, como no whatsmeow (`handlePlaceholderResendResponse`).
                Some(PROTOCOL_PEER_RESPONSE) => match p.peer_response {
                    Some(r) if r.kind == Some(PEER_PLACEHOLDER_RESEND) => {
                        Self::UnavailableResponse {
                            request_id: r.stanza_id.unwrap_or_default(),
                            messages: r
                                .results
                                .iter()
                                .filter_map(|x| {
                                    crate::history::decode_web_message(
                                        x.placeholder_resend.as_ref()?.web_message_info.as_ref()?,
                                    )
                                })
                                .collect(),
                        }
                    }
                    _ => Self::Unsupported,
                },
                Some(PROTOCOL_HISTORY_SYNC_NOTIFICATION) => p
                    .history_sync_notification
                    .and_then(HistoryNotification::parse)
                    .map_or(Self::Unsupported, |n| Self::HistorySync(Box::new(n))),
                _ => Self::Unsupported,
            };
        }
        if let Some(c) = proto.contact {
            return Self::Contact {
                display_name: c.display_name.unwrap_or_default(),
                vcard: c.vcard.unwrap_or_default(),
            };
        }
        if let Some(l) = proto.location {
            return match Coordinates::parse(l.latitude, l.longitude) {
                Some(at) => Self::Location {
                    at,
                    name: l.name,
                    address: l.address,
                },
                None => Self::Unsupported,
            };
        }
        if let Some(l) = proto.live_location {
            return match Coordinates::parse(l.latitude, l.longitude) {
                Some(at) => Self::LiveLocation {
                    at,
                    caption: l.caption,
                    sequence: l.sequence_number.unwrap_or(0),
                },
                None => Self::Unsupported,
            };
        }
        Self::Unsupported
    }

    /// Atributo `type` da stanza (whatsmeow `getTypeFromMessage`).
    pub fn stanza_type(&self) -> &'static str {
        match self {
            Self::Reaction { .. } => "reaction",
            _ => "text",
        }
    }

    /// Atributo `edit` da stanza (whatsmeow `getEditAttribute`).
    pub fn edit_attribute(&self) -> Option<&'static str> {
        match self {
            Self::Edit { .. } => Some("1"),
            Self::Revoke { key } if key.from_me => Some("7"),
            Self::Revoke { .. } => Some("8"),
            _ => None,
        }
    }
}

/// Embrulha uma mensagem já serializada para os outros dispositivos da conta.
pub fn wrap_device_sent(destination_jid: &str, message: &[u8]) -> Vec<u8> {
    DeviceSentEnvelope {
        device_sent: Some(DeviceSentProto {
            destination_jid: Some(destination_jid.to_owned()),
            message: Some(message.to_vec()),
        }),
    }
    .encode_to_vec()
}

/// Destino e mensagem interna de uma `deviceSentMessage`, se houver.
pub fn unwrap_device_sent(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    let envelope = DeviceSentEnvelope::decode(bytes).ok()?.device_sent?;
    Some((envelope.destination_jid?, envelope.message?))
}

/// `Message` só com a distribuição da Sender Key, enviada a cada dispositivo
/// do grupo pela sessão 1:1 (whatsmeow `sendGroup`).
pub fn sender_key_distribution_message(group_jid: &str, distribution: &[u8]) -> Vec<u8> {
    MessageProto {
        sender_key_distribution: Some(SenderKeyDistributionProto {
            group_id: Some(group_jid.to_owned()),
            axolotl: Some(distribution.to_vec()),
        }),
        ..Default::default()
    }
    .encode_to_vec()
}

/// Grupo e distribuição da Sender Key contidos numa mensagem, se houver.
pub fn parse_sender_key_distribution(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    let skdm = MessageProto::decode(bytes).ok()?.sender_key_distribution?;
    Some((skdm.group_id?, skdm.axolotl?))
}

/// Serializa uma `MessageKey`.
pub(crate) fn encode_key(key: &MessageKey) -> Vec<u8> {
    key_to_proto(key).encode_to_vec()
}

/// Lê uma `MessageKey` serializada (usada no History Sync).
pub(crate) fn decode_key(bytes: &[u8]) -> Option<MessageKey> {
    MessageKeyProto::decode(bytes)
        .ok()
        .map(|k| key_from_proto(Some(k)))
}
