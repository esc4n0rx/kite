//! Formato do arquivo do cofre. Duas camadas:
//!
//! 1. a chave sai da **senha mestra** por Argon2id e cifra as entradas com XChaCha20-Poly1305
//!    (o cabeçalho entra como dado autenticado, então não dá para trocar os parâmetros);
//! 2. o resultado ainda é protegido pelo DPAPI do Windows, o que prende o arquivo à conta do
//!    usuário (copiado para outra máquina, não abre nem com a senha).
//!
//! O DPAPI sozinho não bastaria: qualquer programa rodando na mesma conta o desfaz. Quem impede
//! a leitura por outros apps é a senha mestra, que nunca é gravada.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

const MAGIC: &[u8; 5] = b"KVLT1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = MAGIC.len() + SALT_LEN;

/// Argon2id: 64 MiB, 3 passadas.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;

pub type Key = Zeroizing<[u8; 32]>;
pub type Salt = [u8; SALT_LEN];

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("senha mestra incorreta ou cofre danificado")]
    Wrong,
    #[error("o arquivo do cofre não é reconhecido")]
    Format,
    #[error("proteção do Windows: {0}")]
    System(String),
}

pub fn random<const N: usize>() -> Result<[u8; N], CryptoError> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|e| CryptoError::System(e.to_string()))?;
    Ok(out)
}

pub fn derive(password: &str, salt: &Salt) -> Result<Key, CryptoError> {
    let params = Params::new(MEMORY_KIB, PASSES, 1, Some(32))
        .map_err(|e| CryptoError::System(e.to_string()))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut_slice())
        .map_err(|e| CryptoError::System(e.to_string()))?;
    Ok(key)
}

/// Cabeçalho + nonce novo + texto cifrado (ainda sem o DPAPI).
pub fn encrypt(key: &Key, salt: &Salt, plain: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let mut out = Vec::with_capacity(HEADER_LEN + NONCE_LEN + plain.len() + 16);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(salt);
    let nonce = random::<NONCE_LEN>()?;
    let sealed = XChaCha20Poly1305::new(key.as_slice().into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: &out,
            },
        )
        .map_err(|_| CryptoError::System("falha ao cifrar".into()))?;
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

pub fn salt_of(blob: &[u8]) -> Result<Salt, CryptoError> {
    if blob.len() < HEADER_LEN + NONCE_LEN || &blob[..MAGIC.len()] != MAGIC {
        return Err(CryptoError::Format);
    }
    blob[MAGIC.len()..HEADER_LEN]
        .try_into()
        .map_err(|_| CryptoError::Format)
}

pub fn decrypt(key: &Key, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    salt_of(blob)?;
    let (header, rest) = blob.split_at(HEADER_LEN);
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    XChaCha20Poly1305::new(key.as_slice().into())
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: sealed,
                aad: header,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| CryptoError::Wrong)
}

/// DPAPI (conta do usuário). Fora do Windows os bytes passam como estão.
#[cfg(windows)]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, CryptoError> {
    dpapi(data, true)
}

#[cfg(windows)]
pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, CryptoError> {
    dpapi(data, false)
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Result<Vec<u8>, CryptoError> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| CryptoError::Format)?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` aponta para `data`, que a API só lê; `output` é alocado pelo sistema,
    // copiado antes de ser liberado com `LocalFree`.
    unsafe {
        let result = if protect {
            CryptProtectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        result.map_err(|e| CryptoError::System(e.to_string()))?;
        let copy = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(copy)
    }
}

#[cfg(not(windows))]
pub fn protect(data: &[u8]) -> Result<Vec<u8>, CryptoError> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, CryptoError> {
    Ok(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_wrong_password() {
        let salt = random().unwrap();
        let key = derive("senha correta", &salt).unwrap();
        let blob = encrypt(&key, &salt, b"segredo").unwrap();
        assert!(!blob.windows(7).any(|w| w == b"segredo"));
        assert_eq!(salt_of(&blob).unwrap(), salt);
        assert_eq!(decrypt(&key, &blob).unwrap().as_slice(), b"segredo");
        let other = derive("senha errada", &salt).unwrap();
        assert!(matches!(decrypt(&other, &blob), Err(CryptoError::Wrong)));
    }

    #[test]
    fn tampering_is_detected() {
        let salt = random().unwrap();
        let key = Zeroizing::new([7u8; 32]);
        let blob = encrypt(&key, &salt, b"abc").unwrap();
        for index in [MAGIC.len(), blob.len() - 1] {
            let mut bad = blob.clone();
            bad[index] ^= 1;
            assert!(decrypt(&key, &bad).is_err(), "byte {index}");
        }
        assert!(matches!(salt_of(b"xx"), Err(CryptoError::Format)));
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trip() {
        let wrapped = protect(b"dados").unwrap();
        assert_ne!(wrapped, b"dados");
        assert_eq!(unprotect(&wrapped).unwrap(), b"dados");
    }
}
