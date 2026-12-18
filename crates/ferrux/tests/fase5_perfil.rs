//! Fase 5: recado pela MEX e fotos de perfil/grupo, com formatos do whatsmeow.

use ferrux::profile::{
    MexError, PictureError, parse_mex, parse_new_photo_id, parse_profile_picture,
    profile_picture_query, set_group_photo, set_status_message,
};
use ferrux::{AttrValue, Content, Jid, Node, decode_node, encode_node};

fn text(v: &str) -> AttrValue {
    AttrValue::Text(v.into())
}

fn leaf(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        content,
    }
}

fn children(node: &Node) -> &[Node] {
    match &node.content {
        Content::Nodes(c) => c,
        _ => &[],
    }
}

/// O nó precisa sobreviver ao codificador binário.
fn roundtrip(node: &Node) {
    let bytes = encode_node(node).unwrap();
    assert_eq!(encode_node(&decode_node(&bytes).unwrap()).unwrap(), bytes);
}

#[test]
fn recado_vai_pela_mex_com_json_escapado() {
    let iq = set_status_message("s1", "em \"reunião\"\nvolto já");
    roundtrip(&iq);
    assert_eq!(iq.attr("xmlns"), Some(&text("w:mex")));
    let query = &children(&iq)[0];
    assert_eq!(query.attr("query_id"), Some(&text("9152604461510864")));
    let Content::Bytes(payload) = &query.content else {
        panic!()
    };
    let json: serde_json::Value = serde_json::from_slice(payload).unwrap();
    assert_eq!(
        json["variables"]["input"]["text"],
        "em \"reunião\"\nvolto já"
    );
    assert_eq!(json["variables"]["input"]["ephemeral_duration_sec"], 0);

    let result = |content: Content, format: Option<&str>| {
        let attrs = format
            .map(|f| vec![("format", text(f))])
            .unwrap_or_default();
        leaf(
            "iq",
            vec![],
            Content::Nodes(vec![leaf("result", attrs, content)]),
        )
    };
    let ok = result(
        Content::Bytes(br#"{"data":{"xwa2_text_status_update":{"ok":true}}}"#.to_vec()),
        None,
    );
    assert_eq!(
        parse_mex(&ok).unwrap()["xwa2_text_status_update"]["ok"],
        true
    );
    let failed = result(
        Content::Bytes(br#"{"data":null,"errors":[{"message":"denied"}]}"#.to_vec()),
        None,
    );
    assert_eq!(parse_mex(&failed), Err(MexError::GraphQl("denied".into())));
    assert_eq!(
        parse_mex(&result(Content::Bytes(vec![1, 2]), Some("argo"))),
        Err(MexError::Argo)
    );
    assert_eq!(
        parse_mex(&result(Content::Bytes(b"{".to_vec()), None)),
        Err(MexError::Malformed)
    );
    assert_eq!(
        parse_mex(&leaf("iq", vec![], Content::None)),
        Err(MexError::Malformed)
    );
}

#[test]
fn foto_de_perfil_consulta_e_respostas() {
    let target = Jid::Pair {
        user: Some("5511900000001".into()),
        server: "s.whatsapp.net".into(),
    };
    let iq = profile_picture_query("p1", target.clone(), true, Some("123"), Some(&[9, 9]));
    roundtrip(&iq);
    assert_eq!(iq.attr("xmlns"), Some(&text("w:profile:picture")));
    assert_eq!(iq.attr("target"), Some(&AttrValue::Jid(target)));
    let picture = &children(&iq)[0];
    assert_eq!(picture.attr("type"), Some(&text("preview")));
    assert_eq!(picture.attr("id"), Some(&text("123")));
    assert_eq!(children(picture)[0].tag, "tctoken");

    let response = |attrs: Vec<(&str, AttrValue)>| {
        leaf(
            "iq",
            vec![],
            Content::Nodes(vec![leaf("picture", attrs, Content::None)]),
        )
    };
    let full = response(vec![
        ("id", text("456")),
        ("url", text("https://exemplo.invalid/p.jpg")),
        ("type", text("image")),
        ("direct_path", text("/v/p.jpg")),
        ("hash", text("AQID")),
    ]);
    let info = parse_profile_picture(&full, false).unwrap().unwrap();
    assert_eq!(
        (info.id.as_str(), info.kind.as_str(), info.hash.as_slice()),
        ("456", "image", &[1u8, 2, 3][..])
    );
    assert_eq!(
        parse_profile_picture(&response(vec![("status", text("304"))]), true),
        Ok(None)
    );
    assert_eq!(
        parse_profile_picture(&response(vec![("status", text("204"))]), false),
        Err(PictureError::NotSet)
    );
    assert_eq!(
        parse_profile_picture(&response(vec![("id", text("1"))]), false),
        Err(PictureError::Malformed)
    );
    let empty = leaf("iq", vec![], Content::None);
    assert_eq!(
        parse_profile_picture(&empty, true),
        Ok(None),
        "sem <picture> e com ID conhecido: não mudou"
    );
    assert_eq!(
        parse_profile_picture(&empty, false),
        Err(PictureError::Malformed)
    );
}

#[test]
fn foto_de_grupo_troca_e_remove() {
    let group = Jid::Pair {
        user: Some("120363000000000011".into()),
        server: "g.us".into(),
    };
    let set = set_group_photo("g1", group.clone(), Some(vec![0xFF, 0xD8, 0xFF]));
    roundtrip(&set);
    assert_eq!(set.attr("type"), Some(&text("set")));
    assert_eq!(set.attr("target"), Some(&AttrValue::Jid(group.clone())));
    assert_eq!(
        children(&set)[0].content,
        Content::Bytes(vec![0xFF, 0xD8, 0xFF])
    );
    let remove = set_group_photo("g2", group, None);
    assert_eq!(remove.content, Content::None);
    let response = leaf(
        "iq",
        vec![],
        Content::Nodes(vec![leaf(
            "picture",
            vec![("id", text("789"))],
            Content::None,
        )]),
    );
    assert_eq!(parse_new_photo_id(&response).as_deref(), Some("789"));
}
