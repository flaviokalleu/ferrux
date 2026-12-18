# Ferrux

Biblioteca não oficial do WhatsApp em Rust nativo. Responda em português brasileiro.
O escopo, as fases e os critérios de aceite estão em `prompt.md`. Consulte as seções
pertinentes à tarefa. Ao receber “inicie o Ferrux” ou “continue o Ferrux”, siga
“Como executar” nesse arquivo e confira o estado real do projeto antes de editar.

Na meta completa, percorra as fases 0 a 11 de `prompt.md` sem aguardar nova instrução entre elas.
Use `PROGRESS.md` para registrar evidência e retomar o trabalho. Se houver bloqueio externo,
continue as tarefas independentes e indique com precisão o que ficou pendente.

## Regras para cada alteração

- Entregue um comportamento observável por vez. Preserve o trabalho do usuário e a API pública fora do escopo.
- Prefira uma função ou módulo com tipos concretos. Extraia uma trait, crate ou camada quando resolver um problema que já existe. Não crie estruturas vazias para fases futuras.
- Mantenha a biblioteca utilizável sem servidor HTTP, cluster, navegador ou outra biblioteca completa de WhatsApp.
- Antes de incluir dependências, revalide versões, avisos do RustSec, licenças e uso de FFI. Consulte `docs/validacao.md` para os resultados preliminares.
- Reproduza o defeito, corrija a causa e mantenha um teste de regressão. Não esconda falhas com valores padrão, esperas fixas, tentativas ilimitadas ou verificações desativadas.
- Use erros tipados para falhas recuperáveis. Dados externos inválidos não podem causar pânico, alocação sem limite ou alteração parcial de estado.
- Confirme o formato de cada mensagem nas referências. Restrinja simulações aos testes locais.
- Proteja chaves, sessões e conteúdo privado, inclusive em logs, erros, `Debug` e dados de teste. Use apenas contas autorizadas e respeite os controles da plataforma.

## Antes de concluir

Revise o diff e retire o que não contribui para o comportamento pedido, sua segurança ou seus testes.
Ao alterar Rust, rode os testes específicos e verifique o workspace na raiz.

```sh
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Siga as verificações de segurança e de features de `prompt.md` quando aplicáveis.

## Testes de ponta a ponta

- Siga “Testes obrigatórios de ponta a ponta” em `prompt.md`. Execute a suíte real separadamente para os fluxos afetados e confira o efeito no destino. Um teste local não comprova interoperabilidade.
- Se falhar, reproduza, corrija a causa e rode novamente o caso, o fluxo inteiro e a regressão. Uma falha intermitente continua aberta até ser explicada e corrigida.
- Se faltar acesso, conta ou dispositivo autorizado, registre o teste como bloqueado. Não declare o fluxo concluído com falhas, testes omitidos ou cenários obrigatórios sem validação.
- Informe comandos, contagens e resultados observados, sem dados sensíveis.
