//! Laço de uma sessão conectada: despacha os nós recebidos, confirma
//! (`receipt`/`ack`), responde ao ping do servidor, envia keepalive e termina
//! por desligamento, erro do servidor ou keepalive sem resposta.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::time::Duration;

use super::connection::{ConnectionError, NodeStream};
use super::request::{REQUEST_TIMEOUT, Request, RequestError};
use crate::device::{Device, DeviceError, Event, UndecryptableReason};
use crate::group::{GroupNotification, parse_group_notification};
use crate::message::{
    Receipt, ReceiptKind, ack_for, parse_prekey_response, parse_receipt, prekey_query, receipt_for,
    retry_receipt,
};
use crate::newsletter::{NewsletterLiveUpdate, parse_live_update};
use crate::presence::{ChatStateUpdate, PresenceUpdate, parse_chat_state, parse_presence};
use crate::reconnect::{Disconnect, classify_connect_failure, classify_stream_error};
use crate::store::StateStore;
use crate::{AttrValue, Content, Jid, Node};

/// Intervalo do keepalive (whatsmeow `KeepAliveIntervalMin`).
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(20);

/// Evento entregue ao consumidor durante a sessão.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ClientEvent {
    /// `<success>`: login aceito.
    Connected,
    Device(Event),
    Receipt(Receipt),
    Presence(PresenceUpdate),
    ChatState(ChatStateUpdate),
    Group(GroupNotification),
    /// Contagens novas de um canal com atualizações ao vivo ligadas.
    NewsletterLiveUpdate(NewsletterLiveUpdate),
}

/// Motivo do fim da sessão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEnd {
    Shutdown,
    Disconnected(Disconnect),
    /// O servidor não respondeu ao keepalive anterior.
    KeepaliveTimeout,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum SessionError {
    Connection(ConnectionError),
    /// Falha ao gravar o estado: a mensagem fica sem confirmação e será reentregue.
    Device(DeviceError),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connection(err) => write!(f, "conexão: {err}"),
            Self::Device(err) => write!(f, "dispositivo: {err}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<ConnectionError> for SessionError {
    fn from(err: ConnectionError) -> Self {
        Self::Connection(err)
    }
}

fn text(value: &str) -> AttrValue {
    AttrValue::Text(value.to_owned())
}

fn server_jid() -> AttrValue {
    AttrValue::Jid(Jid::Pair {
        user: None,
        server: "s.whatsapp.net".to_owned(),
    })
}

/// `<iq id type="get" xmlns="w:p" to="s.whatsapp.net"/>` (whatsmeow `sendKeepAlive`).
pub fn keepalive_iq(id: &str) -> Node {
    Node {
        tag: "iq".to_owned(),
        attrs: vec![
            ("id".to_owned(), text(id)),
            ("type".to_owned(), text("get")),
            ("xmlns".to_owned(), text("w:p")),
            ("to".to_owned(), server_jid()),
        ],
        content: Content::None,
    }
}

fn is_text(node: &Node, key: &str, value: &str) -> bool {
    matches!(node.attr(key), Some(AttrValue::Text(v)) if v == value)
}

/// Ping do servidor: `<iq type="get" xmlns="urn:xmpp:ping"/>` ou com filho `<ping/>`.
fn is_ping(node: &Node) -> bool {
    let has_ping_child =
        matches!(&node.content, Content::Nodes(c) if c.iter().any(|n| n.tag == "ping"));
    node.tag == "iq"
        && node
            .attr("type")
            .is_none_or(|_| is_text(node, "type", "get"))
        && (has_ping_child || is_text(node, "xmlns", "urn:xmpp:ping"))
}

fn pong(ping: &Node) -> Option<Node> {
    let mut attrs = vec![
        ("type".to_owned(), text("result")),
        ("to".to_owned(), ping.attr("from")?.clone()),
    ];
    if let Some(id) = ping.attr("id") {
        attrs.push(("id".to_owned(), id.clone()));
    }
    Some(Node {
        tag: "iq".to_owned(),
        attrs,
        content: Content::None,
    })
}

enum Step {
    Continue,
    End(SessionEnd),
}

struct Session<'a, S, D: StateStore> {
    conn: &'a mut S,
    device: &'a mut Device<D>,
    on_event: &'a mut dyn FnMut(ClientEvent),
    pending_keepalive: Option<String>,
    /// Retentativas pedidas por ID de mensagem (whatsmeow `messageRetries`).
    retries: HashMap<String, u32>,
    /// Recibos de retentativa esperando as prekeys do remetente, pelo ID do IQ.
    awaiting_prekeys: HashMap<String, Node>,
    /// Mensagens a pedir ao aparelho principal, por ordem de prazo (whatsmeow `pendingPhoneRerequests`).
    phone_requests: VecDeque<(tokio::time::Instant, String, Node)>,
    /// Pedidos de quem usa a biblioteca esperando resposta, pelo `id`.
    waiters: HashMap<String, (tokio::time::Instant, Waiter)>,
    next_id: u64,
}

