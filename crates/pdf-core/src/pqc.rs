//! Post-quantum file protection for named recipients.
//!
//! A file is encrypted with AES-256-GCM. Its key comes from both ML-KEM-768
//! (FIPS 203) and X25519, so it stays secret while either one holds. The result
//! is a `.pbq` container, not a PDF: PDF has no post-quantum security handler.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD};
use hkdf::Hkdf;
use ml_kem::{Decapsulate, DecapsulationKey768, Encapsulate, EncapsulationKey768};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"PBQ1";
const PUBLIC_FORMAT: &str = "paperbat-pqc-public-v1";
const PRIVATE_FORMAT: &str = "paperbat-pqc-private-v1";
const KDF_INFO: &[u8] = b"paperbat-pbq-v1 ML-KEM-768+X25519";
const MIN_PASSWORD: usize = 10;
const MAX_HEADER: usize = 8 * 1024;
/// ML-KEM seed (64 bytes) followed by the X25519 secret (32 bytes).
const SECRET_LEN: usize = 96;

type Result<T> = std::result::Result<T, String>;

#[derive(Serialize, Deserialize)]
struct PublicFile {
    format: String,
    name: String,
    mlkem: String,
    x25519: String,
}

#[derive(Serialize, Deserialize)]
struct PrivateFile {
    format: String,
    name: String,
    salt: String,
    nonce: String,
    secret: String,
}

#[derive(Serialize, Deserialize)]
struct Header {
    recipient: String,
    mlkem: String,
    x25519: String,
    nonce: String,
}

/// A new key pair as the text of its two files.
pub struct Identity {
    pub public: String,
    pub private: String,
    pub fingerprint: String,
}

/// The owner's name and a fingerprint to compare over another channel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recipient {
    pub name: String,
    pub fingerprint: String,
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("No secure random numbers: {e}"))?;
    Ok(bytes)
}

fn decode<const N: usize>(text: &str) -> Result<[u8; N]> {
    STANDARD
        .decode(text)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| "The file is damaged".to_string())
}

fn fingerprint(mlkem: &[u8], x25519: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(mlkem);
    hash.update(x25519);
    hash.finalize()
        .iter()
        .take(16)
        .collect::<Vec<_>>()
        .chunks(2)
        .map(|pair| format!("{:02X}{:02X}", pair[0], pair[1]))
        .collect::<Vec<_>>()
        .join("-")
}

fn cipher(key: &[u8; 32]) -> Result<Aes256Gcm> {
    Aes256Gcm::new_from_slice(key).map_err(|_| "Invalid key".to_string())
}

fn encrypt(key: &[u8; 32], nonce: [u8; 12], msg: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    cipher(key)?
        .encrypt(&nonce.into(), Payload { msg, aad })
        .map_err(|_| "Encryption failed".to_string())
}

fn decrypt(key: &[u8; 32], nonce: [u8; 12], msg: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    cipher(key)?
        .decrypt(&nonce.into(), Payload { msg, aad })
        .map_err(|_| "Decryption failed".to_string())
}

fn password_key(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(64 * 1024, 3, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| e.to_string())?;
    Ok(key)
}

/// Bind the file key to both shared secrets and everything they were made with.
fn file_key(
    mlkem_secret: &[u8],
    x25519_secret: &[u8],
    context: &[&[u8]],
) -> Result<Zeroizing<[u8; 32]>> {
    let mut input = Zeroizing::new(mlkem_secret.to_vec());
    input.extend_from_slice(x25519_secret);
    let mut info = KDF_INFO.to_vec();
    for part in context {
        info.extend_from_slice(part);
    }
    let mut key = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(None, &input)
        .expand(&info, key.as_mut())
        .map_err(|_| "Key derivation failed".to_string())?;
    Ok(key)
}

