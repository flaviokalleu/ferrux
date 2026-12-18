![Ferrux — símbolo verde-lima e linhas de transmissão animadas](assets/banner.svg)

# Ferrux · Biblioteca de WhatsApp em Rust

[English](README.en.md) · [Roteiro técnico](prompt.md) · [Avaliação de bibliotecas](docs/validacao.md) · [Identidade visual](assets/README.md)

O **Ferrux** é um projeto independente de cliente WhatsApp multidispositivo em Rust. A proposta é permitir que aplicações enviem e recebam mensagens, sincronizem conversas e gerenciem sessões sem abrir um navegador. A biblioteca poderá ser usada diretamente por programas Rust ou por meio de uma API separada.

> **Em planejamento.** Este repositório contém a especificação e os primeiros ensaios técnicos. Ainda não há uma biblioteca instalável, uma conexão validada com o WhatsApp ou uma versão para produção.

## O que vem primeiro

A primeira entrega será um decodificador de quadros binários. Ele deverá ler um quadro mesmo quando os bytes chegarem em partes, separar dois quadros consecutivos e rejeitar tamanhos inválidos antes de reservar memória. Esses testes poderão rodar sem uma conta real.

| Etapa | Como saber que funciona |
| --- | --- |
| Conexão e pareamento | Vincular por QR ou código, reiniciar o processo e recuperar apenas as sessões válidas. |
| Mensagens e sincronização | Enviar, confirmar o conteúdo no outro dispositivo e receber a resposta. Repetir após uma queda sem duplicar mensagens. |
| Grupos, canais e status | Conferir no destino o que cada participante tem permissão para ver e alterar. |
| Voz e vídeo | Confirmar mídia nas duas direções entre dispositivos autorizados. |
| API REST, WebSocket e webhooks | Seguir uma operação desde a requisição até o evento confirmado no destino. |

## Segurança e testes

Os testes locais cobrem entradas inválidas, falhas de rede, persistência e isolamento. A validação de um fluxo externo exige contas de teste autorizadas e evidência no destino. Sem esses requisitos, o fluxo fica pendente.

Os [ensaios preliminares](docs/validacao.md) comparam duas configurações Rust. Eles identificaram dependências duplicadas no suporte a WebSocket e uma limitação do provedor TLS para quem precisa de uma árvore inteiramente em Rust.

## Como participar

Consulte a [especificação de implementação](prompt.md) e os [critérios de revisão](CLAUDE.md). Para relatar uma incompatibilidade, inclua a versão, o resultado esperado, o observado e um exemplo mínimo com dados sintéticos. Preserve credenciais, códigos de vinculação e conversas privadas.

O Ferrux é um projeto não oficial, sem vínculo com o WhatsApp ou a Meta.
