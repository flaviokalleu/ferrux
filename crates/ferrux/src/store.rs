//! Arquivo de estado cifrado com AES-256-GCM e gravado de forma atômica
//! (arquivo temporário, `fsync`, `rename`, `fsync` do diretório). Uma
//! gravação interrompida deixa o arquivo anterior intacto.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Nonce, Payload};
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"FRXS";
const FORMAT_VERSION: u8 = 1;
const HEADER_LEN: usize = MAGIC.len() + 1;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
/// Teto de leitura para não alocar sem limite com um arquivo estranho.
pub const MAX_STORE_LEN: u64 = 256 * 1024 * 1024;

/// Falhas do armazenamento.
#[derive(Debug)]
#[non_exhaustive]
pub enum StoreError {
    Io(io::Error),
    /// Cabeçalho ausente ou versão desconhecida.
    InvalidFormat,
    /// Chave errada ou arquivo adulterado: nada é devolvido.
    Authentication,
    /// Arquivo maior que [`MAX_STORE_LEN`].
    TooLarge {
        len: u64,
    },
    /// O gerador aleatório do sistema falhou.
    Random,
    /// O lease desta sessão passou para outro worker ou expirou: gravar
    /// sobrescreveria o estado do novo dono.
    Fenced,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "erro de E/S no estado: {err}"),
            Self::InvalidFormat => f.write_str("arquivo de estado em formato desconhecido"),
            Self::Authentication => f.write_str("chave errada ou arquivo de estado adulterado"),
            Self::TooLarge { len } => write!(f, "arquivo de estado grande demais ({len} bytes)"),
            Self::Random => f.write_str("falha do gerador aleatório"),
            Self::Fenced => f.write_str("este worker não é mais o dono da sessão"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// Operações de armazenamento que o [`crate::device::Device`] usa: ler e
/// substituir o estado inteiro de forma atômica.
pub trait StateStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError>;
    fn save(&self, plaintext: &[u8]) -> Result<(), StoreError>;
}

impl StateStore for EncryptedStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        EncryptedStore::load(self)
    }

    fn save(&self, plaintext: &[u8]) -> Result<(), StoreError> {
        EncryptedStore::save(self, plaintext)
    }
}

/// Um arquivo de estado por cliente, cifrado com a chave do chamador.
pub struct EncryptedStore {
    path: PathBuf,
    cipher: Aes256Gcm,
}

impl fmt::Debug for EncryptedStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptedStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl EncryptedStore {
    pub fn new(path: impl Into<PathBuf>, key: &[u8; 32]) -> Self {
        Self {
            path: path.into(),
            cipher: Aes256Gcm::new(key.into()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Lê e decifra. `None` se o arquivo ainda não existe.
    pub fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let len = file.metadata()?.len();
        if len > MAX_STORE_LEN {
            return Err(StoreError::TooLarge { len });
        }
        let mut data = Vec::with_capacity(len as usize);
        file.take(MAX_STORE_LEN + 1).read_to_end(&mut data)?;
        if data.len() < HEADER_LEN + NONCE_LEN + TAG_LEN || &data[..MAGIC.len()] != MAGIC {
            return Err(StoreError::InvalidFormat);
        }
        if data[MAGIC.len()] != FORMAT_VERSION {
            return Err(StoreError::InvalidFormat);
        }
        let (header, rest) = data.split_at(HEADER_LEN);
        let (nonce, ciphertext) = rest.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| StoreError::InvalidFormat)?;
        let nonce = Nonce::<Aes256Gcm>::from(nonce);
        let plaintext = self
            .cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext,
                    aad: header,
                },
            )
            .map_err(|_| StoreError::Authentication)?;
        Ok(Some(Zeroizing::new(plaintext)))
    }

    /// Cifra com um nonce novo e substitui o arquivo de forma atômica.
    pub fn save(&self, plaintext: &[u8]) -> Result<(), StoreError> {
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| StoreError::Random)?;
        let mut header = MAGIC.to_vec();
        header.push(FORMAT_VERSION);
        let ciphertext = self
            .cipher
            .encrypt(
                &Nonce::<Aes256Gcm>::from(nonce),
                Payload {
                    msg: plaintext,
                    aad: &header,
                },
            )
            .map_err(|_| StoreError::Authentication)?;

        let dir = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = self.path.file_name().ok_or(StoreError::InvalidFormat)?;
        let tmp = dir.join(format!(
            ".{}.tmp-{}",
            name.to_string_lossy(),
            std::process::id()
        ));
        let written = (|| {
            let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            file.write_all(&header)?;
            file.write_all(&nonce)?;
            file.write_all(&ciphertext)?;
            file.sync_all()?;
            fs::rename(&tmp, &self.path)?;
            File::open(dir)?.sync_all()
        })();
        if written.is_err() {
            // O arquivo antigo continua válido; só o temporário é descartado.
            let _ = fs::remove_file(&tmp);
        }
        Ok(written?)
    }

    /// Copia o estado para `dest`, decifrando aqui e cifrando com a chave de
    /// `dest`: serve para backup, restauração e troca de chave. Confere a
    /// integridade antes de gravar; `false` se não há estado a copiar.
    pub fn copy_to(&self, dest: &EncryptedStore) -> Result<bool, StoreError> {
        let Some(plaintext) = self.load()? else {
            return Ok(false);
        };
        dest.save(&plaintext)?;
        Ok(true)
    }
}
