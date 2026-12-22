# Desempenho do Ferrux

Medições só de CPU e disco local, sem rede e sem o servidor do WhatsApp. Não há comparação com whatsmeow, Baileys, Zapo ou Oxidezap, nem simulação de 10 a 100.000 sessões: veja "Pendente".

## Ambiente

- CPU: Intel Core i7-10750H, 2,60 GHz, 12 threads; tem AES-NI e AVX2, **não tem SHA-NI**.
- RAM: 14 GiB. Disco: NVMe (ext4). Kernel Linux 7.0.0-48. `rustc 1.100.1`, perfil `release`.
- Comando: `cargo run --release -p ferrux --example medicao` (arquivo `crates/ferrux/examples/medicao.rs`).
- Uma thread; aquecimento de 200 iterações; os arquivos ficam em `target/medicao`, em disco real (o `/tmp` desta máquina é tmpfs e escondia o custo do fsync).
- Execução de 2026-12-17:

```text
nó binário: codificar              n=100000  p50=  523.0ns  p95=  550.0ns  p99=  744.0ns  p99.9=    3.4µs     1898777 op/s
nó binário: decodificar            n=100000  p50=  457.0ns  p95=  492.0ns  p99=  744.0ns  p99.9=  933.0ns     2138971 op/s
X25519: gerar par                  n= 20000  p50=   15.5µs  p95=   16.5µs  p99=   25.5µs  p99.9=   38.6µs       63240 op/s
Signal: cifrar e gravar estado     n=  2000  p50=    9.0ms  p95=   10.9ms  p99=   17.2ms  p99.9=   23.4ms         107 op/s
estado do dispositivo: serializar  n= 20000  p50=  819.0ns  p95=  858.0ns  p99=    1.2µs  p99.9=    2.3µs     1193547 op/s
estado do dispositivo: ler         n= 20000  p50=   43.2µs  p95=   64.3µs  p99=   88.0µs  p99.9=  119.7µs       22017 op/s
estado cifrado: gravar (fsync)     n=   300  p50=    9.5ms  p95=   12.8ms  p99=   13.9ms  p99.9=   17.7ms         101 op/s
estado cifrado: ler                n=  5000  p50=    2.4µs  p95=    2.4µs  p99=    2.4µs  p99.9=    4.8µs      415973 op/s
referência: SHA-256 de 1 MiB       n=   300  p50=    4.0ms  p95=    5.8ms  p99=    6.7ms  p99.9=    7.4ms         237 op/s
mídia 1 MiB: cifrar                n=   300  p50=   12.1ms  p95=   13.6ms  p99=   17.5ms  p99.9=   19.2ms          81 op/s
mídia 1 MiB: decifrar e conferir   n=   300  p50=   12.9ms  p95=   22.5ms  p99=   24.4ms  p99.9=   24.6ms          71 op/s
nó binário: iq mínimo              n=100000  p50=  160.0ns  p95=  185.0ns  p99=  192.0ns  p99.9=  238.0ns     6119530 op/s
```

## Leitura

- **Mensagem 1:1:** cifrar e gravar leva cerca de 9 ms, e quase todo o tempo é a gravação durável (fsync do arquivo e do diretório, cerca de 9,5 ms). Numa execução anterior em tmpfs, a mesma operação levou 24 µs. Isso limita o ritmo de cada dispositivo a cerca de 100 mensagens por segundo, em série.
  - Gravação em lote (group commit) é o caminho se esse limite importar.
  - Não foi feita: troca durabilidade por vazão e ainda não há carga real que exija isso.
- **Mídia:** cerca de 12 ms por MiB. O formato exige três passadas de SHA-256: o arquivo original, o arquivo cifrado e o HMAC. Cada passada leva cerca de 4 ms nesta CPU sem SHA-NI, o que explica cerca de 11,7 dos 12 ms. A cifra AES-CBC é a menor parte.
- **Leitura do estado:** cerca de 43 µs, contra 0,8 µs para serializar. A diferença vem de recalcular as chaves públicas X25519 na leitura. Só acontece ao abrir o dispositivo, então não foi otimizada.
- **Nó binário:** abaixo de 1 µs por stanza típica. Não é gargalo.

