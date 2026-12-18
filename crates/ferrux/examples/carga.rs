//! Carga local (fase 9): N sessões no mesmo processo, sem rede. Mede a
//! memória por sessão ociosa e a vazão com cada sessão decifrando mensagens.
//!
//! `cargo run --release -p ferrux --example carga -- 10 100 1000 10000`
//!
//! O estado fica em memória e sem cifragem (`MemoryStore`), para medir CPU e
//! RAM da sessão sem o `fsync` do armazenamento em disco. Um núcleo: o
//! runtime é `current_thread`. Só Linux (lê `/proc/self`).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ferrux::client::{ClientEvent, ConnectionError, KEEPALIVE_INTERVAL, NodeStream, run_session};
use ferrux::device::{Device, DeviceState, Event};
use ferrux::message::{MessageContent, TextContext};
use ferrux::store::{StateStore, StoreError};
use ferrux::{AttrValue, Content, Jid, KeyPair, Node};
use futures_util::future::join_all;
use zeroize::Zeroizing;

/// Mensagens decifradas por sessão na fase ativa.
const MESSAGES_PER_SESSION: usize = 4;

#[derive(Default)]
struct MemoryStore(RefCell<Option<Vec<u8>>>);

impl StateStore for MemoryStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        Ok(self.0.borrow().clone().map(Zeroizing::new))
    }

    fn save(&self, plaintext: &[u8]) -> Result<(), StoreError> {
        *self.0.borrow_mut() = Some(plaintext.to_vec());
        Ok(())
    }
}

/// Entrega a fila e depois espera para sempre; conta os recibos enviados.
#[derive(Default)]
struct Queue {
    incoming: VecDeque<Node>,
    sent: usize,
}

impl NodeStream for Queue {
    /// Responde ao keepalive como o servidor; sem isso, sessões com a fase
    /// ativa acima de 40 s terminariam por `KeepaliveTimeout`.
    async fn send_node(&mut self, node: &Node) -> Result<(), ConnectionError> {
        if node.attr("xmlns") == Some(&AttrValue::Text("w:p".into())) {
            self.incoming.push_back(Node {
                tag: "iq".into(),
                attrs: vec![
                    (
                        "id".into(),
                        node.attr("id")
                            .cloned()
                            .unwrap_or(AttrValue::Text(String::new())),
                    ),
                    ("type".into(), AttrValue::Text("result".into())),
                ],
                content: Content::None,
            });
        } else if node.tag == "receipt" {
            self.sent += 1;
        }
        Ok(())
    }

    async fn recv_node(&mut self) -> Result<Node, ConnectionError> {
        match self.incoming.pop_front() {
            Some(node) => Ok(node),
            None => std::future::pending().await,
        }
    }
}

fn status_kib(field: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| {
            l.strip_prefix(field)?
                .trim()
                .strip_suffix("kB")?
                .trim()
                .parse()
                .ok()
        })
        .unwrap()
}

/// Tempo de CPU do processo (usuário + sistema).
fn cpu() -> Duration {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<&str> = stat
        .rsplit(')')
        .next()
        .unwrap()
        .split_whitespace()
        .collect();
    let ticks: u64 = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
    // `getconf CLK_TCK` é 100 no Linux x86_64 e ARM64.
    Duration::from_millis(ticks * 10)
}

fn device(seed: u32) -> Device<MemoryStore> {
    Device::open(MemoryStore::default(), || {
        DeviceState::new(seed, KeyPair::generate(), KeyPair::generate(), &[0; 64])
    })
    .unwrap()
}

fn address(i: usize) -> String {
    format!("55119{i:08}@s.whatsapp.net")
}

/// Roda todas as sessões até `done` ficar verdadeiro (checado a cada 10 ms
/// por uma tarefa só); a parada chega às sessões por um `watch`.
async fn run_all(
    devices: &mut [Device<MemoryStore>],
    queues: &mut [Queue],
    received: &Rc<Cell<usize>>,
    done: impl Fn() -> bool,
) {
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let sessions = devices
        .iter_mut()
        .zip(queues.iter_mut())
        .map(|(device, queue)| {
            let received = received.clone();
            let mut stopped = stopped.clone();
            async move {
                let mut on_event = |event: ClientEvent| {
                    if matches!(event, ClientEvent::Device(Event::Message { .. })) {
                        received.set(received.get() + 1);
                    }
                };
                let shutdown = async move {
                    let _ = stopped.wait_for(|stop| *stop).await;
                };
                run_session(queue, device, KEEPALIVE_INTERVAL, &mut on_event, shutdown)
                    .await
                    .unwrap();
            }
        });
    let watcher = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let _ = stop.send(true);
    };
    tokio::join!(join_all(sessions), watcher);
}

