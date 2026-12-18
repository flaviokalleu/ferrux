# Auditoria das referências (fase 0)

Data da consulta: 2026-12-17. Clones parciais (`git clone --filter=blob:none`) da branch padrão.
Nenhum código, esquema ou tabela das referências foi copiado para o Ferrux; os únicos
dados reutilizados são dois vetores de teste de poucos bytes do oxidezap (MIT), citados abaixo.

Legenda: **Obs.** = observado no código no SHA indicado. **Hip.** = hipótese ainda não
confirmada no código ou em ambiente real.

## Referências

| Referência | SHA consultado (data do commit) | Licença (verificada em) | Situação | Dependências relevantes |
| --- | --- | --- | --- | --- |
| [tulir/whatsmeow](https://github.com/tulir/whatsmeow) | `6986d8707c02e6ddda2962e6acc32cfe9d84243f` (2026-12-16) | MPL-2.0 (`LICENSE`, API do GitHub) | ativo | `go.mau.fi/libsignal`, `coder/websocket`, `golang.org/x/crypto`, `protobuf` (`go.mod`) |
| [WhiskeySockets/Baileys](https://github.com/WhiskeySockets/Baileys) | `090f1ba18e633725e3e1092f155ea8e49cc0a373` (2026-12-18) | MIT por pacote (`packages/baileys/LICENSE`; `packages/core/Cargo.toml`); sem LICENSE na raiz, a API do GitHub informa `None` | ativo | `baileys-core` (Rust/WASM sobre `wacore-*` do oxidezap @ `ec30606e`), `libsignal`, `ws`, `pino` |
| [oxidezap/whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) | `22b6899c3fdf262fa5b5eafaa86707e4b7b46469` (2026-12-17) | MIT (`LICENSE`, `Cargo.toml`) | ativo | `ring` por padrão (C/asm via FFI), `aws-lc-rs` opcional (FFI), `prost`, `tokio`; `deny.toml` presente |
| [vinikjkkj/zapo](https://github.com/vinikjkkj/zapo) | `bcc917ef6d396bcf356e69d19ac8f1ee5bdceb23` (2026-12-11) | MIT (`LICENSE`, `package.json`) | ativo | runtime: `ws`, `pino` (peer); `packages/native` opcional em Rust (N-API/WASM) |
| [WhiskeySockets/whatsapp-rust-bridge](https://github.com/WhiskeySockets/whatsapp-rust-bridge) | `4b185ecf26b2f0077606ba8b181cc6ae0d562ef9` (2026-05-14) | MIT (`package.json`); sem LICENSE no repositório | **arquivado** (API do GitHub: `archived=true`) | `wacore-*` do oxidezap via git `branch = "main"` (sem fixar revisão) |

Continuação do bridge: **Obs.** `Baileys/packages/core` (crate `baileys-core`) contém os mesmos módulos
(`noise_session.rs`, `binary.rs`, `appstate.rs`, `audio.rs`, `image_utils.rs`, `sticker_metadata.rs`)
e passa a fixar o oxidezap por revisão (`rev = "ec30606e..."`). As duas implementações delegam o
quadro binário ao mesmo `FrameDecoder` do `wacore-noise`, portanto **não são fontes independentes**
entre si nem do oxidezap para a camada de quadros.

## Componente auditado nesta entrega: quadro binário de entrada

| Componente | Repositório e SHA | Arquivo ou teste | Conclusão | Lacunas |
| --- | --- | --- | --- | --- |
| Formato | whatsmeow `6986d87` | `socket/framesocket.go` `processData`; `socket/constants.go` (`FrameLengthSize = 3`, `FrameMaxSize = 1 << 24`) | **Obs.** Entrada = 3 bytes big-endian de comprimento + carga útil; sem cabeçalho na entrada. | Entrada não valida limite: confia no limite de leitura do WebSocket (`SetReadLimit(FrameMaxSize)`). |
| Formato | oxidezap `22b6899` | `wacore/noise/src/framing.rs` `FrameDecoder::decode_frame`; testes `test_frame_decoder`, `test_frame_decoder_multiple_frames` | **Obs.** Mesmo formato. Comentário cita WA Web `if (t >= 1 << 24)`; o limite só é aplicado no envio porque 3 bytes não passam de `0xFFFFFF`. | Sem limite local configurável na entrada; reserva antecipada limitada a 64 KiB. |
| Formato | Zapo `bcc917e` | `src/transport/noise/WaFrameCodec.ts` (`WA_MAX_FRAME_LENGTH = (1 << 24) - 1`, `maxFrameLength` configurável); teste `src/transport/noise/__tests__/frame-codec.test.ts` | **Obs.** Mesmo formato; rejeita comprimento acima do limite local assim que lê o prefixo. | Erro é `Error` genérico, sem tipo. |
| Formato | Baileys `090f1ba` / bridge `4b185ec` | `packages/core/src/noise_session.rs` `decode_frame` → `wacore_noise::FrameDecoder` | **Obs.** Reutilizam o oxidezap. | Não independentes. |
| Etapa da conexão | whatsmeow, oxidezap | `socket/constants.go` `WAConnHeader = {'W','A',6,DictVersion=3}`; `wacore/binary/src/consts.rs` `WA_CONN_HEADER` | **Obs.** O cabeçalho `WA 06 03` só precede o **primeiro quadro de saída**. Os quadros de entrada carregam a resposta do handshake Noise e, depois, nós binários cifrados. | Interpretação da carga útil fica para a fase 2. |

### Limites

- **Limite do protocolo:** 3 bytes declaram no máximo `0xFFFFFF` = 16 777 215 bytes. Nenhum quadro pode declarar mais.
- **Limite local de segurança:** configurável em `1..=0xFFFFFF` (`FrameReader::with_limit`). Padrão = limite do protocolo, como no whatsmeow, oxidezap e Zapo. Um comprimento acima do limite local é rejeitado ao ler o prefixo, antes de copiar ou reservar o corpo.

### Vetores de teste independentes

- `[0,0,2,AA,BB, 0,0,3,CC,DD,EE]`: oxidezap `22b6899`, `wacore/noise/src/framing.rs`, teste `test_frame_decoder_multiple_frames` (MIT).
- `[0,0,5,1,2]` + `[3,4,5]`: mesmo arquivo, teste `test_frame_decoder` (MIT).

Os testes do Ferrux não geram os quadros com um codificador próprio. Não há codificador no Ferrux nesta fase.

## Visão por componente para as fases seguintes (localização, sem conclusão de conformidade)

| Componente | whatsmeow | oxidezap | Zapo | Baileys |
| --- | --- | --- | --- | --- |
| Noise / handshake | `socket/noisehandshake.go`, `handshake.go` (`Noise_XX_25519_AESGCM_SHA256`) | `wacore/noise`, `wacore/src/handshake` | `src/transport/noise` | `packages/core/src/noise_session.rs` |
| Nó binário | `binary/decoder.go`, `binary/encoder.go`, `binary/token` | `wacore/binary` | `src/transport/binary` | `packages/baileys/src/WABinary` |
| Signal | `go.mau.fi/libsignal` | `wacore/libsignal` | `src/signal` | `packages/libsignal` |
| Pareamento | `pair.go`, `pair-code.go` | `wacore/src/pair.rs`, `pair_code.rs` | `src/auth` | `packages/baileys/src/Utils` |
| App State | `appstate/` | `wacore/appstate` | `src/appstate` | `packages/core/src/appstate.rs` |

Todas essas localizações são **Obs.** de existência do arquivo. A correção de cada uma será confirmada na fase correspondente.

## Chamadas: evidências por capacidade

| Referência | Sinalização | Áudio | Vídeo |
| --- | --- | --- | --- |
| whatsmeow | **Obs.** `call.go` `handleCallEvent`, `RejectCall`: recebe eventos e recusa | **Obs.** ausente | **Obs.** ausente |
| oxidezap | **Obs.** `wacore/src/voip_control`, `voip/session.rs` | **Obs.** `voip/mlow`, `opus_packet.rs`, `rtp.rs`, `e2e_srtp.rs`, `hbh_srtp.rs` | **Obs.** `voip/h264.rs`, `sframe.rs` |
| Zapo | **Obs.** `packages/voip/src/signaling` | **Obs.** `packages/voip-media/src/media/WaMlow*`, `rtp.ts` | **Obs.** `packages/voip-media/src/media/h264.ts` |
| Baileys | **Obs.** `packages/voip` (README: pilha do oxidezap em WASM) | idem | idem |
| bridge | ausente | só forma de onda e duração de arquivos de áudio | ausente |

**Hip.:** a mídia de chamadas funciona nas duas direções nas implementações do oxidezap e do Zapo. Isso não foi verificado em ambiente real. As direções de envio e recebimento serão confirmadas na fase 6.

## Arquitetura mínima, dependências e ameaças

- **Arquitetura:** um workspace Cargo com uma crate de biblioteca, `crates/ferrux`. O módulo privado `frame` expõe `decode_frame`, uma função pura sobre `&[u8]`, e o `FrameReader`, que remonta quadros entre leituras. Transporte, Noise, nós binários e Signal entram nas fases 2 em diante, acima dessa camada.
- **Dependências (fase 1):** nenhuma; só a biblioteca padrão. As dependências da fase 2 estão na seção "Dependências adotadas".
- **FFI:** **Obs.** o oxidezap usa `ring` por padrão, com C e assembly, e tem `aws-lc-rs` como opção. As duas violam o requisito de 100% Rust nativo se forem adotadas como estão. A escolha de cripto e de TLS fica pendente para a fase 2.
- **Ameaças na camada de quadros:**
  - prefixo forjado para alocar muita memória: limite local antes de qualquer cópia, e só se guardam os bytes recebidos;
  - fluxo truncado: erro `UnexpectedEof` em `finish`;
  - dessincronização após erro: o erro é terminal e o estado não muda;
  - vazamento em logs: `Debug` mostra apenas comprimentos.
  - O servidor malicioso e a integridade da carga útil são tratados pela autenticação Noise, na fase 2.


## Fase 2: componentes auditados e implementados

### Nó binário (`crates/ferrux/src/binary`)

| Item | Fonte | Conclusão | Lacunas nas referências |
| --- | --- | --- | --- |
| Tokens (dicionário v3) | oxidezap `wacore/binary/src/tokens.json`; Zapo `src/transport/binary/tokens.ts`; whatsmeow `binary/token/token.go` | **Obs.** Os três são idênticos: 235 tokens de um byte e 4 × 256 de dois bytes. O Ferrux gera `tokens.rs` a partir dos dados MIT. | — |
| Decodificação | whatsmeow `binary/decoder.go`; Zapo `src/transport/binary/decoder.ts` | **Obs.** Tags 0, 236–239, 245–255; JIDs `JID_PAIR`, `AD_JID` (com tipo de domínio), `FB_JID`, `INTEROP_JID`; empacotamento nibble e hex; `BINARY_20` ignora os 4 bits altos. | **Obs.** whatsmeow `readJIDPair` e `readFBJID` fazem `user.(string)` sem checagem: uma lista na posição de usuário provoca pânico de asserção de tipo em Go. **Hip.:** pode haver `recover` acima, não verifiquei. Nenhuma referência limita a profundidade de aninhamento. |
| Byte de formato e zlib | whatsmeow `binary/unpack.go`; oxidezap `wacore/binary/src/util.rs` (16 MiB) | **Obs.** O bit `0x02` indica zlib. O Ferrux limita a saída a 16 MiB, como o oxidezap. | **Obs.** whatsmeow `Unpack` indexa `data[0]` sem checar entrada vazia (pânico) e descomprime sem limite (`io.ReadAll`). |
| Vetores | Zapo `codec-golden.json` (16 casos, MIT) | 16 de 16 decodificados. O caso `deviceZero` mostra que o codificador do Zapo normaliza `:0`; isso está documentado no teste. | — |

Limites locais do Ferrux: profundidade de 64 níveis, saída zlib de 16 MiB e UTF-8 obrigatório em tags, atributos e JIDs. Listas só são aceitas como conteúdo, o que fecha a recursão fora do controle de profundidade.

### Noise (`crates/ferrux/src/noise.rs`)

| Item | Fonte | Conclusão |
| --- | --- | --- |
| Padrão | whatsmeow `socket/noisehandshake.go`, `handshake.go`; oxidezap `wacore/noise`; Zapo `src/transport/noise/constants.ts` | **Obs.** É `Noise_XX_25519_AESGCM_SHA256` padrão, e o nome de 32 bytes com zeros equivale ao preenchimento da especificação. A única diferença: a primeira mensagem não aplica `MixHash` à carga vazia. As variantes IK e XXkem (ML-KEM) existem no oxidezap e no Zapo; o whatsmeow usa só XX e segue mantido, então o XX clássico é aceito. **Hip.:** o servidor continuará aceitando o XX clássico. |
| Nonce de transporte | whatsmeow `noisesocket.go` `generateIV` (contador de 32 bits) | **Obs.** Equivale ao nonce de 64 bits da especificação enquanto o contador for menor que 2^32. **Obs.** O whatsmeow incrementa o contador de leitura mesmo quando a decifragem falha; o Ferrux não incrementa, e a falha é terminal. |
| Vetores | cacophony (domínio público); transcrição gerada pelo código do whatsmeow (`tests/fixtures/geradores`) | Os dois passam: hash do handshake, as três mensagens e as mensagens de transporte. |

### Certificado do servidor (`crates/ferrux/src/cert.rs`, `xeddsa.rs`)

| Item | Fonte | Conclusão |
| --- | --- | --- |
| Raiz e serial | whatsmeow `WACertPubKey`/`WACertIssuerSerial`; oxidezap `WA_CERT_PUB_KEY`; Baileys `WA_CERT_DETAILS`; Zapo `ROOT_CA_PUBLIC_KEY_HEX` | **Obs.** Os quatro usam a mesma chave e o serial 0. |
| Regras | whatsmeow `verifyServerCert`, `checkCertValidity` | Raiz → intermediário → folha (XEdDSA). A chave da folha deve ser a chave estática do Noise. As datas `notBefore`/`notAfter` são conferidas com relógio injetado. A ausência das datas é erro: no whatsmeow ela vira "expirado". |
| Vetor | Cadeia sintética assinada com go.mau.fi/libsignal e aceita pelo `verifyServerCert` do whatsmeow | Passa; qualquer byte adulterado é recusado. Uma mutação na verificação XEdDSA quebra 3 testes. |

**Lacuna:** não há cadeia real assinada pela raiz do WhatsApp em nenhuma referência. A verificação com a raiz real só será comprovada numa conexão real.

### Dependências adotadas (2026-12-17; versões no `Cargo.lock`)

| Crate | Versão | Licença | Motivo | Verificação |
| --- | --- | --- | --- | --- |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | zlib com limite de saída | `#![forbid(unsafe_code)]`, sem `build.rs` |
| x25519-dalek / curve25519-dalek | 3.0.0 / 5.1.0 | BSD-3-Clause | X25519, conversão Montgomery→Edwards (XEdDSA) | Rust puro |
| aes-gcm | 0.11.1 | Apache-2.0 OR MIT | AEAD do Noise | Rust puro, feature `zeroize` |
| sha2 / hkdf | 0.11.3 / 0.13.0 | MIT OR Apache-2.0 | hash e HKDF do Noise, SHA-512 do XEdDSA | Rust puro |
| prost | 0.14.6 | Apache-2.0 | Protobuf (`CertChain`); candidato de `docs/validacao.md` | derive sem `protoc` nem `build.rs` |
| zeroize | 1.9.2 | MIT OR Apache-2.0 | apagar segredos | — |

O `cargo audit --deny warnings` passou com 47 crates. Ao subir a versão mínima para 1.88, a árvore deixou de usar o `ctutils` 0.4.2 (RUSTSEC-2026-0385). Com a versão mínima 1.85, o resolvedor ficava nessa versão vulnerável. `getrandom` usa `libc`, a interface de chamadas do sistema, sem código C compilado. Nenhuma dependência usa `cc`, `cmake` ou `bindgen`.

**Decisão de TLS (2026-12-17, responsável do projeto):** rustls 0.23.49 com o provedor *ring* 0.17.14, sem aws-lc. O *ring* compila C e assembly com `cc`: é a única exceção registrada ao requisito de Rust nativo e fica restrita ao TLS. Desde a 0.23.48, `rustls::crypto::ring::default_provider` está obsoleto porque não oferece troca de chaves pós-quântica no TLS. O código registra isso com `#[expect(deprecated, reason = ...)]`. **Risco aceito:** o TLS não terá proteção pós-quântica; o handshake Noise por cima continua sendo a camada que autentica o servidor do WhatsApp.

### Transporte (`crates/ferrux/src/transport.rs`)

| Item | Fonte | Conclusão |
| --- | --- | --- |
| URL e `Origin` | whatsmeow `socket/constants.go` | **Obs.** `wss://web.whatsapp.com/ws/chat`, `Origin: https://web.whatsapp.com`. |
| Limite de leitura | whatsmeow `framesocket.go` `SetReadLimit(FrameMaxSize)` | O Ferrux limita a mensagem WebSocket a `0xFFFFFF + 3` bytes. |
| Cabeçalho de introdução | whatsmeow `SendFrame`; oxidezap `encode_frame` | Só o primeiro quadro enviado o leva. Testado com os vetores do oxidezap. |
| Segurança | — | Só `wss://`. Certificado e nome do servidor validados pelo rustls. Prazo único para TCP, TLS e upgrade. |

Os testes usam um servidor `wss://` local com certificado autoassinado gerado no teste. Cobrem quadros juntos e divididos, `Origin`, certificado não confiável, nome errado, `ws://` recusado, fim no meio do quadro e prazo com relógio controlado. Rodaram 20 vezes seguidas sem falha. **Não houve conexão ao servidor real**: o responsável informou que ainda não há contas autorizadas.

| Crate (transporte) | Versão | Licença |
| --- | --- | --- |
| rustls / ring | 0.23.49 / 0.17.14 | Apache-2.0 OR ISC OR MIT / Apache-2.0 AND ISC |
| tokio / tokio-tungstenite | 1.54.2 / 0.30.0 | MIT |
| webpki-roots | 1.0.12 | CDLA-Permissive-2.0 (dados) |
| futures-util | 0.3.34 | MIT OR Apache-2.0 |
| rcgen, tokio-rustls (só testes) | 0.14.12, 0.26.6 | MIT OR Apache-2.0 |

`cargo audit --deny warnings`: 125 crates, nenhum alerta. Nenhum aws-lc na árvore.

### Handshake de conexão (`crates/ferrux/src/handshake.rs`)

| Item | Fonte | Conclusão |
| --- | --- | --- |
| Mensagens | whatsmeow `proto/waWa6/WAWebProtobufsWa6.proto` | **Obs.** `HandshakeMessage`: `clientHello` = 2 (`ephemeral` = 1), `serverHello` = 3 (`ephemeral` 1, `static` 2, `payload` 3), `clientFinish` = 4 (`static` 1, `payload` 2). Os campos pós-quânticos não são usados. |
| Sequência e prazo | whatsmeow `handshake.go` `doHandshake`, `NoiseHandshakeResponseTimeout` = 20 s | O certificado é verificado antes de enviar o `ClientFinish`. Qualquer falha encerra o handshake sem enviá-lo. |
| Vetor | Transcrição do whatsmeow refeita com a cadeia sintética como carga do `ServerHello` | O cliente do Ferrux reproduz byte a byte o `ClientHello` e o `ClientFinish` e decifra o primeiro quadro do servidor. |

---

## English summary

Phase 0 audited the five references above, at the SHAs listed. All of them agree on the incoming frame format: a 3-byte big-endian length followed by the payload. Only the first outgoing frame carries the `WA 06 03` connection header. The protocol limit is `0xFFFFFF` bytes. The Ferrux local limit is configurable and checked before the body is buffered. Baileys `packages/core` and the archived bridge reuse oxidezap's `FrameDecoder`, so they are not independent sources. The test vectors come from oxidezap's MIT-licensed tests. Phase 2 added the binary node decoder (validated against Zapo golden vectors), the Noise XX handshake (validated against cacophony and a whatsmeow-generated transcript) and server certificate verification (validated against a whatsmeow/libsignal-signed synthetic chain). Dependencies are pure Rust; The WebSocket transport uses rustls with the ring provider (an accepted, documented exception to the pure-Rust rule; no post-quantum TLS key exchange) and is tested against a local wss server. No connection to the real WhatsApp servers was made.

### Signal (`crates/ferrux/src/signal/`, `keys.rs`)

| Item | Fonte | Conclusão |
| --- | --- | --- |
| Formatos | go.mau.fi/libsignal v0.2.3 `serialize/WhisperTextProtocol.pb.go`; Zapo `src/signal` | **Obs.** Byte de versão `0x33` + Protobuf. `SignalMessage` {1 ratchetKey, 2 counter, 3 previousCounter, 4 ciphertext} + MAC de 8 bytes. `PreKeySignalMessage` {1 preKeyId, 2 baseKey, 3 identityKey, 4 message, 5 registrationId, 6 signedPreKeyId}. `SenderKeyMessage` {1 id, 2 iteration, 3 ciphertext} + assinatura de 64. `SenderKeyDistributionMessage` {1 id, 2 iteration, 3 chainKey, 4 signingKey}. |
| KDFs | libsignal `ratchet/Ratchet.go`, `keys/root`, `keys/message`, `groups/ratchet` | `WhisperText` (X3DH, prefixo 0xFF×32), `WhisperRatchet`, `WhisperMessageKeys` (80 bytes), `WhisperGroup` (48 bytes); cadeia por HMAC com 0x01/0x02; AES-256-CBC PKCS#7. |
| MAC | libsignal `SignalMessage.go` | HMAC-SHA256(identidade do remetente ‖ do destinatário ‖ mensagem), truncado em 8 bytes, comparado em tempo constante. |
| XEdDSA | libsignal `ecc/SignCurve25519.go` | r = SHA-512(0xFE‖0xFF×31 ‖ chave privada ‖ mensagem ‖ 64 bytes aleatórios); o bit de sinal fica no último byte. |
| Limites | libsignal `maxFutureMessages`, `maxMessageKeys`, `maxReceiverChains`, `archivedStatesMaxLength`, `maxStates` | 2000, 2000, 5, 40 e 5. |
| Divergência | libsignal Go `SessionCipher.go` | `previousCounter = max(index-1, 0)` em `uint32` estoura para `u32::MAX` quando o índice é 0. O Ferrux segue a especificação e o Zapo (0) e, como o libsignal Java, não usa o campo no recebimento. |
| PQXDH | Zapo `signal/session/pq-scope.ts` | O Zapo tem Kyber opcional; whatsmeow e libsignal Go não têm. **Não confirmado** como exigido pelo servidor; não implementado. |

Vetores: `tests/fixtures/libsignal_go_signal.tsv`, gerado pela libsignal em Go com aleatoriedade determinística e registrada (`geradores/libsignal_go_vector_test.go`). A libsignal Go é GPL-3.0: o Ferrux não copia código dela, só usa a saída do programa como dado de teste. Novas crates: hmac 0.13.0, cbc 0.2.1, aes 0.9.x (MIT OR Apache-2.0, Rust puro); `cargo audit` sem alertas em 127 crates.

### Fase 3: autenticação e sessões (`src/auth/`, `src/reconnect.rs`, `src/store.rs`, `src/signal/persist.rs`)

| Item | Fonte | Conclusão |
| --- | --- | --- |
| `ClientPayload` | whatsmeow `store/clientpayload.go`; `proto/waWa6` | **Obs.** Registro: `passive=false`, `pull=false`, `devicePairingData` {regid em 4 bytes BE, tipo 0x05, identidade, ID da prekey assinada em 3 bytes BE, chave, assinatura, `buildHash` = MD5 da versão, `DeviceProps`}. Login: `username`, `device`, `passive=true`, `pull=true`, `lidDbMigrated=true`, `lc=1`. Plataforma WEB (14), `WIFI_UNKNOWN`, `USER_ACTIVATED`. Versão padrão 2.3000.1059353698, configurável. |
| QR | whatsmeow `pair.go` `makeQRData` | `https://wa.me/settings/linked_devices#ref,noise,identidade,segredoADV,9` em base64 padrão. |
| `pair-success` | whatsmeow `pair.go` `handlePair` | HMAC-SHA256 com o segredo ADV (prefixo 6,5 se hosted); assinatura da conta sobre 6,0 ‖ detalhes ‖ identidade (6,5 se hosted); assinatura do dispositivo sobre 6,1 ‖ detalhes ‖ identidade ‖ chave da conta; resposta sem `accountSignatureKey`. Erros 500 `internal-error`, 401 `hmac-mismatch`, 401 `signature-mismatch`. |
| Quedas | whatsmeow `connectionevents.go`; `types/events` | 515 reinicia; 401 + `device_removed`, `failure` 401/403/406 = logout; `replaced` = substituída; 402 banimento temporário; 405 versão antiga; 500/503 tentam de novo; demais códigos param. A espera do Ferrux é exponencial com "equal jitter" e limite (o whatsmeow usa 2 s × número de erros). |
| Persistência | — | Formato próprio, versionado. A leitura valida tamanhos e limites e não devolve estado parcial. Arquivo: `FRXS` + versão + nonce de 12 bytes + AES-256-GCM (cabeçalho como AAD); temporário, `fsync`, `rename`, `fsync` do diretório. |

Vetores: `tests/fixtures/whatsmeow_pair.tsv` (gerador `geradores/whatsmeow_pair_vector_test.go`). Novas crates: md-5 0.11.0, base64 0.23.1, getrandom 0.4.4 (MIT OR Apache-2.0). `cargo audit`: 129 crates, nenhum alerta.

### Código de pareamento (`src/auth/pair_code.rs`)

whatsmeow `pair-code.go`: alfabeto `123456789ABCDEFGHJKLMNPQRSTVWXYZ` sobre 5 bytes aleatórios; chave = PBKDF2-HMAC-SHA256(código, sal, 131072 iterações, 32 bytes); chave pública efêmera cifrada com AES-256-CTR; embrulho = sal (32) ‖ IV (16) ‖ chave (32). No fim, o pacote de chaves é AES-256-GCM com a chave HKDF(DH efêmero, sal, `link_code_pairing_key_bundle_encryption_key`) sobre identidade ‖ identidade do celular ‖ aleatório ADV, e o segredo ADV é HKDF(DH efêmero ‖ DH de identidade ‖ aleatório, `adv_secret`). Vetores: `tests/fixtures/whatsmeow_pair_code.tsv`. Novas crates: pbkdf2 0.13.0, ctr 0.10.1 (MIT OR Apache-2.0).

### Fase 4: mensagens 1:1 (`src/message/`)

| Item | Fonte | Conclusão |
| --- | --- | --- |
| Padding | whatsmeow `message.go` `padMessage`/`unpadMessage` | N bytes de valor N (1 a 15; 0 vira 15). O nó `enc` com `v="3"` dispensa padding. O Ferrux recusa N = 0 e N maior que o texto. |
| Nó `enc` | whatsmeow `send.go` `encryptMessageForDevice` | `v="2"`, `type` = `pkmsg` ou `msg` (e `skmsg` em grupos). |
| Prekeys | whatsmeow `prekeys.go` | `registration` (4 bytes BE), `identity` (32), `skey` {`id` 3 bytes BE, `value` 32, `signature` 64}, `key` opcional, com ou sem `<keys>`. `<error>` = recusa do servidor. |
| `Message` | whatsmeow `proto/waE2E`, `proto/waCommon` | `conversation` 1, `extendedTextMessage` 6 {`text` 1, `contextInfo` 17 {`stanzaID` 1, `participant` 2, `quotedMessage` 3, `mentionedJID` 15}}, `reactionMessage` 46 {`key` 1 {`remoteJID` 1, `fromMe` 2, `ID` 3, `participant` 4}, `text` 2, `senderTimestampMS` 4}. |
| ID de mensagem | whatsmeow `send.go` `GenerateMessageID` | `3EB0` + hexadecimal maiúsculo dos 9 primeiros bytes de SHA-256(segundos Unix BE ‖ `usuario@c.us` ‖ 16 aleatórios). |
| Stanza de saída | whatsmeow `send.go` | `<message id type to><participants><to jid><enc/></to></participants><device-identity/></message>`; `type` = `text`, `reaction`, `media`, `poll`, `event`. Os próprios dispositivos recebem `deviceSentMessage` (campo 31) {`destinationJID` 1, `message` 2}. |
| Recibos | whatsmeow `receipt.go`, `types/presence.go` | `to` = `from` da mensagem, repassando `recipient` e `participant`; sem `type` = entregue; `read`, `read-self`, `played`, `played-self`, `inactive`, `sender`, `peer_msg`, `retry`, `server-error`, `hist_sync`. Leitura em lote: o primeiro ID em `id`, os demais em `<list><item id/></list>`, com `t`. |
| usync | whatsmeow `user.go` `usync`, `parseDeviceList` | `<iq xmlns="usync" type="get"><usync sid mode="query" last="true" index="0" context="message"><query><devices version="2"/></query><list><user jid/></list></usync></iq>`; resposta `user/devices/device-list/device id [is_hosted]`. Hosted vira `hosted` ou `hosted.lid`. |
| Edição/exclusão | whatsmeow `send.go` `BuildEdit`, `BuildRevoke`, `getEditAttribute`; `types/message.go` | Edição: `editedMessage` (58) → `protocolMessage` (12) {`key` 1, `type` 2 = 14, `editedMessage` 14, `timestampMS` 15}; exclusão: `protocolMessage` {`key`, `type` = 0}. Atributo `edit`: 1 edição, 7 exclusão própria, 8 por administrador. |
| Outros conteúdos | whatsmeow `proto/waE2E` | `contactMessage` 4 {`displayName` 1, `vcard` 16}; `locationMessage` 5 {lat 1, long 2, `name` 3, `address` 4}; `liveLocationMessage` 18 {lat 1, long 2, `caption` 6, `sequenceNumber` 7}; `ContextInfo` `forwardingScore` 21, `isForwarded` 22, `expiration` 25; embrulhos `viewOnceMessage` 37, `ephemeralMessage` 40, `viewOnceMessageV2` 55. |
| Mídia | whatsmeow `download.go` `getMediaKeys`, `validateMedia`, `downloadAndDecrypt`; `upload.go` `Upload` | HKDF-SHA256(mediaKey, sem sal, "WhatsApp {Image,Video,Audio,Document,History,App State,Sticker Pack,Link Thumbnail} Keys", 112) → iv 16, cifra 32, MAC 32, ref 32. Arquivo = AES-256-CBC ‖ HMAC(iv ‖ cifra)[..10]. Download confere SHA-256 do cifrado, MAC, decifra e confere SHA-256 do claro. |

### Estado do dispositivo (`src/device/`)

Formato próprio (Protobuf, versão 1) dentro do `EncryptedStore`. Cada mudança é gravada antes de valer na memória e antes de gerar eventos, para que uma falha de gravação deixe a mensagem sem confirmação e a reentrega funcione. Reentregas são descartadas pela chave `remetente|id` (até 10.000 lembradas). A identidade do remetente é aceita no primeiro uso e uma troca gera `IdentityChanged`, como o whatsmeow (que sobrescreve e emite evento).

### Ferramentas de projeto

`cargo-deny` 0.22.3 com `deny.toml`: avisos e crates sem manutenção falham; licenças permissivas listadas; aws-lc, OpenSSL e native-tls proibidos; só crates.io. Resultado: advisories, bans, licenses e sources OK; avisos de versões duplicadas (getrandom, syn, windows-sys) vindos de dependências transitivas.

### Grupos

whatsmeow `send.go` `sendGroup`, `participantListHashV2`; `message.go` `handleSenderKeyDistributionMessage`. A stanza leva `<participants>` com um `enc` 1:1 por dispositivo contendo só `Message{senderKeyDistributionMessage{groupID 1, axolotlSenderKeyDistributionMessage 2}}` e, no fim, `<enc v="2" type="skmsg">`; atributo `phash` = `2:` + base64 sem padding dos 6 primeiros bytes de SHA-256 dos `ADString` (`usuario.agente:dispositivo@servidor`) ordenados e concatenados. A Sender Key é identificada por (grupo, endereço do remetente). Simplificação registrada: o Ferrux sempre envia a distribuição; o whatsmeow só a envia aos dispositivos que ainda não a têm.

### History Sync

whatsmeow `message.go` (`handleHistorySyncNotification`: download como `MediaHistory`, `zlib.NewReader`, `proto.Unmarshal`), `proto/waHistorySync`. `HistorySyncNotification` {`fileSHA256` 1, `fileLength` 2, `mediaKey` 3, `fileEncSHA256` 4, `directPath` 5, `syncType` 6, `chunkOrder` 7, `progress` 9}; `HistorySync` {`syncType` 1, `conversations` 2 {`ID` 1, `messages` 2 {`message` 1 = `WebMessageInfo` {`key` 1, `message` 2, `messageTimestamp` 3}}}, `chunkOrder` 5, `progress` 6, `pushnames` 7 {`ID` 1, `pushname` 2}}. O Ferrux limita a descompressão e o número de conversas.

### App State Sync (`src/appstate/`)

whatsmeow `appstate/` (`keys.go` `expandAppStateKeys`, `hash.go`, `lthash/lthash.go`, `decode.go`, `encode.go`), `proto/waServerSync`, `proto/waSyncAction`.

- Chaves: HKDF-SHA256(chave, sem sal, `WhatsApp Mutation Keys`, 160) → índice, cifra do valor, MAC do valor, MAC do snapshot, MAC do patch (32 bytes cada).
- LTHash: para cada MAC de valor, HKDF-SHA256(MAC, sem sal, `WhatsApp Patch Integrity`, 128) somado ou subtraído em u16 little-endian com estouro.
- Valor: IV (16) ‖ AES-256-CBC(`SyncActionData` {index 1 JSON, value 2, padding 3, version 4}) ‖ HMAC-SHA512(chave MAC do valor, operação+1 ‖ keyID ‖ dados ‖ u64 BE(len(keyID)+1))[..32]. Índice: HMAC-SHA256(chave do índice, JSON).
- Snapshot MAC: HMAC-SHA256(LTHash ‖ versão u64 BE ‖ nome). Patch MAC: HMAC-SHA256(snapshotMAC ‖ MACs de valor ‖ versão ‖ nome).
- Cada mutação remove do LTHash o MAC de valor anterior do mesmo índice (primeiro dentro do patch, depois no armazenamento).
- Divergência intencional: o whatsmeow aceita um LTHash divergente quando a versão é a seguinte; o Ferrux recusa com `LtHashMismatch` e deixa a decisão (sincronização completa) ao chamador.
- Nova dependência: `serde_json` 1.0.157 (MIT OR Apache-2.0, sem FFI), para ler e escrever os índices JSON; traz `serde_core`, `itoa`, `memchr` (Unlicense OR MIT) e `zmij` (MIT). `cargo audit` e `cargo deny` sem alertas.