Nada foi otimizado: nenhuma medição mostrou um gargalo que o código possa remover sem mudar a durabilidade ou o formato.

## Carga com muitas sessões

Simulador local, sem rede: `cargo run --release -p ferrux --example carga -- 10 100 1000 5000 10000 50000 100000`. Cada tamanho roda num processo próprio, para o alocador não reaproveitar memória de outro cenário. O laço é o `run_session` real, sobre canais em memória. O estado fica num `StateStore` em memória e sem cifragem, para medir a sessão sem o `fsync` (veja acima).

- **Fase ociosa:** as N sessões ficam 1 s no laço, sem tráfego.
- **Fase ativa:** cada sessão recebe 4 mensagens 1:1 `pkmsg`/`msg`, decifra, grava e responde com o recibo. O simulador confere que todas foram decifradas e que saiu um recibo por mensagem.
- **Ambiente:** um núcleo (runtime `current_thread`), Intel Core i7-10750H, Linux x86_64, ferrux 0.1.0.

| Sessões | Estado (KiB/sessão) | Ociosa no laço (KiB/sessão) | Com sessão Signal (KiB/sessão) | Mensagens | Vazão (msgs/s) | CPU (µs/msg) | RSS máx |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 10 | 26,8 | 30,4 | 38,8 | 40 | 13.983 | — | 3 MiB |
| 100 | 3,2 | 6,9 | 12,0 | 400 | 14.678 | — | 4 MiB |
| 1.000 | 1,1 | 4,7 | 9,3 | 4.000 | 13.564 | 75,0 | 12 MiB |
| 5.000 | 0,9 | 4,5 | 9,2 | 20.000 | 14.184 | 71,0 | 47 MiB |
| 10.000 | 0,9 | 4,5 | 9,2 | 40.000 | 13.231 | 75,5 | 92 MiB |
<!-- CARGA_GRANDE -->

Leitura:
- Com 10 e 100 sessões, o custo fixo do processo domina a média por sessão. A partir de 1.000, os valores estabilizam: cerca de 4,5 KiB por sessão ociosa no laço e cerca de 9,2 KiB depois de abrir uma sessão Signal.
- A CPU por mensagem decifrada e gravada fica em 71 a 76 µs, e a vazão em cerca de 13 a 14 mil mensagens por segundo, num núcleo. Ela não cai com o número de sessões.
- Abaixo de 100 ms de CPU, a resolução do relógio (10 ms) não permite a medida, marcada com —.

### Gargalo encontrado: o estado é copiado e gravado inteiro a cada operação

Com um remetente só guardando as N sessões (`FERRUX_CARGA_REMETENTE_UNICO=1`), o custo por mensagem cresce com N:

| Sessões guardadas pelo remetente | Mensagens cifradas | Tempo | Por mensagem |
|---:|---:|---:|---:|
| 1.000 | 4.000 | 2,68 s | 670 µs |
| 2.000 | 8.000 | 10,52 s | 1.315 µs |
| 4.000 | 16.000 | 49,19 s | 3.075 µs |

Com um remetente por destinatário, o mesmo preparo custa de 78 a 85 µs por mensagem em qualquer N.

A causa é o `Device`: cada operação faz `self.state.clone()` e grava `to_bytes()` do estado inteiro. Isso garante que nenhuma falha deixe o estado pela metade, mas o custo cresce com o número de sessões, identidades e Sender Keys da conta. Com o `EncryptedStore`, somam-se o AES-GCM do arquivo todo e o `fsync`. Uma conta com milhares de contatos ativos sente isso.

A correção é gravar por entrada, em lote transacional: diário com compactação, ou SQLite. Ela muda a trait `StateStore` e está registrada como pendência da fase 8.

## Pendente

- Comparação com whatsmeow, Baileys, Zapo e Oxidezap sob a mesma carga.
- Sessões simultâneas medidas localmente (acima). Faltam latências de ponta a ponta, banda e reconexão sob carga, com várias threads, e a parte real, que exige contas autorizadas.
- Gravação por entrada no `StateStore`, para tirar o custo proporcional ao tamanho do estado (gargalo acima).
- Alocações e crescimento de memória (heaptrack ou dhat).
