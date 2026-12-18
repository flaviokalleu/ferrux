# Ferrux

Biblioteca não oficial do WhatsApp em Rust nativo. **Em desenvolvimento:** hoje ela lê quadros binários de entrada, decodifica o nó binário (com zlib limitado), executa o handshake Noise XX do lado cliente, verifica o certificado do servidor e tem um transporte WebSocket/TLS (rustls + ring) testado contra um servidor local. Ainda não conectou ao WhatsApp real.

## Como rodar

```sh
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Versão mínima de Rust: 1.88, verificada com `cargo +1.88.0 test --locked --workspace`.

## Exemplo

```rust
use ferrux::FrameReader;

let mut reader = FrameReader::new();
let frames = reader.push(&[0, 0, 2, 0xAA, 0xBB]).unwrap();
assert_eq!(frames, vec![vec![0xAA, 0xBB]]);
reader.finish().unwrap();
```

## Estrutura

- `crates/ferrux/src/frame.rs`: decodificador de quadros (`decode_frame`, `FrameReader`).
- `crates/ferrux/src/binary/`: nó binário (`decode_node`, `unpack`, tokens).
- `crates/ferrux/src/noise.rs`: handshake Noise XX e transporte.
- `crates/ferrux/src/cert.rs`, `xeddsa.rs`: certificado do servidor.
- `crates/ferrux/src/transport.rs`: WebSocket + TLS.
- `crates/ferrux/src/handshake.rs`: `HandshakeMessage` e handshake completo.
- `crates/ferrux/src/keys.rs`: par de chaves Curve25519 e assinatura XEdDSA.
- `crates/ferrux/src/signal/`: Signal (X3DH, Double Ratchet, Sender Keys) e serialização das sessões.
- `crates/ferrux/src/appstate/`: App State Sync (LTHash, MACs, patches).
- `crates/ferrux/src/history/`: History Sync.
- `crates/ferrux/src/auth/`: `ClientPayload`, QR, código de pareamento e confirmação do pareamento.
- `crates/ferrux/src/device/`: estado do dispositivo gravado e processamento de mensagens recebidas.
- `crates/ferrux/src/media/`: cifra e verificação de mídia.
- `crates/ferrux/src/message/`: conteúdo, padding, nó `enc` e prekeys de mensagens 1:1.
- `crates/ferrux/src/reconnect.rs`: decisão de reconexão e espera exponencial.
- `crates/ferrux/src/store.rs`: arquivo de estado cifrado com gravação atômica.
- `crates/ferrux/tests/`: aceite das fases 1 e 2; vetores e geradores em `tests/fixtures`.
- `docs/auditoria.md`: auditoria das referências (fase 0).
- `PROGRESS.md`: estado de cada entrega.

---

## English

Unofficial WhatsApp library in native Rust, **under development**. It currently decodes incoming frames and binary nodes, runs the client side of the Noise XX handshake and verifies the server certificate and has a WebSocket/TLS transport (rustls + ring) tested against a local server. It has not connected to the real WhatsApp servers yet. Run the four commands above. The minimum supported Rust version is 1.88. See `docs/auditoria.md` for the reference audit and `PROGRESS.md` for status.

Licença: MIT OR Apache-2.0. / License: MIT OR Apache-2.0.
