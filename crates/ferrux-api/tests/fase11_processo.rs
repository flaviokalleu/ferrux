//! Fase 11: o binário sobe, responde `/healthz`, recusa configuração inválida
//! e termina com sucesso ao receber SIGTERM.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ferrux-api");
const KEY_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Mata o processo se o teste falhar antes do SIGTERM.
struct Guard(std::process::Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn get(address: &str, path: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn sobe_responde_saude_e_desliga_com_sigterm() {
    let child = Command::new(BIN)
        .env(
            "FERRUX_API_KEYS",
            format!("cliente:messages:read:{KEY_HASH}"),
        )
        .env("FERRUX_LISTEN", "127.0.0.1:0")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let mut stderr = BufReader::new(child.0.stderr.take().unwrap());
    let mut line = String::new();
    stderr.read_line(&mut line).unwrap();
    let address = line.trim().rsplit(' ').next().unwrap().to_owned();
    assert!(line.starts_with("ferrux-api ouvindo em"), "{line}");

    let health = get(&address, "/healthz");
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    assert!(health.contains(r#"{"status":"ok"}"#));
    assert!(get(&address, "/v1/messages").starts_with("HTTP/1.1 401"));

    let killed = Command::new("kill")
        .args(["-TERM", &child.0.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let status = child.0.wait().unwrap();
    assert!(status.success(), "saída {status:?}");
    let mut rest = String::new();
    stderr.read_to_string(&mut rest).unwrap();
    assert!(rest.contains("desligando"), "{rest}");
    // Uma linha JSON por requisição, com o modelo da rota.
    let logs: Vec<serde_json::Value> = rest
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let routes: Vec<(&str, u64)> = logs
        .iter()
        .map(|l| (l["route"].as_str().unwrap(), l["status"].as_u64().unwrap()))
        .collect();
    assert!(routes.contains(&("/healthz", 200)), "{rest}");
    assert!(routes.contains(&("/v1/messages", 401)), "{rest}");
    assert!(
        logs.iter()
            .all(|l| l["request_id"].as_str().is_some_and(|id| !id.is_empty()))
    );
}

#[test]
fn configuracao_invalida_nao_sobe() {
    for keys in [
        "",
        "sem-escopo",
        "c:escopo-inexistente:00",
        &format!("c:messages:read:{}", &KEY_HASH[2..]),
    ] {
        let output = Command::new(BIN)
            .env("FERRUX_API_KEYS", keys)
            .env("FERRUX_LISTEN", "127.0.0.1:0")
            .output()
            .unwrap();
        assert!(!output.status.success(), "{keys:?} deveria falhar");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("FERRUX_API_KEYS"), "{stderr}");
    }
}
