//! Fase 5: IQs de grupo com a estrutura de whatsmeow `group.go` @ 6986d87 e
//! leitura das respostas, incluindo a recusa por falta de permissão.
//! O efeito no servidor exige contas reais (bloqueado).

use ferrux::group::{
    CreateGroup, IqError, JoinResult, NewParticipant, ParticipantChange, create_group, invite_link,
    iq_result, join_with_link, leave_group, parse_group, parse_invite_link, parse_joined_by_link,
    parse_participant_changes, set_description, set_locked, update_participants,
};
use ferrux::{AttrValue, Content, Jid, Node, decode_node, encode_node};

fn t(v: &str) -> AttrValue {
    AttrValue::Text(v.into())
}

fn user(n: &str) -> Jid {
    Jid::Pair {
        user: Some(n.into()),
        server: "s.whatsapp.net".into(),
    }
}

fn group() -> Jid {
    Jid::Pair {
        user: Some("120363000000000001".into()),
        server: "g.us".into(),
    }
}

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        content,
    }
}

fn tags(node: &Node) -> Vec<&str> {
    match &node.content {
        Content::Nodes(c) => c.iter().map(|n| n.tag.as_str()).collect(),
        _ => vec![],
    }
}

fn only_child(iq: &Node) -> &Node {
    let Content::Nodes(c) = &iq.content else {
        panic!()
    };
    assert_eq!(c.len(), 1);
    &c[0]
}

#[test]
fn criar_grupo_na_ordem_do_whatsmeow() {
    let req = CreateGroup {
        name: "Equipe".into(),
        participants: vec![
            NewParticipant {
                jid: user("5511900000001"),
                privacy_token: Some(vec![1, 2]),
            },
            NewParticipant {
                jid: user("5511900000002"),
                privacy_token: None,
            },
        ],
        locked: true,
        disappearing_secs: 86_400,
        ..CreateGroup::default()
    };
    let iq = create_group("abc", &req);
    assert_eq!(iq.attr("xmlns"), Some(&t("w:g2")));
    assert_eq!(iq.attr("type"), Some(&t("set")));
    assert_eq!(
        iq.attr("to"),
        Some(&AttrValue::Jid(Jid::Pair {
            user: None,
            server: "g.us".into()
        }))
    );
    let create = only_child(&iq);
    assert_eq!(create.attr("subject"), Some(&t("Equipe")));
    assert_eq!(
        tags(create),
        [
            "participant",
            "participant",
            "member_add_mode",
            "member_share_group_history_mode",
            "locked",
            "ephemeral",
            "membership_approval_mode"
        ]
    );
    let Content::Nodes(children) = &create.content else {
        panic!()
    };
    assert_eq!(tags(&children[0]), ["privacy"]);
    assert_eq!(children[1].content, Content::None);
    assert_eq!(children[2].content, Content::Text("all_member_add".into()));
    assert_eq!(children[5].attr("expiration"), Some(&t("86400")));
    assert_eq!(children[5].attr("trigger"), Some(&t("1")));
    // Texto fora do dicionário volta como bytes; o que vale é o fio igual.
    let wire = encode_node(&iq).unwrap();
    assert_eq!(encode_node(&decode_node(&wire).unwrap()).unwrap(), wire);
}

#[test]
fn administracao_convites_e_saida() {
    let p = NewParticipant {
        jid: user("5511900000003"),
        privacy_token: Some(vec![9]),
    };
    let add = update_participants(
        "1",
        group(),
        ParticipantChange::Add,
        std::slice::from_ref(&p),
    );
    assert_eq!(
        (only_child(&add).tag.as_str(), tags(only_child(&add)).len()),
        ("add", 1)
    );
    let remove = update_participants("2", group(), ParticipantChange::Remove, &[p]);
    let Content::Nodes(c) = &only_child(&remove).content else {
        panic!()
    };
    assert_eq!(c[0].content, Content::None, "token só na inclusão");
    assert_eq!(remove.attr("to"), Some(&AttrValue::Jid(group())));

    assert_eq!(only_child(&set_locked("3", group(), false)).tag, "unlocked");
    let delete = set_description("4", group(), "NEW", Some("OLD"), "");
    let d = only_child(&delete);
    assert_eq!(
        (d.attr("prev"), d.attr("delete"), &d.content),
        (Some(&t("OLD")), Some(&t("true")), &Content::None)
    );
    assert_eq!(
        invite_link("5", group(), false).attr("type"),
        Some(&t("get"))
    );
    assert_eq!(
        invite_link("6", group(), true).attr("type"),
        Some(&t("set")),
        "reset revoga o anterior"
    );
    let join = join_with_link("7", "https://chat.whatsapp.com/AbC123");
    assert_eq!(only_child(&join).attr("code"), Some(&t("AbC123")));
    let leave = leave_group("8", group());
    assert_eq!(
        only_child(only_child(&leave)).attr("id"),
        Some(&AttrValue::Jid(group()))
    );
}

