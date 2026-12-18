//! Classificação de quedas (códigos do whatsmeow) e espera exponencial.

use std::time::Duration;

use ferrux::reconnect::{Backoff, Disconnect, classify_connect_failure, classify_stream_error};
use ferrux::{AttrValue, Content, Node};

fn node(tag: &str, attrs: &[(&str, &str)], children: Vec<Node>) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs
            .iter()
            .map(|(k, v)| (k.to_string(), AttrValue::Text(v.to_string())))
            .collect(),
        content: if children.is_empty() {
            Content::None
        } else {
            Content::Nodes(children)
        },
    }
}

#[test]
fn stream_error() {
    let conflict = |kind| vec![node("conflict", &[("type", kind)], vec![])];
    assert_eq!(
        classify_stream_error(&node("stream:error", &[("code", "515")], vec![])),
        Disconnect::RestartNow
    );
    assert_eq!(
        classify_stream_error(&node(
            "stream:error",
            &[("code", "401")],
            conflict("device_removed")
        )),
        Disconnect::LoggedOut
    );
    assert_eq!(
        classify_stream_error(&node("stream:error", &[], conflict("replaced"))),
        Disconnect::Replaced
    );
    assert_eq!(
        classify_stream_error(&node("stream:error", &[("code", "503")], vec![])),
        Disconnect::Retry
    );
    assert_eq!(
        classify_stream_error(&node("stream:error", &[("code", "999")], vec![])),
        Disconnect::Stop { code: 999 }
    );
    assert_eq!(
        classify_stream_error(&node("stream:error", &[("code", "x")], vec![])),
        Disconnect::Stop { code: 0 }
    );
}

#[test]
fn falha_de_login() {
    let failure =
        |reason| classify_connect_failure(&node("failure", &[("reason", reason)], vec![]));
    for logged_out in ["401", "403", "406"] {
        assert_eq!(failure(logged_out), Disconnect::LoggedOut);
        assert!(!failure(logged_out).should_reconnect());
    }
    assert_eq!(failure("402"), Disconnect::TempBanned);
    assert_eq!(failure("405"), Disconnect::ClientOutdated);
    assert!(failure("503").should_reconnect());
    assert!(failure("500").should_reconnect());
    assert_eq!(failure("409"), Disconnect::Stop { code: 409 });
}

#[test]
fn espera_exponencial_limitada() {
    let backoff = Backoff {
        base: Duration::from_secs(1),
        max: Duration::from_secs(60),
        max_attempts: Some(10),
    };
    // Sem sorteio, a espera é a metade do teto; com o máximo, o teto inteiro.
    assert_eq!(backoff.delay(0, 0), Some(Duration::from_millis(500)));
    assert_eq!(
        backoff.delay(0, u64::MAX),
        Some(Duration::from_millis(500) + Duration::from_nanos(u64::MAX % 500_000_001))
    );
    assert_eq!(backoff.delay(3, 0), Some(Duration::from_secs(4)));
    for attempt in 0..10 {
        let d = backoff.delay(attempt, 123_456_789).unwrap();
        assert!(
            d <= Duration::from_secs(60) && d >= Duration::from_millis(500),
            "{attempt}: {d:?}"
        );
    }
    assert_eq!(backoff.delay(9, 0), Some(Duration::from_secs(30)));
    assert_eq!(backoff.delay(10, 0), None);
    let unlimited = Backoff {
        max_attempts: None,
        ..backoff
    };
    assert_eq!(unlimited.delay(u32::MAX, 0), Some(Duration::from_secs(30)));
}
