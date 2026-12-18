# Avaliação das bibliotecas candidatas

Em 17 de dezembro de 2026, um projeto temporário em Linux x86_64 testou nove bibliotecas com Rust estável 1.100.1 e [edição 2024](https://doc.rust-lang.org/edition-guide/rust-2024/index.html). O ensaio foi isolado do Ferrux. As versões abaixo servem para identificar o que foi testado. Reavalie-as antes de usá-las no produto.

## O que o ensaio verificou

| Candidatas | Observação local |
| --- | --- |
| [bytes 1.12.2](https://docs.rs/bytes/1.12.2/bytes/) e [Prost 0.14.6](https://docs.rs/prost/0.14.6/prost/) | Decodificação de uma mensagem Protobuf sintética com bytes conhecidos e rejeição de uma versão truncada. |
| [proptest 1.12.0](https://docs.rs/proptest/1.12.0/proptest/) | Codificação e decodificação de sequências geradas com até 128 bytes. |
| [secrecy 0.10.3](https://docs.rs/secrecy/0.10.3/secrecy/) e [zeroize 1.9.2](https://docs.rs/zeroize/1.9.2/zeroize/) | O formato `Debug` ocultou o valor sintético. O conteúdo do buffer verificado foi zerado. |
| [rustls 0.23.49](https://docs.rs/rustls/0.23.49/rustls/) | Construção de uma configuração de cliente com AWS-LC e envio antecipado desativado. Sem conexão TLS externa. |
| [Tokio 1.54.2](https://docs.rs/tokio/1.54.2/tokio/) e [Axum 0.8.9](https://docs.rs/axum/0.8.9/axum/) | Construção de uma rota e verificação de uma fila limitada, inclusive quando cheia. |
| [tokio-tungstenite 0.30.0](https://docs.rs/tokio-tungstenite/0.30.0/tokio_tungstenite/) | No teste de Protobuf, a mensagem WebSocket binária preservou a carga útil em memória. |

## Comparação de configurações

Nas duas configurações, os **cinco testes** passaram e o Clippy terminou sem avisos com `-D warnings`. A diferença foi habilitar a feature `ws` no Axum. O cliente WebSocket continuou presente nas duas.

| Resultado | Axum sem `ws` | Axum com `ws` |
| --- | ---: | ---: |
| Entradas no lockfile, incluindo o pacote de ensaio | 112 | 132 |
| Vulnerabilidades apontadas pelo cargo-audit | 0 | 0 |
| Avisos de versões duplicadas no cargo-deny | 1 | 12 |
| Erros de licenças e origens conforme a política do ensaio | 0 | 0 |

Ao habilitar `ws`, o Axum trouxe `tokio-tungstenite` 0.29.0 junto da versão 0.30.0 do cliente. **Mantenha a API em uma crate separada e habilite `ws` apenas ao implementar o servidor WebSocket.** Reavalie a árvore nessa etapa. Separar crates preserva a instalação mínima da biblioteca, mas uma aplicação que combinar as duas ainda pode incluir ambas as versões.

**Limite de Rust puro.** O compilador sinalizou que `rustls::crypto::ring::default_provider` está obsoleto na versão testada. Os ensaios finais usaram `aws-lc-rs` 1.20.0, que chama [AWS-LC por FFI](https://github.com/aws/aws-lc-rs). A escolha do provedor de produção permanece em aberto. Verifique o suporte, a manutenção e as garantias de segurança antes de aceitar qualquer alternativa.

## Como revalidar

As dependências eram de teste. O ensaio usou Tokio com `rt`, `time`, `sync` e `net`. Para os pacotes abaixo, as features padrão foram desativadas.

| Pacote | Features habilitadas |
| --- | --- |
| tokio-tungstenite | `connect`, `rustls-tls-webpki-roots` |
| rustls | `std`, `aws_lc_rs`, `prefer-post-quantum` |
| axum | `http1`, `json`, `tokio`, com e sem `ws` |
| proptest | `std` |

No workspace que estiver sob avaliação, confira versões, inclua as dependências de teste nas verificações de licença e duplicidade e compare os resultados com o mesmo conjunto de testes.

```sh
cargo tree --locked -d
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo audit --deny warnings
cargo deny --locked check --show-stats
```

A avaliação usou cargo-audit 0.23.0 com 1.659 avisos no [banco RustSec dessa data](https://github.com/RustSec/advisory-db/tree/79da0be5562ad9d0ef2455b2ec0144c376375db4). A cópia local estava na mesma revisão do repositório remoto. O [cargo-deny](https://embarkstudios.github.io/cargo-deny/) 0.22.3 verificou declarações de licença e origens conforme uma política experimental. O ensaio não certifica segurança, licenciamento do produto ou compatibilidade com o WhatsApp.

## Referências para revisar a implementação

- Use o [OWASP ASVS 5.0.0](https://asvs.owasp.org/) para definir critérios testáveis de autenticação, autorização e proteção de dados na API.
- Confira [limites e autorização de WebSockets](https://cheatsheetseries.owasp.org/cheatsheets/WebSocket_Security_Cheat_Sheet.html) e [proteção contra SSRF](https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html) antes de expor operações de rede.
- Siga as recomendações de [segurança do GitHub Actions](https://docs.github.com/en/actions/reference/security/secure-use) ao configurar a CI. Consulte o [RustSec](https://rustsec.org/) novamente sempre que alterar o lockfile.
