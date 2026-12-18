//! Perfil: recado ("Sobre") pela MEX e fotos de perfil e de grupo (whatsmeow
//! `user.go` `SetStatusMessage`, `GetProfilePictureInfo`; `group.go`
//! `SetGroupPhoto`; `newsletter.go` `sendMexIQ`).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::iq::{info_query, server_jid};
use crate::{AttrValue, Content, Jid, Node};

/// Mutação MEX do recado (whatsmeow `mutationUpdateTextStatus`).
const MUTATION_UPDATE_TEXT_STATUS: &str = "9152604461510864";

fn child<'a>(node: &'a Node, tag: &str) -> Option<&'a Node> {
    match &node.content {
        Content::Nodes(children) => children.iter().find(|c| c.tag == tag),
        _ => None,
    }
}

fn text_attr<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    match node.attr(key)? {
        AttrValue::Text(text) => Some(text),
        AttrValue::Jid(_) => None,
    }
}

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.to_owned(),
        attrs: attrs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        content,
    }
}

/// `<iq xmlns="w:mex" type="get"><query query_id>{"variables":…}</query></iq>`.
pub fn mex_query(id: &str, query_id: &str, variables: serde_json::Value) -> Node {
    let payload = serde_json::json!({ "variables": variables })
        .to_string()
        .into_bytes();
    let query = node(
        "query",
        vec![("query_id", AttrValue::Text(query_id.to_owned()))],
        Content::Bytes(payload),
    );
    info_query(
        id,
        "w:mex",
        false,
        server_jid(),
        Content::Nodes(vec![query]),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MexError {
    /// Sem `<result>` em bytes, ou JSON ilegível.
    Malformed,
    /// Resultado em `argo`, que o whatsmeow também não decodifica.
    Argo,
    /// O servidor devolveu `errors`; leva a primeira mensagem.
    GraphQl(String),
}

impl std::fmt::Display for MexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed => f.write_str("resposta MEX inválida"),
            Self::Argo => f.write_str("resposta MEX em argo não suportada"),
            Self::GraphQl(message) => write!(f, "erro GraphQL: {message}"),
        }
    }
}

impl std::error::Error for MexError {}

/// `data` da resposta MEX já conferida por [`crate::iq::iq_result`].
pub fn parse_mex(response: &Node) -> Result<serde_json::Value, MexError> {
    let result = child(response, "result").ok_or(MexError::Malformed)?;
    if text_attr(result, "format") == Some("argo") {
        return Err(MexError::Argo);
    }
    let Content::Bytes(bytes) = &result.content else {
        return Err(MexError::Malformed);
    };
    let mut body: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| MexError::Malformed)?;
    if let Some(errors) = body
        .get("errors")
        .and_then(|e| e.as_array())
        .filter(|e| !e.is_empty())
    {
        let message = errors[0]
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or_default();
        return Err(MexError::GraphQl(message.to_owned()));
    }
    Ok(body
        .get_mut("data")
        .map(serde_json::Value::take)
        .unwrap_or_default())
}

/// Troca o recado do perfil (`SetStatusInput{text, ephemeral_duration_sec: 0}`).
pub fn set_status_message(id: &str, text: &str) -> Node {
    mex_query(
        id,
        MUTATION_UPDATE_TEXT_STATUS,
        serde_json::json!({ "input": { "text": text, "ephemeral_duration_sec": 0 } }),
    )
}

/// Pedido da URL da foto de um usuário ou grupo. `existing_id` faz o servidor
/// responder sem foto quando ela não mudou; `token` é o `tctoken` do contato.
pub fn profile_picture_query(
    id: &str,
    target: Jid,
    preview: bool,
    existing_id: Option<&str>,
    token: Option<&[u8]>,
) -> Node {
    let mut attrs = vec![
        ("query", AttrValue::Text("url".to_owned())),
        (
            "type",
            AttrValue::Text(if preview { "preview" } else { "image" }.to_owned()),
        ),
    ];
    if let Some(existing) = existing_id {
        attrs.push(("id", AttrValue::Text(existing.to_owned())));
    }
    let content = match token {
        Some(token) => Content::Nodes(vec![node(
            "tctoken",
            vec![],
            Content::Bytes(token.to_vec()),
        )]),
        None => Content::None,
    };
    let mut iq = info_query(
        id,
        "w:profile:picture",
        false,
        server_jid(),
        Content::Nodes(vec![node("picture", attrs, content)]),
    );
    iq.attrs.push(("target".to_owned(), AttrValue::Jid(target)));
    iq
}

/// Foto de perfil (whatsmeow `ProfilePictureInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePicture {
    pub id: String,
    pub url: String,
    /// `image` ou `preview`.
    pub kind: String,
    pub direct_path: String,
    pub hash: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PictureError {
    /// Sem foto (`status="204"`, ou IQ 404 para quem chama).
    NotSet,
    Malformed,
}

impl std::fmt::Display for PictureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotSet => f.write_str("sem foto de perfil"),
            Self::Malformed => f.write_str("resposta de foto inválida"),
        }
    }
}

impl std::error::Error for PictureError {}

/// Lê a resposta a [`profile_picture_query`]. `Ok(None)`: a foto não mudou
/// desde `existing_id` (`status="304"` ou sem `<picture>`).
pub fn parse_profile_picture(
    response: &Node,
    asked_existing: bool,
) -> Result<Option<ProfilePicture>, PictureError> {
    let Some(picture) = child(response, "picture") else {
        return if asked_existing {
            Ok(None)
        } else {
            Err(PictureError::Malformed)
        };
    };
    match text_attr(picture, "status") {
        Some("304") => return Ok(None),
        Some("204") => return Err(PictureError::NotSet),
        _ => {}
    }
    let required = |key| {
        text_attr(picture, key)
            .map(str::to_owned)
            .ok_or(PictureError::Malformed)
    };
    Ok(Some(ProfilePicture {
        id: required("id")?,
        url: required("url")?,
        kind: required("type")?,
        direct_path: required("direct_path")?,
        hash: text_attr(picture, "hash")
            .and_then(|h| STANDARD.decode(h).ok())
            .unwrap_or_default(),
    }))
}

/// Troca (`Some(jpeg)`) ou remove (`None`) a foto de um grupo.
pub fn set_group_photo(id: &str, group: Jid, jpeg: Option<Vec<u8>>) -> Node {
    let content = match jpeg {
        Some(jpeg) => Content::Nodes(vec![node(
            "picture",
            vec![("type", AttrValue::Text("image".to_owned()))],
            Content::Bytes(jpeg),
        )]),
        None => Content::None,
    };
    let mut iq = info_query(id, "w:profile:picture", true, server_jid(), content);
    iq.attrs.push(("target".to_owned(), AttrValue::Jid(group)));
    iq
}

/// ID da foto nova na resposta a [`set_group_photo`] com imagem.
pub fn parse_new_photo_id(response: &Node) -> Option<String> {
    child(response, "picture")
        .and_then(|p| text_attr(p, "id"))
        .map(str::to_owned)
}