pub fn generate_identity(name: &str, password: &str) -> Result<Identity> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter a name for the key".to_string());
    }
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!(
            "The private key password needs at least {MIN_PASSWORD} characters"
        ));
    }
    let mut secret = Zeroizing::new(random::<SECRET_LEN>()?);
    let (mlkem, x25519) = public_parts(&secret)?;
    let salt = random::<16>()?;
    let nonce = random::<12>()?;
    let aad = format!("{PRIVATE_FORMAT}\n{name}");
    let sealed = encrypt(
        &*password_key(password, &salt)?,
        nonce,
        secret.as_ref(),
        aad.as_bytes(),
    )?;
    secret.fill(0);

    let public = PublicFile {
        format: PUBLIC_FORMAT.into(),
        name: name.into(),
        mlkem: STANDARD.encode(&mlkem),
        x25519: STANDARD.encode(x25519),
    };
    let private = PrivateFile {
        format: PRIVATE_FORMAT.into(),
        name: name.into(),
        salt: STANDARD.encode(salt),
        nonce: STANDARD.encode(nonce),
        secret: STANDARD.encode(sealed),
    };
    Ok(Identity {
        public: serde_json::to_string_pretty(&public).map_err(|e| e.to_string())?,
        private: serde_json::to_string_pretty(&private).map_err(|e| e.to_string())?,
        fingerprint: fingerprint(&mlkem, &x25519),
    })
}

fn split_secret(secret: &[u8; SECRET_LEN]) -> Result<(DecapsulationKey768, StaticSecret)> {
    let seed: [u8; 64] = secret[..64].try_into().map_err(|_| "Bad key")?;
    let scalar: [u8; 32] = secret[64..].try_into().map_err(|_| "Bad key")?;
    Ok((
        DecapsulationKey768::from_seed(seed.into()),
        StaticSecret::from(scalar),
    ))
}

fn public_parts(secret: &[u8; SECRET_LEN]) -> Result<(Vec<u8>, [u8; 32])> {
    let (mlkem, x25519) = split_secret(secret)?;
    let encapsulation = ml_kem::KeyExport::to_bytes(mlkem.encapsulation_key());
    Ok((
        encapsulation.as_slice().to_vec(),
        PublicKey::from(&x25519).to_bytes(),
    ))
}

fn read_public(public: &str) -> Result<(PublicFile, Vec<u8>, [u8; 32])> {
    let file: PublicFile = serde_json::from_str(public)
        .ok()
        .filter(|f: &PublicFile| f.format == PUBLIC_FORMAT)
        .ok_or("This is not a Paperbat public key")?;
    let mlkem = STANDARD
        .decode(&file.mlkem)
        .map_err(|_| "The public key is damaged")?;
    let x25519 = decode::<32>(&file.x25519)?;
    Ok((file, mlkem, x25519))
}

pub fn recipient(public: &str) -> Result<Recipient> {
    let (file, mlkem, x25519) = read_public(public)?;
    Ok(Recipient {
        name: file.name,
        fingerprint: fingerprint(&mlkem, &x25519),
    })
}

/// Encrypt `plain` so only the owner of `public` can read it.
pub fn seal(plain: &[u8], public: &str) -> Result<Vec<u8>> {
    let (_, mlkem, x25519) = read_public(public)?;
    let encapsulation = EncapsulationKey768::new(
        mlkem
            .as_slice()
            .try_into()
            .map_err(|_| "The public key is damaged")?,
    )
    .map_err(|_| "The public key is damaged")?;
    let (ciphertext, mlkem_secret) = encapsulation.encapsulate();

    let ephemeral = StaticSecret::from(random::<32>()?);
    let ephemeral_public = PublicKey::from(&ephemeral).to_bytes();
    let shared = ephemeral.diffie_hellman(&PublicKey::from(x25519));
    if !shared.was_contributory() {
        return Err("The public key is damaged".to_string());
    }
    let key = file_key(
        &mlkem_secret,
        shared.as_bytes(),
        &[ciphertext.as_slice(), &ephemeral_public, &mlkem, &x25519],
    )?;

    let nonce = random::<12>()?;
    let header = serde_json::to_vec(&Header {
        recipient: fingerprint(&mlkem, &x25519),
        mlkem: STANDARD.encode(ciphertext.as_slice()),
        x25519: STANDARD.encode(ephemeral_public),
        nonce: STANDARD.encode(nonce),
    })
    .map_err(|e| e.to_string())?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    let body = encrypt(&key, nonce, plain, &out)?;
    out.extend_from_slice(&body);
    Ok(out)
}

