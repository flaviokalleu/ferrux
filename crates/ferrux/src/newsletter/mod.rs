//! Canais (whatsmeow `newsletter.go`, `types/newsletter.go`): pedidos MEX e
//! leitura de `NewsletterMetadata`. Os IDs são os da plataforma web, que é a
//! do nosso `ClientPayload` (`convertQueryID` só troca os de desktop).

mod messages;

pub use messages::{
    NewsletterLiveUpdate, NewsletterMessage, mark_viewed, newsletter_message_updates,
    newsletter_messages, parse_live_update, parse_live_updates_duration, parse_newsletter_messages,
    send_reaction, subscribe_live_updates,
};
use serde_json::{Value, json};

use crate::profile::{ProfilePicture, mex_query};
use crate::{Jid, Node};

const QUERY_FETCH_NEWSLETTER: &str = "6563316087068696";
const QUERY_SUBSCRIBED_NEWSLETTERS: &str = "6388546374527196";
const MUTATION_MUTE_NEWSLETTER: &str = "6274038279359549";
const MUTATION_UNMUTE_NEWSLETTER: &str = "6068417879924485";
const MUTATION_CREATE_NEWSLETTER: &str = "6234210096708695";
const MUTATION_UNFOLLOW_NEWSLETTER: &str = "6392786840836363";
const MUTATION_FOLLOW_NEWSLETTER: &str = "9926858900719341";
/// Prefixo do link de convite (whatsmeow `NewsletterLinkPrefix`).
const LINK_PREFIX: &str = "https://whatsapp.com/channel/";

/// Dados de um canal pelo JID, com os dados de quem consulta (`GetNewsletterInfo`).
pub fn newsletter_info(id: &str, newsletter: &Jid) -> Node {
    fetch(
        id,
        json!({ "key": newsletter.to_string(), "type": "JID" }),
        true,
    )
}

/// Dados de um canal pelo convite: o link inteiro ou só o código (`GetNewsletterInfoWithInvite`).
pub fn newsletter_info_with_invite(id: &str, link: &str) -> Node {
    let code = link
        .strip_prefix(LINK_PREFIX)
        .map_or(link, |rest| rest.split('?').next().unwrap_or(rest));
    fetch(id, json!({ "key": code, "type": "INVITE" }), false)
}

fn fetch(id: &str, input: Value, viewer: bool) -> Node {
    mex_query(
        id,
        QUERY_FETCH_NEWSLETTER,
        json!({
            "fetch_creation_time": true,
            "fetch_full_image": true,
            "fetch_viewer_metadata": viewer,
            "input": input,
        }),
    )
}

/// Canais seguidos (`GetSubscribedNewsletters`).
pub fn subscribed_newsletters(id: &str) -> Node {
    mex_query(id, QUERY_SUBSCRIBED_NEWSLETTERS, json!({}))
}

/// Cria um canal (`CreateNewsletter`); descrição vazia não é enviada.
pub fn create_newsletter(id: &str, name: &str, description: &str) -> Node {
    let mut input = json!({ "name": name });
    if !description.is_empty() {
        input["description"] = json!(description);
    }
    mex_query(
        id,
        MUTATION_CREATE_NEWSLETTER,
        json!({ "newsletter_input": input }),
    )
}

pub fn follow_newsletter(id: &str, newsletter: &Jid, follow: bool) -> Node {
    let query = if follow {
        MUTATION_FOLLOW_NEWSLETTER
    } else {
        MUTATION_UNFOLLOW_NEWSLETTER
    };
    mex_query(
        id,
        query,
        json!({ "newsletter_id": newsletter.to_string() }),
    )
}

pub fn mute_newsletter(id: &str, newsletter: &Jid, mute: bool) -> Node {
    let query = if mute {
        MUTATION_MUTE_NEWSLETTER
    } else {
        MUTATION_UNMUTE_NEWSLETTER
    };
    mex_query(
        id,
        query,
        json!({ "newsletter_id": newsletter.to_string() }),
    )
}

/// Canal (`NewsletterMetadata`). `role` e `muted` só vêm quando os dados de
/// quem consulta foram pedidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newsletter {
    /// `…@newsletter`.
    pub id: String,
    /// `active`, `suspended` ou `geosuspended`.
    pub state: String,
    pub name: String,
    pub description: String,
    pub invite: String,
    pub subscribers: Option<u64>,
    pub verified: bool,
    /// Segundos Unix.
    pub created: Option<u64>,
    pub picture: Option<ProfilePicture>,
    /// `subscriber`, `guest`, `admin` ou `owner`.
    pub role: Option<String>,
    pub muted: Option<bool>,
}

fn text<'a>(value: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(value, |v, key| v.get(key))?.as_str()
}

fn picture(value: &Value) -> Option<ProfilePicture> {
    Some(ProfilePicture {
        id: text(value, &["id"])?.to_owned(),
        url: text(value, &["url"]).unwrap_or_default().to_owned(),
        kind: text(value, &["type"]).unwrap_or_default().to_owned(),
        direct_path: text(value, &["direct_path"]).unwrap_or_default().to_owned(),
        hash: Vec::new(),
    })
}

/// Lê um `NewsletterMetadata`; `None` sem `id`.
fn parse(value: &Value) -> Option<Newsletter> {
    let thread = value.get("thread_metadata").unwrap_or(&Value::Null);
    let owned = |path: &[&str]| text(thread, path).unwrap_or_default().to_owned();
    Some(Newsletter {
        id: text(value, &["id"])?.to_owned(),
        state: text(value, &["state", "type"])
            .unwrap_or_default()
            .to_owned(),
        name: owned(&["name", "text"]),
        description: owned(&["description", "text"]),
        invite: owned(&["invite"]),
        subscribers: text(thread, &["subscribers_count"]).and_then(|c| c.parse().ok()),
        verified: text(thread, &["verification"]) == Some("verified"),
        created: text(thread, &["creation_time"]).and_then(|t| t.parse().ok()),
        picture: thread.get("picture").and_then(picture),
        role: text(value, &["viewer_metadata", "role"]).map(str::to_owned),
        muted: text(value, &["viewer_metadata", "mute"]).map(|m| m == "on"),
    })
}

/// Canal da resposta a [`newsletter_info`] ou [`newsletter_info_with_invite`]
/// (`data` de [`crate::profile::parse_mex`]).
pub fn parse_newsletter_info(data: &Value) -> Option<Newsletter> {
    parse(data.get("xwa2_newsletter")?)
}

/// Canal criado por [`create_newsletter`].
pub fn parse_created_newsletter(data: &Value) -> Option<Newsletter> {
    parse(data.get("xwa2_newsletter_create")?)
}

/// Canais de [`subscribed_newsletters`]; entradas sem `id` são ignoradas.
pub fn parse_subscribed_newsletters(data: &Value) -> Vec<Newsletter> {
    data.get("xwa2_newsletter_subscribed")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(parse).collect())
        .unwrap_or_default()
}