#[test]
fn recusa_por_falta_de_permissao_e_erros_por_participante() {
    let refused = node(
        "iq",
        vec![("id", t("9")), ("type", t("error"))],
        Content::Nodes(vec![node(
            "error",
            vec![("code", t("403")), ("text", t("forbidden"))],
            Content::None,
        )]),
    );
    assert_eq!(
        iq_result(&refused, "9"),
        Err(IqError::NotAllowed { code: 403 })
    );
    let unauthorized = node(
        "iq",
        vec![("id", t("9")), ("type", t("error"))],
        Content::Nodes(vec![node("error", vec![("code", t("401"))], Content::None)]),
    );
    assert_eq!(
        iq_result(&unauthorized, "9"),
        Err(IqError::NotAllowed { code: 401 })
    );
    assert_eq!(
        iq_result(&refused, "outro"),
        Err(IqError::Malformed),
        "resposta de outro IQ"
    );

    let result = node(
        "iq",
        vec![("id", t("10")), ("type", t("result"))],
        Content::Nodes(vec![node(
            "add",
            vec![],
            Content::Nodes(vec![
                node(
                    "participant",
                    vec![("jid", AttrValue::Jid(user("1"))), ("type", t("admin"))],
                    Content::None,
                ),
                node(
                    "participant",
                    vec![("jid", AttrValue::Jid(user("2"))), ("error", t("403"))],
                    Content::None,
                ),
            ]),
        )]),
    );
    let ok = iq_result(&result, "10").unwrap();
    let changes = parse_participant_changes(ok, "add").unwrap();
    assert_eq!((changes[0].is_admin, changes[0].error), (true, None));
    assert_eq!(changes[1].error, Some(403));

    let link = node(
        "iq",
        vec![],
        Content::Nodes(vec![node(
            "invite",
            vec![("code", t("XyZ"))],
            Content::None,
        )]),
    );
    assert_eq!(
        parse_invite_link(&link).as_deref(),
        Some("https://chat.whatsapp.com/XyZ")
    );
    let pending = node(
        "iq",
        vec![],
        Content::Nodes(vec![node(
            "membership_approval_request",
            vec![("jid", AttrValue::Jid(group()))],
            Content::None,
        )]),
    );
    assert_eq!(
        parse_joined_by_link(&pending),
        Some(JoinResult::ApprovalRequested(group()))
    );
}

#[test]
fn le_metadados_do_grupo() {
    let g = node(
        "group",
        vec![
            ("id", t("120363000000000001")),
            ("subject", t("Equipe")),
            ("creator", AttrValue::Jid(user("1"))),
            ("creation", t("1700000000")),
        ],
        Content::Nodes(vec![
            node(
                "participant",
                vec![
                    ("jid", AttrValue::Jid(user("1"))),
                    ("type", t("superadmin")),
                ],
                Content::None,
            ),
            node(
                "participant",
                vec![("jid", AttrValue::Jid(user("2")))],
                Content::None,
            ),
            node(
                "description",
                vec![("id", t("D1"))],
                Content::Nodes(vec![node(
                    "body",
                    vec![],
                    Content::Bytes(b"regras".to_vec()),
                )]),
            ),
            node("announcement", vec![], Content::None),
            node(
                "ephemeral",
                vec![("expiration", t("604800"))],
                Content::None,
            ),
            node(
                "member_add_mode",
                vec![],
                Content::Bytes(b"admin_add".to_vec()),
            ),
            node(
                "membership_approval_mode",
                vec![],
                Content::Nodes(vec![node(
                    "group_join",
                    vec![("state", t("on"))],
                    Content::None,
                )]),
            ),
        ]),
    );
    let info = parse_group(&g).unwrap();
    assert_eq!(info.jid, Some(group()));
    assert_eq!(
        (info.name.as_str(), info.created_at),
        ("Equipe", Some(1_700_000_000))
    );
    assert!(info.participants[0].is_super_admin && info.participants[0].is_admin);
    assert!(!info.participants[1].is_admin);
    assert_eq!(
        (info.topic.as_deref(), info.topic_id.as_deref()),
        (Some("regras"), Some("D1"))
    );
    assert!(info.announce && !info.locked && info.admin_add_only && info.join_approval);
    assert_eq!(info.disappearing_secs, Some(604_800));
}

