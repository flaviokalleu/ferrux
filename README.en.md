![Ferrux — lime symbol with animated signal paths](assets/banner.svg)

# Ferrux · WhatsApp client library for Rust

[Português brasileiro](README.md) · [Technical plan in Portuguese](prompt.md) · [Dependency evaluation](docs/validacao.md) · [Brand assets](assets/README.md)

**Ferrux** is an independent project to build a multi-device WhatsApp client in Rust. The goal is to send and receive messages, sync conversations and manage sessions without a browser. Rust applications will be able to use the library directly, independently of the planned HTTP API.

> **Planning stage.** This repository contains the specification and preliminary technical findings. There is no installable client, verified WhatsApp connection or production release yet.

## First milestone

The first component will decode binary frames. It must handle fragmented reads, separate consecutive frames and reject invalid sizes before allocating memory. These checks can run offline.

| Milestone | Evidence required |
| --- | --- |
| Connection and pairing | Pair by QR or code, restart the process and restore only valid sessions. |
| Messaging and sync | Verify the content on a second device, receive a reply and reconnect without duplicating messages. |
| Groups, channels and status | Confirm each participant can only see and change what their permissions allow. |
| Voice and video | Verify media in both directions between authorized devices. |
| REST, WebSocket and webhooks | Trace a request through delivery and confirm the resulting event. |

## Security and testing

Local tests will cover malformed input, network failures, persistence and isolation. Real-world interoperability requires authorized test accounts and independent confirmation at the receiving end.

[Preliminary tests](docs/validacao.md) compared two Rust dependency configurations. They identified duplicate WebSocket dependencies and a TLS provider that relies on native code outside Rust.

## Contributing

Read the [implementation plan](prompt.md) and [review criteria](CLAUDE.md). Include the version, expected and actual behavior, and a minimal example with synthetic data in compatibility reports. Keep credentials, pairing codes and private conversations out of reports.

Ferrux is an unofficial project with no affiliation with WhatsApp or Meta.
