//! Propriedade de sessão entre workers: leases com prazo e fencing tokens.
//!
//! Cada concessão nova de uma sessão recebe um token maior que todos os
//! anteriores. O [`FencedStore`] só grava se o seu token ainda for o do lease
//! vigente; a conferência e a gravação acontecem sob a mesma trava, então um
//! worker antigo (pausado, partido da rede ou em migração interrompida) não
//! sobrescreve o estado do novo dono.
//!
//! shortcut: a tabela vive na memória de um processo (workers como tarefas ou
//! threads); para workers em máquinas diferentes ela precisa ir para um banco
//! compartilhado (PostgreSQL, fase 8), com a mesma semântica. A trava única
//! também serializa as gravações de todas as sessões (fsync de ~9 ms cada).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::store::{StateStore, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseError {
    /// Outro worker tem um lease válido até `remaining` passar.
    Held { owner: String, remaining: Duration },
}

impl std::fmt::Display for LeaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Held { owner, remaining } => {
                write!(f, "sessão com {owner} por mais {remaining:?}")
            }
        }
    }
}

impl std::error::Error for LeaseError {}

#[derive(Debug)]
struct Lease {
    owner: String,
    token: u64,
    expires_at: Instant,
}

#[derive(Debug, Default)]
struct Table {
    leases: HashMap<String, Lease>,
    /// Último token emitido por sessão; nunca diminui, mesmo após liberar.
    last_token: HashMap<String, u64>,
}

/// Tabela de leases compartilhada pelos workers.
#[derive(Debug, Clone, Default)]
pub struct LeaseTable(Arc<Mutex<Table>>);

impl LeaseTable {
    fn lock(&self) -> MutexGuard<'_, Table> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Concede ou renova o lease. O mesmo dono com lease válido mantém o
    /// token; uma concessão nova recebe token maior.
    pub fn acquire(&self, session: &str, owner: &str, ttl: Duration) -> Result<u64, LeaseError> {
        let now = Instant::now();
        let mut table = self.lock();
        if let Some(lease) = table.leases.get_mut(session)
            && lease.expires_at > now
        {
            if lease.owner != owner {
                return Err(LeaseError::Held {
                    owner: lease.owner.clone(),
                    remaining: lease.expires_at - now,
                });
            }
            lease.expires_at = now + ttl;
            return Ok(lease.token);
        }
        let token = table.last_token.get(session).copied().unwrap_or(0) + 1;
        table.last_token.insert(session.to_owned(), token);
        table.leases.insert(
            session.to_owned(),
            Lease {
                owner: owner.to_owned(),
                token,
                expires_at: now + ttl,
            },
        );
        Ok(token)
    }

    /// Libera o lease se `token` ainda for o vigente (migração ordenada).
    pub fn release(&self, session: &str, token: u64) -> bool {
        let mut table = self.lock();
        if table.leases.get(session).is_some_and(|l| l.token == token) {
            table.leases.remove(session);
            return true;
        }
        false
    }

    fn is_current(table: &Table, session: &str, token: u64) -> bool {
        table
            .leases
            .get(session)
            .is_some_and(|l| l.token == token && l.expires_at > Instant::now())
    }
}

/// Armazenamento que só grava enquanto o lease do worker for o vigente.
#[derive(Debug)]
pub struct FencedStore<S> {
    inner: S,
    table: LeaseTable,
    session: String,
    token: u64,
}

impl<S: StateStore> FencedStore<S> {
    pub fn new(inner: S, table: LeaseTable, session: impl Into<String>, token: u64) -> Self {
        Self {
            inner,
            table,
            session: session.into(),
            token,
        }
    }

    pub fn token(&self) -> u64 {
        self.token
    }
}

impl<S: StateStore> StateStore for FencedStore<S> {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let table = self.table.lock();
        if !LeaseTable::is_current(&table, &self.session, self.token) {
            return Err(StoreError::Fenced);
        }
        self.inner.load()
    }

    fn save(&self, plaintext: &[u8]) -> Result<(), StoreError> {
        let table = self.table.lock();
        if !LeaseTable::is_current(&table, &self.session, self.token) {
            return Err(StoreError::Fenced);
        }
        self.inner.save(plaintext)
    }
}
