# Segurança do Ferrux

Revisão da fase 10 sobre o código atual da crate `ferrux`. Também cobre a API HTTP da fase 7 (`ferrux-api`). Os workers da fase 8 ainda não existem.

## Modelo de ameaças

| Ativo | Ameaça | Controle no código | Evidência |
| --- | --- | --- | --- |
| Chaves de identidade, prekeys, sessões, Sender Keys, chaves de App State | Vazamento em disco | `EncryptedStore`: AES-256-GCM, cabeçalho como AAD, gravação atômica; a chave do arquivo vem do chamador | `tests/fase3_persistencia.rs`, `tests/fase4_aceite.rs` |
| Os mesmos | Vazamento em logs, erros e `Debug` | `Debug` manual que oculta segredos e conteúdo; `Zeroizing` e zeragem dos Protobuf intermediários | testes que conferem `format!("{:?}")` em sessões, eventos, mídia, notificações e dispositivo |
| Canal com o servidor | Interceptação, servidor falso | Só `wss://`; raízes webpki; Noise XX com certificado do servidor verificado (XEdDSA, validade, emissor) antes do `ClientFinish` | `tests/fase2_certificado.rs`, `tests/fase2_handshake.rs` |
| Mensagens | Adulteração, repetição, reordenação | MAC do Signal; deduplicação por remetente e ID; o estado só muda depois de gravar | `tests/fase2_signal.rs`, `tests/fase4_aceite.rs`, `tests/fase10_entradas_invalidas.rs` |
| Pareamento | Troca da conta ou do dispositivo | HMAC com o segredo ADV, assinaturas da conta e do dispositivo, prefixos 6,0/6,1/6,5 | `tests/fase3_pareamento.rs` |
| Mídia e histórico | Arquivo trocado ou corrompido | SHA-256 do arquivo cifrado, MAC, SHA-256 final; limites de tamanho e de descompressão | `tests/fase4_midia.rs`, `tests/fase4_historico.rs` |
| App State | Patch forjado ou antigo | MACs de conteúdo, índice, snapshot e patch; LTHash estrito; recusa de versão antiga | `tests/fase4_appstate.rs` |
| Processo | Pânico ou alocação sem limite com dados externos | Limites (quadro 16 MiB, zlib 16 MiB, profundidade de nó, saltos do Signal 2000, estados, listas gravadas, conversas do histórico); erros tipados | `tests/fase10_entradas_invalidas.rs`, `tests/fase2_no_binario.rs` |

| API: dados de um cliente | Acesso por outro cliente | Toda consulta filtra pelo cliente da chave; um ID de outro cliente dá 404 | `crates/ferrux-api/tests/fase7_aceite.rs` |
| API: chaves | Vazamento ou adivinhação | Só o SHA-256 fica na configuração; comparação em tempo constante passando por todas as chaves; `Debug` sem hash; limite de taxa por cliente | idem |
| Webhooks | Forja e repetição | HMAC-SHA256 sobre timestamp e corpo; o `Verifier` recusa janela acima de 300 s e evento repetido; o evento não leva o texto da mensagem | idem e teste de unidade em `webhook/sign.rs` |
| Webhooks | Receptor fora do ar | Até `max_attempts` tentativas, timeout de 10 s por tentativa, espera exponencial; a falha definitiva fica em `/v1/webhooks/failures` | idem |

## Verificações feitas

- `#![forbid(unsafe_code)]` na crate; nenhum `unsafe`.
- `unwrap`/`expect` em produção só onde o tamanho é fixo pela construção (HKDF, HMAC, fatias de 16/32 bytes); nenhum depende de dado externo.
- Mutações determinísticas (`tests/fase10_entradas_invalidas.rs`) sobre entradas válidas de: quadros, nó binário, zlib, parsers de stanza, certificado, `pair-success`, conteúdo de mensagem, mídia, histórico, App State, `pkmsg`, estado gravado, sessões e Sender Keys. Nenhum pânico. Onde há autenticação, as únicas entradas alteradas aceitas produzem o mesmo resultado que a original:
  - bytes acrescentados no fim que formam campos Protobuf desconhecidos (o whatsmeow aceita da mesma forma);
  - o `registrationId` externo da `pkmsg`, que a libsignal também não autentica.
- Dependências: `cargo audit --deny warnings` e `cargo deny check` (avisos, licenças, origens, proibição de aws-lc/OpenSSL/native-tls) sem alertas; SBOM CycloneDX em `docs/sbom/ferrux.cdx.json` (91 componentes) e `docs/sbom/ferrux-api.cdx.json` (81), todos com licença permissiva; `cargo audit` em 161 crates.
- SSRF: a biblioteca só abre a URL `wss://` configurada e ainda não baixa mídia por URL. A URL do webhook vem do operador, não do cliente da API.

## Riscos restantes

- **Provedor TLS `ring`:** o rustls o marca como obsoleto por não ter troca de chaves pós-quântica. Decisão registrada em `docs/auditoria.md`.
- **LTHash estrito:** o Ferrux recusa um LTHash divergente que o whatsmeow aceita em certos casos. Isso pode exigir sincronizações completas a mais. Só dá para avaliar com contas reais.
- **Identidade remota trocada:** é aceita e gera `IdentityChanged` (TOFU, como no whatsmeow). Não há bloqueio automático.
- **Falta de retentativa:** sem o recibo de retentativa, uma mensagem que não decifra só recebe `ack` e se perde.
- **Fuzzing com cobertura:** não feito, porque o `cargo-fuzz` exige nightly. O teste de mutações cobre os parsers públicos sem cobertura guiada.
- **Concorrência:** não há estado compartilhado entre tarefas (o `Device` é `&mut`). Os testes de concorrência ficam para quando houver múltiplos workers (fase 8).
- **API em memória:** reiniciar perde mensagens, idempotência, auditoria e falhas (fase 8).
- **Webhook único:** um só URL recebe os eventos de todos os clientes, com o nome do cliente no corpo. Um URL por cliente fica para quando houver cadastro de clientes.
- **Interoperabilidade:** nada foi validado contra o servidor real. Contas autorizadas são necessárias.