type Waiter = tokio::sync::oneshot::Sender<Result<Node, RequestError>>;

/// Pedidos esperando resposta ao mesmo tempo; acima disso, `TooMany`.
const MAX_WAITERS: usize = 1024;

/// Espera pelo reenvio do remetente antes de pedir ao aparelho principal (whatsmeow `RequestFromPhoneDelay`).
pub const REQUEST_FROM_PHONE_DELAY: Duration = Duration::from_secs(5);
/// Pedidos ao aparelho principal aguardando; acima disso, novos são ignorados.
const MAX_PHONE_REQUESTS: usize = 256;

/// Pedidos de prekeys sem resposta guardados; acima disso, o reenvio é abandonado.
const MAX_AWAITING_PREKEYS: usize = 64;

/// O whatsmeow para de pedir reenvio na quinta tentativa.
const MAX_RETRY_RECEIPTS: u32 = 5;
/// IDs lembrados para contar retentativas; acima disso o mapa recomeça.
const MAX_TRACKED_RETRIES: usize = 1024;

/// `count` do `<enc>` quando a mensagem é a única filha (reenvio do remetente).
fn retry_count_in_message(node: &Node) -> u32 {
    match &node.content {
        Content::Nodes(children) if children.len() == 1 && children[0].tag == "enc" => {
            match children[0].attr("count") {
                Some(AttrValue::Text(count)) => count.parse().unwrap_or(0),
                _ => 0,
            }
        }
        _ => 0,
    }
}

