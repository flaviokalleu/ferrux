//! Fase 5: comunidades (whatsmeow `group.go`), com dados sintéticos.

use ferrux::group::{
    CreateGroup, create_group, link_group, linked_groups_participants, parse_group,
    parse_linked_participants, parse_sub_groups, sub_groups, unlink_group,
};
use ferrux::{AttrValue, Content, Jid, Node, decode_node, encode_node};

fn group(id: &str) -> Jid {
    Jid::Pair {
        user: Some(id.into()),
        server: "g.us".into(),
    }
}

fn user(n: &str, server: &str) -> Jid {
    Jid::Pair {
        user: Some(n.into()),
        server: server.into(),
    }
}

fn text(v: &str) -> AttrValue {
    AttrValue::Text(v.into())
}

fn leaf(tag: &str, attrs: Vec<(&str, AttrValue)>, children: Vec<Node>) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        content: if children.is_empty() {
            Content::None
        } else {
            Content::Nodes(children)
        },
    }
}

fn tags(node: &Node) -> Vec<&str> {
    match &node.content {
        Content::Nodes(c) => c.iter().map(|n| n.tag.as_str()).collect(),
        _ => vec![],
    }
}

fn inner(iq: &Node) -> &Node {
    let Content::Nodes(c) = &iq.content else {
        panic!()
    };
    &c[0]
}

fn roundtrip(node: &Node) {
    let bytes = encode_node(node).unwrap();
    assert_eq!(encode_node(&decode_node(&bytes).unwrap()).unwrap(), bytes);
}

#[test]
fn criar_comunidade_e_grupo_dentro_dela() {
    let community = create_group(
        "c1",
        &CreateGroup {
            name: "Bairro".into(),
            community: true,
            ..CreateGroup::default()
        },
    );
    roundtrip(&community);
    let create = inner(&community);
    assert!(
        !tags(create).contains(&"member_share_group_history_mode"),
        "comunidade não leva esse modo"
    );
    let Content::Nodes(children) = &create.content else {
        panic!()
    };
    let parent = children.iter().find(|c| c.tag == "parent").unwrap();
    assert_eq!(
        parent.attr("default_membership_approval_mode"),
        Some(&text("request_required"))
    );

    let sub = create_group(
        "c2",
        &CreateGroup {
            name: "Vizinhos".into(),
            linked_parent: Some(group("120363000000000020")),
            ..CreateGroup::default()
        },
    );
    let create = inner(&sub);
    let order = tags(create);
    let position = |t| order.iter().position(|x| *x == t).unwrap();
    assert!(position("member_share_group_history_mode") < position("linked_parent"));
    let Content::Nodes(children) = &create.content else {
        panic!()
    };
    let linked = children.iter().find(|c| c.tag == "linked_parent").unwrap();
    assert_eq!(
        linked.attr("jid"),
        Some(&AttrValue::Jid(group("120363000000000020")))
    );
}

