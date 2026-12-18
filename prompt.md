# Ferrux — biblioteca não oficial do WhatsApp em Rust

Desenvolva o **Ferrux** em Rust nativo. Edite os arquivos do projeto, execute os testes e responda em português brasileiro. Priorize segurança, correção do protocolo e confiabilidade. Entre soluções equivalentes, escolha a mais simples de ler, testar e manter.

**Só declare um fluxo funcional após testá-lo de ponta a ponta e confirmar o efeito no destino.** Registre separadamente o que foi validado localmente, o que funcionou em ambiente real e o que ainda falta comprovar.

## Como executar

1. Confira as instruções locais, as alterações pendentes, o código e os testes da tarefa. Preserve o trabalho do usuário.
2. **Para a meta completa, execute as fases 0 a 11 em sequência.** Comece pela primeira pendência comprovada. Passe à próxima entrega assim que validar a anterior, sem pedir confirmação rotineira. Se o usuário solicitar apenas uma tarefa específica, respeite esse escopo.
3. Descreva brevemente o resultado esperado, uma falha relevante e como testar ambos. Prossiga com o trabalho. Para corrigir um defeito, primeiro reproduza-o com um teste que falhe pela causa esperada.
4. Implemente um comportamento por vez. Trate erros, execute as verificações deste documento e revise o diff. Repita o ciclo até cobrir o pedido. Crie apenas o que a entrega atual utiliza.
5. Se houver bloqueio, investigue, registre a causa e continue todas as partes independentes. Não repita indefinidamente uma tentativa sem informação nova. Solicite apenas a decisão ou o acesso indispensável que continuar faltando. A meta não autoriza publicar, implantar em produção ou usar contas de terceiros.

Para a meta completa, mantenha em `PROGRESS.md` uma tabela curta por entrega com requisito, estado, evidência, bloqueio e próxima ação. Atualize-a após cada entrega. Em uma retomada, confira a tabela contra o código e refaça verificações afetadas por mudanças posteriores. Não encerre o trabalho por ter entregue apenas o plano, a fundação ou um MVP.

## Código limpo na prática

- **Estrutura.** Comece com uma crate de biblioteca em um Cargo workspace. Use módulos privados por responsabilidade. Separe crates por necessidade concreta, como manter Axum fora das dependências da biblioteca.
- **Tipos.** Modele estados mutuamente exclusivos com enums. Mantenha as regras de validade junto aos dados. Exponha apenas o que um consumidor real precisa.
- **Abstrações.** Um parser puro pode ser uma função que recebe `&[u8]`. Introduza traits, genéricos ou camadas para isolar uma dependência, testar uma fronteira difícil ou compartilhar uma regra já duplicada.
- **Erros.** Use `Result` e erros tipados que preservem a causa. Dados inválidos não podem causar pânico, sucesso aparente ou alteração parcial de estado. Evite `unwrap` e `expect` em produção. Justifique exceções pela invariante que as torna seguras.
- **Concorrência.** Defina o responsável por cada tarefa, como cancelá-la e o que fazer quando a fila enche. Limite filas, prazos e tentativas. Evite manter locks durante `.await`, clonar dados por conveniência ou usar estado global mutável.
- **Dependências.** Confira primeiro o que a biblioteca padrão e o projeto já oferecem. Justifique cada adição, verifique manutenção, segurança, licença e dependências transitivas. Ative somente as features necessárias.
- **Legibilidade.** Remova das suas alterações código morto, configurações sem uso e funções que apenas repassam argumentos. Comente decisões, invariantes e particularidades do protocolo. Evite comentários que descrevem a sintaxe.
- **Escopo.** Preserve a API e as funcionalidades existentes. Evite reformatação global e refatorações alheias à tarefa. Documente o impacto e a migração de qualquer mudança incompatível indispensável.

**Exemplo de correção.** Se uma reconexão duplicar mensagens, reproduza a sequência e corrija onde o evento é aplicado duas vezes. Teste que um mesmo evento produz uma única entrega e que duas mensagens distintas com texto idêntico chegam normalmente. Um filtro por texto e horário perderia mensagens legítimas.

## Limites do projeto