impl<S: NodeStream, D: StateStore> Session<'_, S, D> {
    async fn send(&mut self, node: Option<Node>) -> Result<(), SessionError> {
        match node {
            Some(node) => Ok(self.conn.send_node(&node).await?),
            None => Ok(()),
        }
    }

    /// Pede reenvio (whatsmeow `sendRetryReceipt`): a contagem continua a
    /// do `<enc count>`; da segunda em diante vão as chaves para refazer a
    /// sessão.
    /// `force_keys` manda as chaves já na primeira (whatsmeow `forceIncludeIdentity`).
    async fn send_retry(
        &mut self,
        node: &Node,
        id: &str,
        force_keys: bool,
    ) -> Result<(), SessionError> {
        if self.retries.len() >= MAX_TRACKED_RETRIES && !self.retries.contains_key(id) {
            self.retries.clear();
        }
        let count = self.retries.entry(id.to_owned()).or_insert(0);
        *count += 1;
        let in_message = retry_count_in_message(node);
        if *count == 1 && in_message > 0 {
            *count = in_message + 1;
        }
        let count = *count;
        if count >= MAX_RETRY_RECEIPTS {
            return Ok(());
        }
        if count == 1
            && self.phone_requests.len() < MAX_PHONE_REQUESTS
            && !self
                .phone_requests
                .iter()
                .any(|(_, pending, _)| pending == id)
        {
            let due = tokio::time::Instant::now() + REQUEST_FROM_PHONE_DELAY;
            self.phone_requests
                .push_back((due, id.to_owned(), node.clone()));
        }
        let keys = if count > 1 || force_keys {
            self.device.retry_keys().map_err(SessionError::Device)?
        } else {
            None
        };
        let registration_id = self.device.state().local.registration_id;
        self.send(retry_receipt(node, count, registration_id, keys.as_ref()))
            .await
    }

    /// Pede as prekeys de quem mandou o recibo de retentativa sem `keys`.
    async fn fetch_prekeys_for(&mut self, receipt: &Node) -> Result<(), SessionError> {
        let Some(AttrValue::Jid(from)) = receipt.attr("from") else {
            return Ok(());
        };
        if self.awaiting_prekeys.len() >= MAX_AWAITING_PREKEYS {
            return Ok(());
        }
        self.next_id += 1;
        let id = format!("ferrux-prekeys-{}", self.next_id);
        let query = prekey_query(&id, std::slice::from_ref(from));
        self.awaiting_prekeys.insert(id, receipt.clone());
        self.send(Some(query)).await
    }

    /// Pede ao aparelho principal a mensagem mais antiga da fila
    /// (`immediateRequestMessageFromPhone`). Sem a própria conta ou sem
    /// sessão com o aparelho principal, desiste, como o whatsmeow ao falhar o envio.
    async fn request_from_phone(&mut self) -> Result<(), SessionError> {
        let Some((_, _, message)) = self.phone_requests.pop_front() else {
            return Ok(());
        };
        self.next_id += 1;
        let id = format!("ferrux-phone-{}", self.next_id);
        match self.device.request_from_phone(&id, &message) {
            Ok(request) => self.send(request).await,
            Err(DeviceError::NoSession | DeviceError::Signal(_)) => Ok(()),
            Err(err) => Err(SessionError::Device(err)),
        }
    }

    /// Monta e envia um pedido de quem usa a biblioteca.
    async fn start_request(&mut self, request: Request<D>) -> Result<(), SessionError> {
        let Request { build, reply } = request;
        if self.waiters.len() >= MAX_WAITERS {
            let _ = reply.send(Err(RequestError::TooMany));
            return Ok(());
        }
        let node = match build(self.device) {
            Ok(node) => node,
            Err(err) => {
                let _ = reply.send(Err(RequestError::Device(err)));
                return Ok(());
            }
        };
        let Some(AttrValue::Text(id)) = node.attr("id") else {
            let _ = reply.send(Err(RequestError::NoId));
            return Ok(());
        };
        let due = tokio::time::Instant::now() + REQUEST_TIMEOUT;
        self.waiters.insert(id.clone(), (due, reply));
        self.send(Some(node)).await
    }

    /// Entrega a resposta a quem esperava; `false` se ninguém esperava este nó.
    fn answer_waiter(&mut self, node: &Node) -> bool {
        let Some(AttrValue::Text(id)) = node.attr("id") else {
            return false;
        };
        if !matches!(node.tag.as_str(), "iq" | "ack") {
            return false;
        }
        match self.waiters.remove(id) {
            Some((_, reply)) => {
                let _ = reply.send(Ok(node.clone()));
                true
            }
            None => false,
        }
    }

    fn expire_waiters(&mut self) {
        let now = tokio::time::Instant::now();
        let expired: Vec<String> = self
            .waiters
            .iter()
            .filter(|(_, (due, _))| *due <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            if let Some((_, reply)) = self.waiters.remove(&id) {
                let _ = reply.send(Err(RequestError::Timeout));
            }
        }
    }

    fn is_prekey_response(&self, node: &Node) -> bool {
        matches!(node.attr("id"), Some(AttrValue::Text(id)) if self.awaiting_prekeys.contains_key(id))
    }

    /// Conclui o reenvio com o pacote recebido; erro do servidor ou pacote
    /// inválido abandonam o reenvio, como no whatsmeow.
    async fn finish_resend(&mut self, response: &Node) -> Result<(), SessionError> {
        let Some(AttrValue::Text(id)) = response.attr("id") else {
            return Ok(());
        };
        let Some(receipt) = self.awaiting_prekeys.remove(id) else {
            return Ok(());
        };
        if !is_text(response, "type", "result") {
            return Ok(());
        }
        let Some(bundle) = parse_prekey_response(response)
            .into_iter()
            .find_map(|(_, bundle)| bundle.ok())
        else {
            return Ok(());
        };
        match self.device.resend_with_bundle(&receipt, Some(&bundle)) {
            Ok(Some(resend)) => self.send(Some(resend)).await,
            Ok(None)
            | Err(DeviceError::NoSession | DeviceError::InvalidRetry | DeviceError::Signal(_)) => {
                Ok(())
            }
            Err(err) => Err(SessionError::Device(err)),
        }
    }

    async fn handle(&mut self, node: Node) -> Result<Step, SessionError> {
        if self.answer_waiter(&node) {
            return Ok(Step::Continue);
        }
        match node.tag.as_str() {
            "message" => {
                let events = match self.device.handle_message(&node) {
                    Ok(events) => events,
                    Err(DeviceError::NotAMessage) => {
                        return self.send(ack_for(&node)).await.map(|()| Step::Continue);
                    }
                    Err(err) => return Err(SessionError::Device(err)),
                };
                let undecryptable = events
                    .iter()
                    .any(|e| matches!(e, Event::Undecryptable { .. }));
                // Só `skmsg`, sem `pkmsg`/`msg`, e sem a Sender Key (whatsmeow `isUnavailable`).
                let direct = matches!(&node.content, Content::Nodes(c) if c.iter().any(|n| n.tag == "enc" && !is_text(n, "type", "skmsg")));
                let force_keys = !direct
                    && events.iter().any(|e| {
                        matches!(
                            e,
                            Event::Undecryptable {
                                reason: UndecryptableReason::NoSenderKey,
                                ..
                            }
                        )
                    });
                for event in events {
                    (self.on_event)(ClientEvent::Device(event));
                }
                match (undecryptable, node.attr("id")) {
                    (false, Some(AttrValue::Text(id))) => {
                        // Chegou decifrada: o pedido ao aparelho principal não é mais preciso.
                        self.phone_requests.retain(|(_, pending, _)| pending != id);
                        let receipt = receipt_for(&node, id, &ReceiptKind::Delivered);
                        self.send(receipt).await?;
                    }
                    (true, Some(AttrValue::Text(id))) => {
                        let id = id.clone();
                        self.send_retry(&node, &id, force_keys).await?;
                        self.send(ack_for(&node)).await?;
                    }
                    _ => self.send(ack_for(&node)).await?,
                }
            }
            "receipt" => {
                if let Some(receipt) = parse_receipt(&node) {
                    (self.on_event)(ClientEvent::Receipt(receipt));
                }
                // Pedido de reenvio: só a falha de gravação derruba a sessão; sem
                // sessão ou com `keys` inválidas o reenvio é abandonado, como no whatsmeow.
                match self.device.resend_for_retry(&node) {
                    Ok(Some(resend)) => self.send(Some(resend)).await?,
                    Err(DeviceError::NoSession) => self.fetch_prekeys_for(&node).await?,
                    Ok(None) | Err(DeviceError::InvalidRetry | DeviceError::Signal(_)) => {}
                    Err(err) => return Err(SessionError::Device(err)),
                }
                self.send(ack_for(&node)).await?;
            }
            "notification" => {
                if let Some(change) = parse_group_notification(&node) {
                    (self.on_event)(ClientEvent::Group(change));
                } else if let Some(update) = parse_live_update(&node) {
                    (self.on_event)(ClientEvent::NewsletterLiveUpdate(update));
                }
                self.send(ack_for(&node)).await?;
            }
            // Como no whatsmeow, presença e digitação não recebem ack.
            "presence" => {
                if let Some(update) = parse_presence(&node) {
                    (self.on_event)(ClientEvent::Presence(update));
                }
            }
            "chatstate" => {
                if let Some(update) = parse_chat_state(&node) {
                    (self.on_event)(ClientEvent::ChatState(update));
                }
            }
            "iq" if is_ping(&node) => self.send(pong(&node)).await?,
            "iq" if self.is_prekey_response(&node) => self.finish_resend(&node).await?,
            "iq" => {
                if let (Some(AttrValue::Text(id)), Some(pending)) =
                    (node.attr("id"), &self.pending_keepalive)
                    && id == pending
                {
                    self.pending_keepalive = None;
                }
            }
            "success" => (self.on_event)(ClientEvent::Connected),
            "failure" => {
                return Ok(Step::End(SessionEnd::Disconnected(
                    classify_connect_failure(&node),
                )));
            }
            "stream:error" => {
                return Ok(Step::End(SessionEnd::Disconnected(classify_stream_error(
                    &node,
                ))));
            }
            "xmlstreamend" => return Ok(Step::End(SessionEnd::Disconnected(Disconnect::Retry))),
            _ => {}
        }
        Ok(Step::Continue)
    }
}