fn notification(children: Vec<Node>) -> Node {
    node(
        "notification",
        vec![
            ("from", AttrValue::Jid(group())),
            ("type", t("w:gp2")),
            ("participant", AttrValue::Jid(user("1"))),
            ("t", t("1700000100")),
        ],
        Content::Nodes(children),
    )
}

#[test]
fn avisos_de_mudanca_no_grupo() {
    use ferrux::group::{GroupChangeKind as K, GroupNotification, parse_group_notification};
    let part = |n: &str| {
        node(
            "participant",
            vec![("jid", AttrValue::Jid(user(n)))],
            Content::None,
        )
    };
    let changed = notification(vec![
        node(
            "add",
            vec![("reason", t("invite"))],
            Content::Nodes(vec![part("2"), part("3")]),
        ),
        node("demote", vec![], Content::Nodes(vec![part("4")])),
        node(
            "subject",
            vec![("subject", t("Novo nome")), ("s_t", t("1700000100"))],
            Content::None,
        ),
        node(
            "description",
            vec![("id", t("D2"))],
            Content::Nodes(vec![node("delete", vec![], Content::None)]),
        ),
        node("announcement", vec![("v_id", t("9"))], Content::None),
        node("invite", vec![("code", t("Q1"))], Content::None),
        node("not_ephemeral", vec![], Content::None),
        node("elemento_novo", vec![], Content::None),
    ]);
    let Some(GroupNotification::Changed {
        group: g,
        sender,
        timestamp,
        changes,
    }) = parse_group_notification(&changed)
    else {
        panic!()
    };
    assert_eq!(
        (g, sender, timestamp),
        (group(), Some(user("1")), 1_700_000_100)
    );
    assert_eq!(
        changes,
        [
            K::Joined {
                participants: vec![user("2"), user("3")],
                reason: Some("invite".into())
            },
            K::Demoted(vec![user("4")]),
            K::Renamed("Novo nome".into()),
            K::Description {
                id: "D2".into(),
                text: None
            },
            K::Announce(true),
            K::InviteLink("https://chat.whatsapp.com/Q1".into()),
            K::Disappearing(None),
            K::Other("elemento_novo".into()),
        ]
    );

    // Atributo obrigatório ausente: o aviso inteiro é recusado, como no whatsmeow.
    let bad = notification(vec![node(
        "subject",
        vec![("subject", t("x"))],
        Content::None,
    )]);
    assert_eq!(parse_group_notification(&bad), None);
    let mut no_time = notification(vec![]);
    no_time.attrs.retain(|(k, _)| k != "t");
    assert_eq!(parse_group_notification(&no_time), None);
    let other = node("notification", vec![("type", t("devices"))], Content::None);
    assert_eq!(parse_group_notification(&other), None);

    let created = notification(vec![node(
        "create",
        vec![("reason", t("invite"))],
        Content::Nodes(vec![node(
            "group",
            vec![("id", t("120363000000000001")), ("subject", t("Equipe"))],
            Content::None,
        )]),
    )]);
    let Some(GroupNotification::Created { reason, info, .. }) = parse_group_notification(&created)
    else {
        panic!()
    };
    assert_eq!(
        (reason.as_deref(), info.name.as_str(), info.jid),
        (Some("invite"), "Equipe", Some(group()))
    );
}