- Implemente o Ferrux em **100% Rust nativo**, sem depender em produção de Node.js, JavaScript, TypeScript, Go, Python, navegador, automação de interface ou outro cliente completo de WhatsApp. A biblioteca deve funcionar sem o servidor HTTP e sem cluster.
- Respeite consentimento, privacidade, expiração, visualização única, permissões e limites de envio. Use apenas contas e destinatários autorizados em testes reais. Não contorne bloqueios, revogações ou mecanismos antiabuso.
- Proteja credenciais, chaves, QR de vinculação, códigos de pareamento e conteúdo privado, inclusive em logs, métricas, erros, `Debug`, commits e testes. Use dados sintéticos ou vetores públicos permitidos.
- Confira licença, procedência e atribuição antes de reutilizar código, esquemas, tabelas ou vetores. Na dúvida, mantenha o material fora do projeto e registre a pendência.
- Não invente formatos, endpoints, algoritmos criptográficos, resultados de testes ou benchmarks. Mantenha mocks e simuladores no ambiente de teste. Não publique APIs vazias, respostas fixas de sucesso, `todo!()` ou `unimplemented!()`.

## Escolhas técnicas e segurança contínua

- Antes de adotar uma biblioteca, consulte documentação oficial, releases estáveis e [RustSec](https://rustsec.org/). Verifique compatibilidade com o compilador, plataformas e versões transitivas. Registre data, fonte, versão e evidência. Reavalie as [candidatas testadas](docs/validacao.md) quando chegar à fase correspondente. Evite versões experimentais em produção.
- Comece com Rust estável e edição 2024. Defina a versão mínima de Rust a partir de builds verificados. Use a biblioteca padrão no primeiro decodificador sempre que suficiente. Avalie Tokio, bytes, Prost, tokio-tungstenite, rustls, secrecy, zeroize, proptest e Axum somente nas fronteiras que os exijam.
- Verifique componentes nativos e FFI em toda a árvore antes de afirmar que ela é Rust puro. O provedor TLS ensaiado usa AWS-LC via FFI. Se uma opção conflitar com o requisito de Rust nativo, documente o conflito e busque uma alternativa mantida e validada. Não improvise criptografia para contornar o problema.
- No transporte, valide certificados e nomes dos servidores. Limite bytes antes de alocar, descomprimir ou decodificar. Teste entradas truncadas, adulteradas e repetidas. Nunca desative uma verificação para obter conexão.
- Na API, aplique os controles pertinentes do [OWASP ASVS](https://asvs.owasp.org/). Autorize cada ação por sessão e cliente, inclusive após reconexão. Limite origens de clientes web, valide o destino de prévias e webhooks a cada redirecionamento e bloqueie acesso a redes internas por URLs externas.
- Registre o `Cargo.lock` do workspace. Na CI use `--locked` nos comandos Cargo compatíveis, permissões mínimas e ações externas fixadas por SHA completo. Isole credenciais de testes reais de código não confiável. Examine alterações em scripts de build e macros procedurais.

## Fase 0 — auditoria antes do código de produção

Compare código e testes nas cinco referências. Registre o SHA consultado e verifique licença e dependências. Use histórico, issues, pull requests e releases para esclarecer divergências. Confirme no código as alegações dos READMEs.

| Referência | O que verificar |
| --- | --- |
| [Whatsmeow](https://github.com/tulir/whatsmeow) | Transporte, autenticação, dispositivos, Signal, reconexão, erros, sincronização e eventos. |
| [Baileys](https://github.com/WhiskeySockets/Baileys) | Mensagens, interações, histórico, grupos, comunidades, canais e diferenças entre versões. |
| [Oxidezap](https://github.com/oxidezap/whatsapp-rust) | Principal referência nativa. Avalie protocolo binário, criptografia, sessões, armazenamento, concorrência, memória, mídia, chamadas e testes. |
| [Zapo](https://github.com/vinikjkkj/zapo) | Múltiplas sessões, alocações, eventos, criptografia, armazenamento, servidor de teste, desempenho e chamadas. |
| [WhatsApp Rust Bridge](https://github.com/WhiskeySockets/whatsapp-rust-bridge) | O repositório arquivado aponta para `packages/core` no Baileys. Verifique essa continuação e compare processamento binário, criptografia, sincronização e mídia. |

Em `docs/auditoria.md` ou documento equivalente, registre **componente, repositório e SHA, arquivo ou teste, licença, conclusão e lacunas**. Separe observações de hipóteses. Indique fontes indisponíveis e prossiga onde houver evidência suficiente.

Resuma a arquitetura mínima, as dependências, o modelo de ameaças inicial e o teste do primeiro componente. Para chamadas, identifique desde já as evidências de sinalização, áudio e vídeo em cada direção.

## Fase 1 — primeira entrega executável

Implemente o **decodificador de quadros binários de entrada** na camada identificada pela auditoria. Confirme a etapa da conexão, o formato, a ordem dos bytes e as regras de tamanho. Distinga os limites do protocolo dos limites locais de segurança.

Teste a leitura de um buffer em memória sem rede ou conta real. Registre a origem do vetor de teste independente. Um ciclo de codificação e decodificação pelo próprio Ferrux pode reproduzir o mesmo erro nos dois sentidos.

| Entrada | Resultado observável |
| --- | --- |
| Quadro válido de fonte independente | Extrai a carga útil esperada e informa ou consome a quantidade correta de bytes. |
| Cabeçalho ou corpo dividido entre leituras | Indica que faltam dados, preserva os bytes necessários e produz o mesmo quadro quando o restante chega. |
| Dois quadros concatenados | Extrai o primeiro e deixa o segundo intacto para a leitura seguinte. |
| Comprimento no limite e acima dele | Aceita o limite válido e rejeita o excesso antes de reservar memória para o corpo. |
| Entrada inválida ou fim do fluxo no meio de um quadro | Retorna erro identificável na camada responsável, sem pânico, laço infinito ou perda silenciosa. |

Entregue a crate mínima, os testes, os comandos para reproduzi-los e a verificação na CI se o provedor estiver definido. Adie login, banco e servidor HTTP. O aceite desta fase comprova apenas a leitura local de quadros.

## Roteiro de evolução

Divida cada fase em entregas testáveis. Registre restrições de versão ou permissão. Segurança, testes e documentação acompanham todas as fases.

### Fase 2 — transporte, protocolo e criptografia

- Complete o transporte WebSocket, a codificação binária, os esquemas Protobuf, a negociação de conexão e a validação de identidade, certificados e integridade conforme as evidências.
- Use implementações criptográficas consolidadas e verificadas. Integre Noise e Signal nas camadas confirmadas. Verifique chaves de identidade, prekeys assinadas, Double Ratchet, Sender Keys, criptografia ponta a ponta, rotação, aleatoriedade segura e proteção contra replay e downgrade.
- **Aceite** — valide com vetores independentes e casos adulterados. Uma falha de autenticação deve impedir o uso do conteúdo e a persistência de estado inválido.

### Fase 3 — autenticação e sessões

- Implemente vinculação por QR com renovação e expiração, código de pareamento, dispositivos vinculados, restauração após reinício, logout, remoção e revogação. Modele transições válidas e diferencie credenciais inválidas de falhas transitórias.
- Isole sessões, chaves e recursos por cliente. Persista o estado de forma atômica e criptografada. Implemente reconexão com espera exponencial, aleatoriedade e limites, cancelamento, verificação de saúde e desligamento independente.
- **Aceite** — teste reinício, desconexão e revogação com duas sessões. A sessão revogada deve parar de tentar reconectar. A outra deve continuar operando.

### Fase 4 — mensagens, eventos, mídia e sincronização

- Comece por texto individual de ponta a ponta. Cubra formatação, emojis, menções, respostas, citações, encaminhamentos, reações, edição, exclusão, enquetes, contatos, localização fixa e ao vivo, links e prévias, mensagens temporárias e de visualização única.
- Trate imagens, vídeos, áudios, voz PTT, documentos e PDFs, figurinhas estáticas e animadas e GIFs. Implemente upload e download com limites, cancelamento e verificação de integridade.
- Diferencie pendência, envio, entrega, leitura e reprodução. Trate eventos de sistema, mensagens offline, ordenação, deduplicação e reprocessamento idempotente. Se o resultado de um envio for incerto, evite reenviar às cegas.
- Implemente History Sync e App State Sync, iniciais e incrementais, para mensagens, leitura, contatos, grupos, dispositivos e configurações. Verifique versões, conflitos, integridade e retomada.
- **Aceite** — reproduza duplicação, eventos fora de ordem, falha no meio da persistência e reinício. Confira o estado final e os eventos observados pelo consumidor.

### Fase 5 — recursos sociais e comerciais

- **Grupos** — criação, listagem, participantes, administração, permissões, metadados, convites, revogação, solicitações, entrada, saída, mensagens e eventos.
- **Comunidades e canais** — grupos vinculados e de anúncios, administração, consultas, criação, publicações, inscrições, atualizações e reações quando suportadas.
- **Contatos e perfil** — mapeamento entre JID e LID, dispositivos, sincronização autorizada, foto, nome, recado, presença, digitação, gravação, privacidade, bloqueio e desbloqueio.
- **Status e interações** — publicação, audiência, atualizações, respostas, reações e exclusão de status de texto, imagem e vídeo. Cubra eventos, botões, listas, carrosséis, produtos, catálogos e mensagens comerciais quando suportados.
- **Aceite** — teste a operação autorizada e a recusa por falta de permissão. Verifique o efeito na sincronização e a ausência de vazamento entre usuários.

### Fase 6 — chamadas reais de voz e vídeo

- Trate sinalização, áudio e vídeo como capacidades obrigatórias com validações separadas. Cubra iniciar, receber, aceitar, recusar, cancelar, encerrar e identificar chamadas perdidas.
- Verifique quais transportes, codecs, mecanismos de negociação e proteções se aplicam antes de adotar WebRTC, RTP, SRTP, ICE ou equivalentes. Implemente entrada e saída de áudio PCM e de quadros de vídeo, controle de microfone, câmera e dispositivos, qualidade adaptativa, bitrate, resolução e tratamento de perdas.
- Avalie compartilhamento de tela e integração com desktop, web, SIP e atendimento conforme viabilidade comprovada.
- **Aceite** — confirme áudio bidirecional em chamadas de voz e áudio e vídeo bidirecionais em videochamadas. Registre duração, qualidade e encerramento. Se só houver sinalização, declare apenas essa capacidade.

### Fase 7 — API e integrações

- Separe a API Axum/Tokio da biblioteca. Exponha as operações suportadas em REST, WebSocket e webhooks. Mantenha OpenAPI, Swagger, CLI e SDKs alinhados. gRPC e SSE são opcionais.
- Inclua chaves de API, escopos, controle de acesso por função, JWT quando adequado, cotas, limites de taxa, idempotência, paginação, validação, versionamento, erros consistentes, IDs de requisição e auditoria. Proteja webhooks com HMAC e prevenção de replay. Limite reenvios e retenha falhas definitivas para inspeção.
- **Aceite** — teste acesso indevido entre clientes, repetição da mesma operação, assinatura inválida e destinatário indisponível. Compile e teste a biblioteca sem o servidor.

### Fase 8 — armazenamento e escala

- Preserve o modo local. Extraia traits de armazenamento conforme as operações reais. Use memória para dados efêmeros, SQLite e PostgreSQL para persistência, Redis para cache e S3 para objetos. Exija durabilidade e criptografia em repouso para credenciais.
- Separe dados por cliente e finalidade. Cubra transações, migrações, índices, retenção, TTL, exclusão, backup e restauração. Use escrita em lote e pools de conexão onde fizerem diferença.
- Para múltiplos workers, defina propriedade de sessão, leases, fencing tokens, migração, recuperação, limites por cliente, circuit breaker e desligamento ordenado. Avalie NATS JetStream, descoberta de serviços, filas e balanceamento conforme a carga exigir.
- **Aceite** — teste a restauração e a queda de um worker durante a migração. O antigo proprietário deve perder a capacidade de gravar após a transferência.

### Fase 9 — desempenho comprovado

- Faça profiling antes de otimizar. Considere zero-copy, buffers reutilizáveis, paralelismo, cache, streaming, SIMD ou mudanças de alocador apenas em gargalos medidos. Remova a complexidade que não trouxer ganho relevante.
- Compare Ferrux, Whatsmeow, Baileys, Zapo e Oxidezap sob condições equivalentes. Simule 10, 100, 1.000, 5.000, 10.000, 50.000 e 100.000 sessões conforme a infraestrutura permitir. Mantenha os testes de carga fora do serviço real.
- **Aceite** — registre versões, hardware, carga, duração, repetições e comandos. Meça CPU e RAM por sessão ociosa e ativa, alocações, crescimento de memória, conexão, autenticação, reconexão, criptografia, vazão, latências p50/p95/p99/p99,9, perdas, duplicações, banda e qualidade de mídia. Limite as conclusões aos cenários medidos.

### Fase 10 — revisão de segurança e resiliência

- Revise o modelo de ameaças, as dependências, licenças e a lista de componentes de software (SBOM). Teste entradas malformadas, exaustão de recursos, SSRF em URLs externas, vazamento de segredos, falhas de rede e banco, isolamento e condições de corrida.
- Aplique fuzzing e testes de propriedades aos parsers e testes de concorrência ao estado compartilhado. Prefira Rust seguro. Qualquer `unsafe` exige necessidade demonstrada, invariantes documentadas, revisão e testes específicos.
- **Aceite** — mantenha casos de regressão para os defeitos encontrados. Registre o que foi revisado, riscos restantes e resultados das verificações.

### Fase 11 — operação e distribuição

- Priorize Linux x86_64, ARM64 e Docker. Ofereça Docker Compose e Kubernetes conforme a necessidade. Valide saúde, prontidão e desligamento. Avalie binários estáticos e outras plataformas separadamente.
- Instrumente logs estruturados, tracing, OpenTelemetry, Prometheus e Grafana. Monitore recursos, erros, latência, filas, eventos, reconexões, sessões, workers e qualidade de chamadas, incluindo perdas, jitter e bitrate. Controle a cardinalidade e preserve a privacidade.
- **Aceite** — reproduza instalação, atualização, falha e recuperação em ambiente limpo. Execute testes prolongados e de falhas controladas antes de declarar prontidão para produção.

## Testes obrigatórios de ponta a ponta

Um retorno `Ok`, um HTTP 200 ou a confirmação local de envio não comprovam a entrega. Exercite o caminho público usado pelo consumidor e verifique o resultado no destino por um meio independente do código testado.

### Separe os dois ambientes

- **Local, em toda alteração.** Automatize os casos de sucesso, limites, erro e regressão. Integre os componentes reais do Ferrux, com banco temporário quando necessário. Simule apenas os serviços externos para reproduzir falhas. Espere por eventos com prazo máximo ou use relógio controlado. Evite esperas fixas.
- **Real, para cada fluxo afetado.** Execute a versão alterada em ambiente isolado com dispositivos, contas e destinatários de teste expressamente autorizados. Use credenciais protegidas, fora do chat e do repositório. Se faltar acesso, rode os testes locais e marque a validação real como **bloqueada**.
- **Após cada execução**, mesmo se falhar, encerre os processos do ensaio e limpe somente os dados criados por ele. Preserve sessões, contas e arquivos do usuário. Remova segredos e dados pessoais das evidências.

Quando houver o primeiro fluxo real, crie a suíte de integração `tests/e2e_real.rs` na crate responsável ou use a suíte equivalente já existente. Para evitar tráfego real durante os testes locais, marque os casos externos com `#[ignore = "requer ambiente autorizado"]` e execute-os explicitamente em uma etapa separada.

```sh
cargo test --workspace --test e2e_real -- --ignored --test-threads=1
```

Verifique os pré-requisitos antes de enviar qualquer dado. A execução explícita deve falhar claramente se faltar configuração. Nunca retorne sucesso antecipado para pular um cenário. Confira os nomes e as contagens dos testes executados. **Zero testes executados não vale como aprovação.**

### Cenários mínimos de ponta a ponta

Rode os cenários afetados em cada entrega e todos os fluxos suportados antes de liberar uma versão. Acrescente um cenário específico para cada novo fluxo.

| Fluxo | O que precisa acontecer |
| --- | --- |
| Vinculação e retomada | Vincule por QR e por código separadamente. Reinicie o processo, restaure a sessão e valide expiração, logout e revogação. |
| Mensagens em dois sentidos | A envia a B. B confirma o conteúdo e responde. A recebe a resposta. Confira remetente, destino, quantidade, conteúdo e recibos permitidos. |
| Mídia | Envie, baixe e abra no destino. Compare os bytes ou valide a transformação prevista. Teste interrupção e integridade inválida. |
| Reconexão e histórico | Interrompa a conexão durante uma operação, reinicie e reconecte. Compare os históricos e investigue perda, duplicação ou eventos indevidos. |
| Recursos sociais e privacidade | Confirme a mudança pelo participante autorizado. Verifique que uma conta sem permissão não recebe nem altera dados protegidos. |
| API, eventos e webhooks | Inicie a operação pela API e confira o destino, o evento, a assinatura, a idempotência e a recuperação após falha do receptor. |
| Isolamento e recuperação | Interrompa uma de duas sessões simultâneas. Confirme a integridade da outra. Em cluster, simule a perda de um worker e confira a transferência. |
| Voz e vídeo | Alterne quem inicia a chamada. Confirme a mídia em ambos os dispositivos, os controles, a recusa, o cancelamento e a liberação dos recursos. |

### Se algo falhar

- Reduza a falha a um caso reproduzível, crie o teste de regressão e corrija a causa. Rode novamente o caso, o fluxo completo afetado e a suíte de regressão.
- Uma falha intermitente continua aberta mesmo que a próxima tentativa passe. Não desative testes, enfraqueça asserções, silencie diagnósticos ou aumente tempos de espera para mascarar defeitos.
- Corrija as falhas introduzidas antes de avançar. Demonstre problemas preexistentes com evidência da versão anterior. Falha, omissão ou bloqueio de uma verificação obrigatória impede o aceite do fluxo.

## Verificação de cada entrega

Após alterar Rust, execute os testes específicos e verifique o workspace na raiz.

```sh
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- Teste as combinações de features e plataformas afetadas. Execute `cargo tree -d`, `cargo audit` e `cargo deny check` ao alterar dependências, na CI e antes de liberar uma versão. Inspecione avisos e dependências de teste. Registre ferramentas ausentes.
- Automatize os testes locais na CI. Em ambiente autorizado, execute também a suíte real. Condicione a liberação à aprovação de todas as verificações obrigatórias na mesma revisão do código.
- Revise o diff. Remova arquivos, abstrações e dependências sem justificativa na entrega atual. Repita as verificações afetadas após qualquer ajuste.
- Atualize a documentação afetada em português brasileiro e inglês. Inclua exemplos executáveis, comandos de teste, decisões relevantes e limitações. Evite documentos vazios ou registros duplicados.

## Resposta ao final da execução

Resuma a mudança e os comandos executados com contagens de testes aprovados, falhos e ignorados. Para cada fluxo, informe **resultado esperado, resultado observado, evidência e estado**. Use `validado localmente`, `validado de ponta a ponta em ambiente real`, `falhou` ou `bloqueado`.

Na meta completa, confronte a versão final com cada requisito das fases 0 a 11 e com os cenários de ponta a ponta. Relate falhas corrigidas, riscos pendentes e o próximo passo. Não prometa ausência de erros. Só declare o projeto pronto quando todos os requisitos obrigatórios estiverem implementados e validados.

## Comando para iniciar a meta completa no Claude Code

Na raiz do projeto, envie esta linha no [modo de metas do Claude Code](https://code.claude.com/docs/en/goal). Em caso de interrupção, a mesma meta pode ser retomada a partir das evidências em `PROGRESS.md`.

```text
/goal Execute o Ferrux completo conforme CLAUDE.md e prompt.md, das fases 0 a 11, sem parar para confirmação entre fases. Implemente, teste e corrija cada entrega. Registre as evidências em PROGRESS.md e continue as tarefas independentes se houver bloqueios. Conclua somente com todos os requisitos obrigatórios validados na versão final, incluindo testes reais de ponta a ponta em ambiente autorizado.
```
