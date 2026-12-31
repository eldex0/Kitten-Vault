use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::URL_SAFE};
use ring::{
    aead, hkdf, hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::VaultError;

const AAD: &[u8] = b"PasswordManagerV7";
const VERIFIER: &[u8] = b"PASSWORD_MANAGER_V7_VERIFIER";
const NONCE_LEN: usize = 12;

struct KeyLength;

impl hkdf::KeyType for KeyLength {
    fn len(&self) -> usize {
        32
    }
}

pub(crate) struct Keys {
    encryption: Zeroizing<[u8; 32]>,
    integrity: Zeroizing<[u8; 32]>,
    verifier: Zeroizing<[u8; 32]>,
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], VaultError> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| VaultError::Crypto)?;
    Ok(bytes)
}

/// Returns a uniformly distributed value in `0..bound` using rejection sampling.
pub(crate) fn uniform_below(bound: u32) -> Result<u32, VaultError> {
    if bound == 0 {
        return Err(VaultError::Crypto);
    }
    let threshold = bound.wrapping_neg() % bound;
    loop {
        let value = u32::from_ne_bytes(random::<4>()?);
        if value >= threshold {
            return Ok(value % bound);
        }
    }
}

pub(crate) fn encode(bytes: &[u8]) -> String {
    URL_SAFE.encode(bytes)
}

pub(crate) fn decode(value: &str) -> Result<Vec<u8>, VaultError> {
    URL_SAFE.decode(value).map_err(|_| VaultError::Corrupt)
}

impl Keys {
    pub(crate) fn derive(password: &str, salt: &[u8; 16]) -> Result<Self, VaultError> {
        let parameters = Params::new(131_072, 3, 4, Some(32)).map_err(|_| VaultError::Crypto)?;
        let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, parameters);
        let mut root = Zeroizing::new([0; 32]);
        argon
            .hash_password_into(password.as_bytes(), salt, root.as_mut())
            .map_err(|_| VaultError::Crypto)?;
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(root.as_ref());
        let expand = |context: &[u8]| -> Result<_, VaultError> {
            let mut key = Zeroizing::new([0; 32]);
            prk.expand(&[context], KeyLength)
                .and_then(|okm| okm.fill(key.as_mut()))
                .map_err(|_| VaultError::Crypto)?;
            Ok(key)
        };
        Ok(Self {
            encryption: expand(b"PasswordManagerV7/encryption")?,
            integrity: expand(b"PasswordManagerV7/integrity")?,
            verifier: expand(b"PasswordManagerV7/verifier")?,
        })
    }

    pub(crate) fn create_verifier(&self) -> Result<String, VaultError> {
        seal(&self.verifier, Zeroizing::new(VERIFIER.to_vec()))
    }

    pub(crate) fn verify_password(&self, encoded: &str) -> Result<(), VaultError> {
        let bytes = open(&self.verifier, encoded).map_err(|_| VaultError::WrongPassword)?;
        if bool::from(bytes.as_slice().ct_eq(VERIFIER)) {
            Ok(())
        } else {
            Err(VaultError::WrongPassword)
        }
    }

    pub(crate) fn verify_integrity(&self, profile: &Map<String, Value>) -> Result<(), VaultError> {
        let tag = profile
            .get("integrity")
            .and_then(Value::as_str)
            .ok_or(VaultError::Corrupt)?;
        let decoded = hex::decode(tag).map_err(|_| VaultError::Corrupt)?;
        if tag.bytes().any(|byte| matches!(byte, b'A'..=b'F')) {
            return Err(VaultError::Corrupt);
        }
        hmac::verify(
            &self.integrity_key(),
            &canonical_profile(profile)?,
            &decoded,
        )
        .map_err(|_| VaultError::Corrupt)
    }

    pub(crate) fn sign_profile(&self, profile: &mut Map<String, Value>) -> Result<(), VaultError> {
        let digest = hmac::sign(&self.integrity_key(), &canonical_profile(profile)?);
        profile.insert(
            "integrity".into(),
            Value::String(hex::encode(digest.as_ref())),
        );
        Ok(())
    }

    fn integrity_key(&self) -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, self.integrity.as_ref())
    }

    pub(crate) fn encrypt(&self, value: &impl Serialize) -> Result<Value, VaultError> {
        let mut bytes = Zeroizing::new(Vec::new());
        serde_json::to_writer(&mut *bytes, value).map_err(|_| VaultError::Corrupt)?;
        Ok(Value::String(seal(&self.encryption, bytes)?))
    }

    pub(crate) fn decrypt<T: DeserializeOwned>(&self, encoded: &str) -> Result<T, VaultError> {
        let bytes = open(&self.encryption, encoded)?;
        serde_json::from_slice(&bytes).map_err(|_| VaultError::Corrupt)
    }
}

fn canonical_profile(profile: &Map<String, Value>) -> Result<Vec<u8>, VaultError> {
    // Match the vault format's compact JSON with sorted keys and literal UTF-8.
    let ordered: std::collections::BTreeMap<_, _> = profile
        .iter()
        .filter(|(key, _)| key.as_str() != "integrity")
        .collect();
    serde_json::to_vec(&ordered).map_err(|_| VaultError::Corrupt)
}

fn aead_key(key: &[u8; 32]) -> aead::LessSafeKey {
    aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, key).expect("AES-256 key length"),
    )
}

fn seal(key: &[u8; 32], mut bytes: Zeroizing<Vec<u8>>) -> Result<String, VaultError> {
    let nonce = random::<NONCE_LEN>()?;
    let tag = aead_key(key)
        .seal_in_place_separate_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(AAD),
            &mut bytes,
        )
        .map_err(|_| VaultError::Crypto)?;
    let mut packet = Vec::with_capacity(nonce.len() + bytes.len() + tag.as_ref().len());
    packet.extend_from_slice(&nonce);
    packet.extend_from_slice(&bytes);
    packet.extend_from_slice(tag.as_ref());
    Ok(encode(&packet))
}

fn open(key: &[u8; 32], encoded: &str) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let mut packet = Zeroizing::new(decode(encoded)?);
    let nonce = packet
        .get(..NONCE_LEN)
        .and_then(|prefix| prefix.try_into().ok())
        .ok_or(VaultError::Corrupt)?;
    let cleartext = aead_key(key)
        .open_within(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(AAD),
            &mut packet,
            NONCE_LEN..,
        )
        .map_err(|_| VaultError::Corrupt)?;
    let size = cleartext.len();
    packet[size..].fill(0);
    packet.truncate(size);
    Ok(packet)
}
