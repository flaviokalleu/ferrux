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
- `crates/ferrux-api/`: API HTTP separada (REST `/v1`, webhooks assinados, `openapi.json`).
- `crates/ferrux/src/client/`: conexão cifrada e laço da sessão (`run_session`).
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

## Uso (resumo)

```rust,ignore
let mut frames = FrameTransport::connect(&TransportConfig::default(), WA_CONN_HEADER.to_vec()).await?;
let noise = perform_handshake(&mut frames, params).await?;          // params com o ClientPayload
let mut conn = ferrux::client::Connection::new(frames, noise);
let mut device = ferrux::device::Device::open(store, || estado_novo())?;
let fim = ferrux::client::run_session(&mut conn, &mut device, KEEPALIVE_INTERVAL, &mut |evento| { /* ... */ }, desligar).await?;
```

Nenhum fluxo foi validado contra o WhatsApp real: veja `PROGRESS.md`.

## API HTTP (`ferrux-api`)

```sh
# chave em claro -> SHA-256 hex; só o hash vai para a configuração
HASH=$(printf '%s' "$MINHA_CHAVE" | sha256sum | cut -d' ' -f1)
FERRUX_API_KEYS="cliente-a:messages:write,messages:read,audit:$HASH" \
FERRUX_LISTEN=127.0.0.1:8080 cargo run -p ferrux-api
```

Variáveis opcionais: `FERRUX_RATE_PER_MINUTE` (120), `FERRUX_QUOTA_MESSAGES` (10000), `FERRUX_WEBHOOK_URL` e `FERRUX_WEBHOOK_SECRET` (juntas), `FERRUX_WEBHOOK_MAX_ATTEMPTS` (5), `FERRUX_WEBHOOK_BACKOFF_MS` (1000). O contrato está em `crates/ferrux-api/openapi.json`. `GET /healthz` não exige chave. SIGTERM ou Ctrl-C termina depois das requisições em curso. Os dados ficam só em memória por enquanto. As mensagens aceitas ficam `queued` até existir envio por sessão real.

`GET /v1/events` abre um WebSocket com os eventos do próprio cliente (escopo `messages:read`).

`GET /metrics` expõe as métricas no formato Prometheus para chaves com o escopo `metrics`. Os rótulos usam só o método, o modelo da rota e o status. Cada requisição gera uma linha JSON em stderr (`request_id`, método, rota, status, duração), sem caminho, cliente nem conteúdo.

CLI (`ferrux-cli`), com a chave só por variável de ambiente:

```sh
export FERRUX_API_URL=http://127.0.0.1:8080 FERRUX_API_KEY=...
cargo run -p ferrux-api --bin ferrux-cli -- send 5511900000001 "olá" --idempotency-key k1
cargo run -p ferrux-api --bin ferrux-cli -- list --limit 20
cargo run -p ferrux-api --bin ferrux-cli -- get <id>
```

Sai com 0 em sucesso, 1 em erro da API (o JSON do erro vai para a saída) e 2 em erro de uso ou de conexão.