/// Atende a sessão até `shutdown` terminar ou a conexão acabar. Os eventos
/// saem por `on_event` depois de o estado estar gravado.
pub async fn run_session<S: NodeStream, D: StateStore>(
    conn: &mut S,
    device: &mut Device<D>,
    keepalive: Duration,
    on_event: &mut dyn FnMut(ClientEvent),
    shutdown: impl Future<Output = ()>,
) -> Result<SessionEnd, SessionError> {
    let (_, mut none) = tokio::sync::mpsc::channel(1);
    run_session_with_requests(conn, device, keepalive, on_event, shutdown, &mut none).await
}

/// Como [`run_session`], aceitando pedidos de envio ([`request`]) enquanto
/// atende. Ao terminar, os pedidos sem resposta são descartados (quem
/// esperava recebe canal fechado).
pub async fn run_session_with_requests<S: NodeStream, D: StateStore>(
    conn: &mut S,
    device: &mut Device<D>,
    keepalive: Duration,
    on_event: &mut dyn FnMut(ClientEvent),
    shutdown: impl Future<Output = ()>,
    requests: &mut tokio::sync::mpsc::Receiver<Request<D>>,
) -> Result<SessionEnd, SessionError> {
    let mut shutdown = std::pin::pin!(shutdown);
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + keepalive, keepalive);
    let mut session = Session {
        conn,
        device,
        on_event,
        pending_keepalive: None,
        retries: HashMap::new(),
        awaiting_prekeys: HashMap::new(),
        phone_requests: VecDeque::new(),
        waiters: HashMap::new(),
        next_id: 0,
    };
    let mut counter = 0u64;
    let mut requests_open = true;
    loop {
        let phone_due = session.phone_requests.front().map(|(due, _, _)| *due);
        let request_due = session.waiters.values().map(|(due, _)| *due).min();
        tokio::select! {
            () = tokio::time::sleep_until(request_due.unwrap_or_else(tokio::time::Instant::now)), if request_due.is_some() => {
                session.expire_waiters();
            }
            request = requests.recv(), if requests_open => match request {
                Some(request) => session.start_request(request).await?,
                None => requests_open = false,
            },
            () = &mut shutdown => return Ok(SessionEnd::Shutdown),
            () = tokio::time::sleep_until(phone_due.unwrap_or_else(tokio::time::Instant::now)), if phone_due.is_some() => {
                session.request_from_phone().await?;
            }
            _ = ticker.tick() => {
                if session.pending_keepalive.is_some() {
                    return Ok(SessionEnd::KeepaliveTimeout);
                }
                counter += 1;
                let id = format!("ferrux-keepalive-{counter}");
                session.conn.send_node(&keepalive_iq(&id)).await?;
                session.pending_keepalive = Some(id);
            }
            node = session.conn.recv_node() => {
                if let Step::End(end) = session.handle(node?).await? {
                    return Ok(end);
                }
            }
        }
    }
}