fn scenario(n: usize) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let rss_start = status_kib("VmRSS:");

    let mut devices: Vec<_> = (0..n).map(|i| device(i as u32 + 1)).collect();
    let rss_devices = status_kib("VmRSS:");

    // Ociosas: todas as sessões no laço, sem tráfego, por 1 s.
    let received = Rc::new(Cell::new(0));
    let mut idle: Vec<Queue> = (0..n).map(|_| Queue::default()).collect();
    let rss_idle = Rc::new(Cell::new(0));
    let started = Instant::now();
    runtime.block_on(run_all(&mut devices, &mut idle, &received, || {
        if started.elapsed() < Duration::from_secs(1) {
            return false;
        }
        rss_idle.set(status_kib("VmRSS:"));
        true
    }));

    // Ativas: um remetente cifra M mensagens para cada sessão.
    // Padrão: um remetente por sessão. Com FERRUX_CARGA_REMETENTE_UNICO=1, um só
    // remetente guarda as N sessões (mostra o custo do estado gravado inteiro).
    let single_sender = std::env::var_os("FERRUX_CARGA_REMETENTE_UNICO").is_some();
    let mut sender = device(u32::MAX);
    let from = Jid::Pair {
        user: Some("5511900000000".into()),
        server: "s.whatsapp.net".into(),
    };
    let mut queues: Vec<Queue> = Vec::with_capacity(n);
    let prepare = Instant::now();
    for (i, target) in devices.iter().enumerate() {
        let bundle = target.state().bundle(None);
        if !single_sender {
            sender = device(u32::MAX);
        }
        let mut queue = Queue::default();
        for m in 0..MESSAGES_PER_SESSION {
            let content = MessageContent::Text {
                text: format!("mensagem {m}"),
                context: TextContext::default(),
            };
            let (_, enc) = sender
                .encrypt_for(&address(i), Some(&bundle), &content)
                .unwrap();
            queue.incoming.push_back(Node {
                tag: "message".into(),
                attrs: vec![
                    ("from".into(), AttrValue::Jid(from.clone())),
                    ("id".into(), AttrValue::Text(format!("C{i}M{m}"))),
                    ("type".into(), AttrValue::Text("text".into())),
                ],
                content: Content::Nodes(vec![enc]),
            });
        }
        queues.push(queue);
    }
    drop(sender);
    let prepare = prepare.elapsed();
    let total = n * MESSAGES_PER_SESSION;
    received.set(0);
    let cpu_start = cpu();
    let started = Instant::now();
    runtime.block_on(run_all(&mut devices, &mut queues, &received, || {
        received.get() >= total
    }));
    let elapsed = started.elapsed();
    let cpu_used = cpu() - cpu_start;
    let receipts: usize = queues.iter().map(|q| q.sent).sum();
    assert_eq!(received.get(), total, "todas decifradas");
    assert_eq!(receipts, total, "um recibo por mensagem");
    drop(queues);
    let rss_active = status_kib("VmRSS:");
    let cpu_per_msg = if cpu_used >= Duration::from_millis(100) {
        format!(
            "{:>7.1} µs/msg",
            cpu_used.as_secs_f64() * 1e6 / total as f64
        )
    } else {
        "      — (< 100 ms)".to_owned()
    };

    let per = |kib: u64| kib as f64 / n as f64;
    println!(
        "{n:>7} sessões | estado {:>6.1} KiB/sessão | ociosa no laço {:>6.1} KiB/sessão | com sessão Signal {:>6.1} KiB/sessão | {total:>7} msgs em {:>7.2} s | {:>9.0} msgs/s | CPU {cpu_per_msg} | RSS máx {:>7} MiB",
        per(rss_devices.saturating_sub(rss_start)),
        per(rss_idle.get().saturating_sub(rss_start)),
        per(rss_active.saturating_sub(rss_start)),
        elapsed.as_secs_f64(),
        total as f64 / elapsed.as_secs_f64(),
        status_kib("VmHWM:") / 1024,
    );
    println!(
        "{n:>7} sessões | preparo ({}) {total} msgs em {:.2} s ({:.0} µs/msg)",
        if single_sender {
            "remetente único"
        } else {
            "um remetente por sessão"
        },
        prepare.as_secs_f64(),
        prepare.as_secs_f64() * 1e6 / total as f64
    );
}

fn main() {
    let sizes: Vec<usize> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("número de sessões"))
        .collect();
    let sizes = if sizes.is_empty() {
        vec![10, 100, 1000]
    } else {
        sizes
    };
    if std::env::var_os("FERRUX_CARGA_FILHO").is_none() {
        println!(
            "ferrux {} | {} | {} | {} mensagens 1:1 por sessão",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::ARCH,
            std::fs::read_to_string("/proc/cpuinfo")
                .ok()
                .and_then(|c| c.lines().find_map(|l| l
                    .strip_prefix("model name")
                    .map(|m| m.trim_start_matches([' ', '\t', ':']).to_owned())))
                .unwrap_or_default(),
            MESSAGES_PER_SESSION
        );
    }
    // Um processo por tamanho: o alocador não reaproveita a memória de outro cenário.
    if let [n] = sizes[..] {
        scenario(n);
        return;
    }
    for n in sizes {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg(n.to_string())
            .env("FERRUX_CARGA_FILHO", "1")
            .status()
            .unwrap();
        assert!(status.success(), "cenário {n} falhou");
    }
}
