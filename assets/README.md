# Identidade visual do Ferrux

![Capa do Ferrux em grafite, verde-lima e violeta](cover-3d.png)

O **F** é formado por duas peças separadas. A barra superior e o corte da haste seguem a mesma diagonal das linhas de transmissão do banner. O nome tem desenho vetorial próprio e pode ser usado sem instalar fontes.

## Arquivos da marca

| Uso | Arquivo |
| --- | --- |
| README | [Banner animado em SVG](banner.svg) |
| Fundo escuro | [Assinatura horizontal clara](logo-on-dark.svg) |
| Fundo claro | [Assinatura horizontal escura](logo-on-light.svg) |
| Símbolo isolado | [F em verde-lima com fundo transparente](mark.svg) |
| Aplicativo, avatar e favicon | [Ícone SVG](icon.svg) e [PNG de 512 × 512](icon.png) |
| Prévia social do GitHub | [Capa de 1280 × 640](social.png) |
| Divulgação | [Arte tridimensional de 1774 × 887](cover-3d.png) |

Use o símbolo isolado a partir de 24 px e a assinatura horizontal a partir de 140 px. Reserve em volta pelo menos um quarto da altura do símbolo. Preserve as proporções e o espaço entre as peças.

## Cores e tipografia

| Cor | Hex | Aplicação |
| --- | --- | --- |
| Azul-noite | `#0B101A` | Fundo principal e texto em superfície clara |
| Verde-lima | `#C3FA42` | Símbolo, destaque e botões com texto escuro |
| Branco-gelo | `#F5F8FC` | Texto principal em fundo escuro |
| Violeta | `#A395FF` | Linhas, foco e indicação de movimento em fundo escuro |

Use `system-ui, sans-serif` em textos e `ui-monospace, monospace` para dados técnicos. Em superfícies claras, prefira o logotipo escuro. Evite texto branco sobre verde-lima.

O banner usa animação CSS por até 4,5 segundos. A composição permanece legível como imagem estática e respeita a preferência de [movimento reduzido](https://www.w3.org/WAI/WCAG22/Techniques/css/C39).

## Descoberta no GitHub

- **Descrição sugerida** — Biblioteca não oficial de WhatsApp em Rust para mensageria multidispositivo, sincronização e gestão de sessões. Em desenvolvimento.
- **Tópicos sugeridos** — `rust`, `whatsapp`, `whatsapp-client`, `multi-device`, `messaging`, `websocket`, `protobuf`.
- **Prévia social** — Use [social.png](social.png) nas [configurações do repositório](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/customizing-your-repositorys-social-media-preview). Os [tópicos](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/classifying-your-repository-with-topics) e a prévia precisam ser configurados no GitHub.
- **Publicação futura** — Ao preparar uma crate, preencha os [metadados do Cargo](https://doc.rust-lang.org/cargo/reference/manifest.html) com descrição, repositório, README e palavras-chave coerentes com as funcionalidades disponíveis.

<details>
<summary>Como foi criada a capa 3D</summary>

O gerador de imagens integrado usou a [composição vetorial exportada](social.png) como referência e recebeu o seguinte pedido.

> Crie uma capa de divulgação horizontal premium 2:1 a partir desta composição do Ferrux. Preserve rigorosamente as posições, as margens, a tipografia geométrica branca “FERRUX”, o subtítulo exato “WhatsApp Engine in Rust” e a silhueta do símbolo F em duas peças verde-lima. Transforme somente o símbolo da direita em duas peças tridimensionais de alumínio anodizado verde-lima, quase de frente, com bordas chanfradas, microtextura e sombras realistas. Faça parecer que o símbolo flutua logo acima de uma superfície de grafite azul muito escuro. Acrescente atrás dele sulcos diagonais finos e um reflexo violeta discreto nas bordas escuras, como fotografia de produto em estúdio. Preserve o espaço negativo e a leitura impecável à esquerda. Sem outras palavras, números, ícones, marcas d’água ou moldura.

</details>