/// Decrypt a `.pbq` file with the recipient's private key file and password.
pub fn open(sealed: &[u8], private: &str, password: &str) -> Result<Vec<u8>> {
    let not_sealed = || "This is not a Paperbat .pbq file".to_string();
    if sealed.get(..4) != Some(MAGIC.as_slice()) {
        return Err(not_sealed());
    }
    let length = sealed
        .get(4..8)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(not_sealed)? as usize;
    if length > MAX_HEADER {
        return Err(not_sealed());
    }
    let body_at = 8 + length;
    let header: Header = sealed
        .get(8..body_at)
        .and_then(|b| serde_json::from_slice(b).ok())
        .ok_or_else(not_sealed)?;

    let file: PrivateFile = serde_json::from_str(private)
        .ok()
        .filter(|f: &PrivateFile| f.format == PRIVATE_FORMAT)
        .ok_or("This is not a Paperbat private key")?;
    let aad = format!("{PRIVATE_FORMAT}\n{}", file.name);
    let secret = STANDARD
        .decode(&file.secret)
        .map_err(|_| "The private key is damaged")?;
    let secret = Zeroizing::new(
        decrypt(
            &*password_key(password, &decode::<16>(&file.salt)?)?,
            decode::<12>(&file.nonce)?,
            &secret,
            aad.as_bytes(),
        )
        .map_err(|_| "Wrong password, or the private key is damaged")?,
    );
    let secret: &[u8; SECRET_LEN] = secret
        .as_slice()
        .try_into()
        .map_err(|_| "The private key is damaged")?;

    let (mlkem_public, x25519_public) = public_parts(secret)?;
    if header.recipient != fingerprint(&mlkem_public, &x25519_public) {
        return Err("This file was protected for a different key".to_string());
    }
    let (decapsulation, x25519) = split_secret(secret)?;
    let ciphertext = STANDARD
        .decode(&header.mlkem)
        .map_err(|_| "The file is damaged")?;
    let mlkem_secret = decapsulation.decapsulate(
        ciphertext
            .as_slice()
            .try_into()
            .map_err(|_| "The file is damaged")?,
    );
    let ephemeral_public = decode::<32>(&header.x25519)?;
    let shared = x25519.diffie_hellman(&PublicKey::from(ephemeral_public));
    let key = file_key(
        &mlkem_secret,
        shared.as_bytes(),
        &[
            &ciphertext,
            &ephemeral_public,
            &mlkem_public,
            &x25519_public,
        ],
    )?;
    decrypt(
        &key,
        decode::<12>(&header.nonce)?,
        &sealed[body_at..],
        &sealed[..body_at],
    )
    .map_err(|_| "The file was changed or damaged".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "kata-sandi-uji-123";

    #[test]
    fn only_the_recipient_can_open_an_unchanged_file() {
        let alice = generate_identity("Alice", PASSWORD).unwrap();
        let bob = generate_identity("Bob", PASSWORD).unwrap();
        let plain = b"%PDF-1.7 isi rahasia".to_vec();
        let sealed = seal(&plain, &alice.public).unwrap();

        assert!(!sealed.windows(7).any(|w| w == b"rahasia"));
        assert_eq!(open(&sealed, &alice.private, PASSWORD).unwrap(), plain);
        assert!(open(&sealed, &alice.private, "salah-salah-salah").is_err());
        assert!(open(&sealed, &bob.private, PASSWORD).is_err());

        // Any change, in the header or the body, must be detected.
        for at in [0, 20, sealed.len() / 2, sealed.len() - 1] {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            assert!(open(&changed, &alice.private, PASSWORD).is_err(), "{at}");
        }
        assert!(open(&sealed[..10], &alice.private, PASSWORD).is_err());
    }

    #[test]
    fn keys_are_described_and_weak_passwords_refused() {
        let key = generate_identity(" Alice ", PASSWORD).unwrap();
        let found = recipient(&key.public).unwrap();
        assert_eq!(found.name, "Alice");
        assert_eq!(found.fingerprint, key.fingerprint);
        assert!(recipient(&key.private).is_err());
        assert!(generate_identity("Alice", "pendek").is_err());
        assert!(!key.private.contains(PASSWORD));
    }
}