#[test]
fn vincular_desvincular_e_listar() {
    let parent = group("120363000000000020");
    let link = link_group("l1", parent.clone(), group("120363000000000021"));
    roundtrip(&link);
    assert_eq!(link.attr("to"), Some(&AttrValue::Jid(parent.clone())));
    let links = inner(&link);
    assert_eq!(links.tag, "links");
    let Content::Nodes(l) = &links.content else {
        panic!()
    };
    assert_eq!(l[0].attr("link_type"), Some(&text("sub_group")));
    assert_eq!(tags(&l[0]), ["group"]);

    let unlink = unlink_group("l2", parent.clone(), group("120363000000000021"));
    assert_eq!(inner(&unlink).attr("unlink_type"), Some(&text("sub_group")));
    assert_eq!(inner(&sub_groups("l3", parent.clone())).tag, "sub_groups");
    assert_eq!(
        inner(&linked_groups_participants("l4", parent)).tag,
        "linked_groups_participants"
    );

    let response = leaf(
        "iq",
        vec![],
        vec![leaf(
            "sub_groups",
            vec![],
            vec![
                leaf(
                    "group",
                    vec![
                        ("id", text("120363000000000022")),
                        ("subject", text("Avisos")),
                        ("s_t", text("1700000000")),
                    ],
                    vec![leaf("default_sub_group", vec![], vec![])],
                ),
                leaf(
                    "group",
                    vec![("jid", AttrValue::Jid(group("120363000000000023")))],
                    vec![],
                ),
                leaf("group", vec![("subject", text("sem id"))], vec![]),
            ],
        )],
    );
    let subs = parse_sub_groups(&response).unwrap();
    assert_eq!(subs.len(), 2, "grupo sem jid nem id é ignorado");
    assert_eq!(
        (
            subs[0].jid.clone(),
            subs[0].name.as_deref(),
            subs[0].name_set_at,
            subs[0].is_default
        ),
        (
            group("120363000000000022"),
            Some("Avisos"),
            Some(1_700_000_000),
            true
        )
    );
    assert!(!subs[1].is_default);
    assert!(parse_sub_groups(&leaf("iq", vec![], vec![])).is_none());

    let members = leaf(
        "iq",
        vec![],
        vec![leaf(
            "linked_groups_participants",
            vec![],
            vec![
                leaf(
                    "participant",
                    vec![
                        ("jid", AttrValue::Jid(user("910", "lid"))),
                        (
                            "phone_number",
                            AttrValue::Jid(user("5511900000010", "s.whatsapp.net")),
                        ),
                    ],
                    vec![],
                ),
                leaf(
                    "participant",
                    vec![(
                        "jid",
                        AttrValue::Jid(user("5511900000011", "s.whatsapp.net")),
                    )],
                    vec![],
                ),
            ],
        )],
    );
    let list = parse_linked_participants(&members).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(
        list[0].lid_mapping(),
        Some((
            &user("910", "lid"),
            &user("5511900000010", "s.whatsapp.net")
        ))
    );
    assert_eq!(list[1].lid_mapping(), None);
}

#[test]
fn info_de_grupo_reconhece_comunidade() {
    let node = leaf(
        "group",
        vec![("id", text("120363000000000024")), ("subject", text("Sub"))],
        vec![
            leaf(
                "linked_parent",
                vec![("jid", AttrValue::Jid(group("120363000000000020")))],
                vec![],
            ),
            leaf("default_sub_group", vec![], vec![]),
        ],
    );
    let info = parse_group(&node).unwrap();
    assert_eq!(
        (
            info.linked_parent,
            info.is_default_sub_group,
            info.is_community
        ),
        (Some(group("120363000000000020")), true, false)
    );
    let parent = parse_group(&leaf(
        "group",
        vec![("id", text("1"))],
        vec![leaf("parent", vec![], vec![])],
    ))
    .unwrap();
    assert!(parent.is_community);
}

#[test]
fn avisos_de_vinculo_na_comunidade() {
    use ferrux::group::{GroupChangeKind, GroupNotification, parse_group_notification};
    let notification = |change: Node| {
        leaf(
            "notification",
            vec![
                ("from", AttrValue::Jid(group("120363000000000020"))),
                ("type", text("w:gp2")),
                ("t", text("1700000000")),
            ],
            vec![change],
        )
    };
    let target = || {
        leaf(
            "group",
            vec![
                ("jid", AttrValue::Jid(group("120363000000000025"))),
                ("subject", text("Novo")),
            ],
            vec![],
        )
    };
    let linked = parse_group_notification(&notification(leaf(
        "link",
        vec![("link_type", text("sub_group"))],
        vec![target()],
    )))
    .unwrap();
    let GroupNotification::Changed { changes, .. } = linked else {
        panic!()
    };
    assert!(
        matches!(&changes[..], [GroupChangeKind::Linked { link_type, group: g }] if link_type == "sub_group" && g.name.as_deref() == Some("Novo"))
    );

    let unlinked = parse_group_notification(&notification(leaf(
        "unlink",
        vec![
            ("unlink_type", text("sub_group")),
            ("unlink_reason", text("delete_parent")),
        ],
        vec![target()],
    )))
    .unwrap();
    let GroupNotification::Changed { changes, .. } = unlinked else {
        panic!()
    };
    assert!(
        matches!(&changes[..], [GroupChangeKind::Unlinked { reason: Some(r), .. }] if r == "delete_parent")
    );

    assert!(
        parse_group_notification(&notification(leaf("link", vec![], vec![target()]))).is_none(),
        "sem link_type"
    );
    assert!(
        parse_group_notification(&notification(leaf(
            "link",
            vec![("link_type", text("sub_group"))],
            vec![]
        )))
        .is_none(),
        "sem group"
    );
}
