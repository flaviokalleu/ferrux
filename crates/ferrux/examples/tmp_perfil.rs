use ferrux::KeyPair;
use ferrux::device::{Device, DeviceState};
use ferrux::message::{MessageContent, TextContext};
use ferrux::store::{StateStore, StoreError};
use std::time::Instant;
use zeroize::Zeroizing;
struct Null;
impl StateStore for Null {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        Ok(None)
    }
    fn save(&self, _: &[u8]) -> Result<(), StoreError> {
        Ok(())
    }
}
fn main() {
    let mut sender = Device::open(Null, || {
        DeviceState::new(1, KeyPair::generate(), KeyPair::generate(), &[0; 64])
    })
    .unwrap();
    let content = MessageContent::Text {
        text: "x".into(),
        context: TextContext::default(),
    };
    for i in 0..4000 {
        let target = DeviceState::new(2, KeyPair::generate(), KeyPair::generate(), &[0; 64]);
        sender
            .encrypt_for(
                &format!("{i}@s.whatsapp.net"),
                Some(&target.bundle(None)),
                &content,
            )
            .unwrap();
    }
    let state = sender.state().clone();
    let n = 50;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(state.clone());
    }
    let c = t.elapsed() / n;
    let t = Instant::now();
    let mut len = 0;
    for _ in 0..n {
        len = std::hint::black_box(state.to_bytes()).len();
    }
    let b = t.elapsed() / n;
    let t = Instant::now();
    for _ in 0..n {
        sender
            .encrypt_for("0@s.whatsapp.net", None, &content)
            .unwrap();
    }
    let e = t.elapsed() / n;
    println!(
        "4000 sessões: clone {c:?}, to_bytes {b:?} ({} KiB), encrypt_for total {e:?}",
        len / 1024
    );
}
