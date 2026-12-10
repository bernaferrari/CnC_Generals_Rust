//! Authenticated encryption services used across the modernised networking stack.

use crate::error::{NetworkError, NetworkResult};
use parking_lot::{Mutex, RwLock};
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use std::collections::{HashSet, VecDeque};

const MAX_STORED_KEYS: usize = 4;
const MAX_REPLAY_WINDOW: usize = 4096;
const NONCE_LEN: usize = 12;
const HEADER_LEN: usize = 4 + 1 + 1 + 8 + NONCE_LEN;
const MAGIC: &[u8; 4] = b"GNET";
const VERSION: u8 = 1;
const FLAG_ENCRYPTED: u8 = 0x01;

fn build_envelope_aad(key_id: u64) -> [u8; 14] {
    let mut aad = [0u8; 14];
    aad[0..4].copy_from_slice(MAGIC);
    aad[4] = VERSION;
    aad[5] = FLAG_ENCRYPTED;
    aad[6..14].copy_from_slice(&key_id.to_le_bytes());
    aad
}

/// Bounded FIFO replay window tracking authenticated `(key_id, nonce)` pairs.
/// Entries are only inserted AFTER AEAD verification succeeds so unauthenticated
/// flood packets cannot evict valid entries.
#[derive(Default)]
struct NonceReplayWindow {
    seen: HashSet<(u64, [u8; NONCE_LEN])>,
    order: VecDeque<(u64, [u8; NONCE_LEN])>,
}

impl NonceReplayWindow {
    fn check_and_record(&mut self, key_id: u64, nonce: [u8; NONCE_LEN]) -> NetworkResult<()> {
        let entry = (key_id, nonce);
        if !self.seen.insert(entry) {
            return Err(NetworkError::security("replayed encrypted packet detected"));
        }
        self.order.push_back(entry);
        while self.order.len() > MAX_REPLAY_WINDOW {
            if let Some(evicted) = self.order.pop_front() {
                self.seen.remove(&evicted);
            }
        }
        Ok(())
    }
}

/// Ciphertext returned from the encryption provider.
#[derive(Debug, Clone)]
pub struct EncryptedPacket {
    /// Identifier of the key that produced this payload (0 denotes a session key).
    pub key_id: u64,
    /// Nonce used when sealing (AES-GCM requires 96 bits).
    pub nonce: [u8; NONCE_LEN],
    /// Ciphertext with authentication tag appended.
    pub payload: Vec<u8>,
}

impl EncryptedPacket {
    pub fn len(&self) -> usize {
        self.payload.len()
    }

    pub fn is_empty(&self) -> bool {
        self.payload.is_empty()
    }
}

#[derive(Clone)]
struct KeyMaterial {
    id: u64,
    key_bytes: [u8; 32],
}

impl std::fmt::Debug for KeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyMaterial")
            .field("id", &self.id)
            .field("key_bytes", &"<redacted>")
            .finish()
    }
}

impl Drop for KeyMaterial {
    fn drop(&mut self) {
        self.key_bytes.fill(0);
        std::hint::black_box(&mut self.key_bytes);
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Default)]
pub struct EncryptionStats {
    pub active_key_id: u64,
    pub total_rotations: u64,
    pub cached_keys: usize,
}

struct KeyStore {
    active: KeyMaterial,
    previous: VecDeque<KeyMaterial>,
    rotations: u64,
    next_key_id: u64,
}

impl KeyStore {
    fn new(initial: KeyMaterial) -> Self {
        let next_id = initial.id + 1;
        Self {
            active: initial,
            previous: VecDeque::new(),
            rotations: 0,
            next_key_id: next_id,
        }
    }

    fn active(&self) -> KeyMaterial {
        self.active.clone()
    }

    fn find(&self, key_id: u64) -> Option<KeyMaterial> {
        if key_id == self.active.id {
            return Some(self.active.clone());
        }
        self.previous
            .iter()
            .find(|material| material.id == key_id)
            .cloned()
    }

    fn rotate_to(&mut self, material: KeyMaterial) {
        let old = std::mem::replace(&mut self.active, material);
        self.previous.push_front(old);
        while self.previous.len() > MAX_STORED_KEYS {
            self.previous.pop_back();
        }
        self.rotations += 1;
    }

    fn stats(&self) -> EncryptionStats {
        EncryptionStats {
            active_key_id: self.active.id,
            total_rotations: self.rotations,
            cached_keys: self.previous.len() + 1,
        }
    }
}

/// Authenticated encryption provider backed by AES-256-GCM.
pub struct EncryptionProvider {
    /// THREAD: single lock for the whole key cache (`KeyStore` bundles the active
    /// key, its predecessors and the rotation counters). The provider is shared as
    /// `Arc<EncryptionProvider>` (see `SecurityManager::encryption_provider`), so
    /// encrypt/decrypt/rotate run on arbitrary tasks. Critical sections are short
    /// and synchronous; no guard is held across an `.await`.
    keys: RwLock<KeyStore>,
    /// Bounded replay window of authenticated `(key_id, nonce)` tuples.
    replay_window: Mutex<NonceReplayWindow>,
    rng: SystemRandom,
}

impl EncryptionProvider {
    /// Create a new provider with a freshly generated key.
    pub fn new() -> NetworkResult<Self> {
        let rng = SystemRandom::new();
        let initial_material = KeyMaterial {
            id: 1,
            key_bytes: generate_key_bytes(&rng)?,
        };

        Ok(Self {
            keys: RwLock::new(KeyStore::new(initial_material)),
            replay_window: Mutex::new(NonceReplayWindow::default()),
            rng,
        })
    }

    /// Encrypt `plaintext`, optionally using a provided session key.
    pub async fn encrypt(
        &self,
        plaintext: &[u8],
        session_key: Option<[u8; 32]>,
    ) -> NetworkResult<EncryptedPacket> {
        let (key_id, key_bytes) = if let Some(session_key) = session_key {
            (0, session_key)
        } else {
            let store = self.keys.read();
            let material = store.active();
            (material.id, material.key_bytes)
        };

        let mut nonce_bytes = [0u8; NONCE_LEN];
        self.rng
            .fill(&mut nonce_bytes)
            .map_err(|_| NetworkError::security("failed to generate nonce"))?;

        let mut buffer = plaintext.to_vec();
        buffer.reserve(aead::AES_256_GCM.tag_len());

        let key = build_less_safe_key(&key_bytes)?;
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);
        let stored_nonce = *nonce.as_ref();
        let aad = build_envelope_aad(key_id);
        key.seal_in_place_append_tag(nonce, Aad::from(aad), &mut buffer)
            .map_err(|_| NetworkError::security("failed to encrypt payload"))?;

        Ok(EncryptedPacket {
            key_id,
            nonce: stored_nonce,
            payload: buffer,
        })
    }

    /// Decrypt a packet using the provider-managed key cache.
    pub async fn decrypt(&self, packet: &EncryptedPacket) -> NetworkResult<Vec<u8>> {
        if packet.payload.len() < aead::AES_256_GCM.tag_len() {
            return Err(NetworkError::security("ciphertext too short"));
        }

        let key_bytes = {
            if packet.key_id == 0 {
                return Err(NetworkError::security(
                    "session key required to decrypt this packet",
                ));
            }

            let store = self.keys.read();
            store
                .find(packet.key_id)
                .map(|material| material.key_bytes)
                .ok_or_else(|| NetworkError::security("unknown encryption key id"))?
        };

        let plaintext = decrypt_with_key(&packet.payload, packet.key_id, packet.nonce, &key_bytes)?;
        self.replay_window
            .lock()
            .check_and_record(packet.key_id, packet.nonce)?;
        Ok(plaintext)
    }

    /// Decrypt a packet that was sealed with an explicit session key.
    pub async fn decrypt_with_session(
        &self,
        packet: &EncryptedPacket,
        session_key: &[u8; 32],
    ) -> NetworkResult<Vec<u8>> {
        let plaintext =
            decrypt_with_key(&packet.payload, packet.key_id, packet.nonce, session_key)?;
        self.replay_window
            .lock()
            .check_and_record(packet.key_id, packet.nonce)?;
        Ok(plaintext)
    }

    /// Force a rotation of the active key, retaining a small cache for in-flight packets.
    pub fn force_key_rotation(&self) -> NetworkResult<()> {
        let mut store = self.keys.write();
        let new_material = KeyMaterial {
            id: store.next_key_id,
            key_bytes: generate_key_bytes(&self.rng)?,
        };
        store.next_key_id += 1;
        store.rotate_to(new_material);
        Ok(())
    }

    /// Fetch simple statistics about the key cache.
    pub async fn get_stats(&self) -> EncryptionStats {
        let store = self.keys.read();
        store.stats()
    }
}

impl Default for EncryptionProvider {
    fn default() -> Self {
        Self::new().expect("encryption provider initialisation")
    }
}

/// Envelope decoded from the wire format.
pub enum Envelope<'a> {
    Plain(&'a [u8]),
    Encrypted {
        key_id: u64,
        nonce: [u8; NONCE_LEN],
        payload: &'a [u8],
    },
}

/// Encode a plaintext payload without encryption.
pub fn encode_plain_envelope(payload: &[u8]) -> Vec<u8> {
    let mut buffer = Vec::with_capacity(HEADER_LEN + payload.len());
    buffer.extend_from_slice(MAGIC);
    buffer.push(VERSION);
    buffer.push(0);
    buffer.extend_from_slice(&0u64.to_le_bytes());
    buffer.extend_from_slice(&[0u8; NONCE_LEN]);
    buffer.extend_from_slice(payload);
    buffer
}

/// Encode an encrypted packet for transport over the wire.
pub fn encode_encrypted_envelope(packet: &EncryptedPacket) -> Vec<u8> {
    let mut buffer = Vec::with_capacity(HEADER_LEN + packet.payload.len());
    buffer.extend_from_slice(MAGIC);
    buffer.push(VERSION);
    buffer.push(FLAG_ENCRYPTED);
    buffer.extend_from_slice(&packet.key_id.to_le_bytes());
    buffer.extend_from_slice(&packet.nonce);
    buffer.extend_from_slice(&packet.payload);
    buffer
}

/// Decode a transport payload, returning either plaintext bytes or the envelope details.
pub fn decode_envelope(bytes: &[u8]) -> NetworkResult<Envelope<'_>> {
    if bytes.len() < HEADER_LEN {
        return Err(NetworkError::security("packet too small"));
    }

    if &bytes[..4] != MAGIC {
        return Err(NetworkError::security("invalid packet magic"));
    }

    if bytes[4] != VERSION {
        return Err(NetworkError::security("unsupported packet version"));
    }

    let flags = bytes[5];
    let mut key_bytes = [0u8; 8];
    key_bytes.copy_from_slice(&bytes[6..14]);
    let key_id = u64::from_le_bytes(key_bytes);
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&bytes[14..14 + NONCE_LEN]);
    let payload = &bytes[HEADER_LEN..];

    if (flags & FLAG_ENCRYPTED) != 0 {
        Ok(Envelope::Encrypted {
            key_id,
            nonce,
            payload,
        })
    } else {
        Ok(Envelope::Plain(payload))
    }
}

fn decrypt_with_key(
    payload: &[u8],
    key_id: u64,
    nonce_bytes: [u8; NONCE_LEN],
    key_bytes: &[u8; 32],
) -> NetworkResult<Vec<u8>> {
    if payload.len() < aead::AES_256_GCM.tag_len() {
        return Err(NetworkError::security("ciphertext too short"));
    }
    let key = build_less_safe_key(key_bytes)?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let aad = build_envelope_aad(key_id);
    let mut data = payload.to_vec();
    let plaintext = key
        .open_in_place(nonce, Aad::from(aad), &mut data)
        .map_err(|_| NetworkError::security("failed to decrypt payload"))?;
    let plain_len = payload.len().saturating_sub(aead::AES_256_GCM.tag_len());
    Ok(plaintext[..plain_len].to_vec())
}

fn generate_key_bytes(rng: &SystemRandom) -> NetworkResult<[u8; 32]> {
    let mut key = [0u8; 32];
    rng.fill(&mut key)
        .map_err(|_| NetworkError::security("failed to generate encryption key"))?;
    Ok(key)
}

fn build_less_safe_key(bytes: &[u8; 32]) -> NetworkResult<LessSafeKey> {
    let unbound = UnboundKey::new(&aead::AES_256_GCM, bytes)
        .map_err(|_| NetworkError::security("invalid encryption key material"))?;
    Ok(LessSafeKey::new(unbound))
}

#[cfg(test)]
mod security_hardening_tests {
    use super::*;

    #[tokio::test]
    async fn aead_rejects_tampered_key_id_and_replayed_packets() {
        let provider = EncryptionProvider::new().unwrap();
        let plaintext = b"lockstep-command-payload";
        let encrypted = provider.encrypt(plaintext, None).await.unwrap();

        // Tampering with key_id in the envelope AAD must fail AEAD authentication.
        let mut tampered_key_id = encrypted.clone();
        tampered_key_id.key_id = encrypted.key_id + 1;
        assert!(provider.decrypt(&tampered_key_id).await.is_err());

        // Forged ciphertext with the same nonce must fail AND must NOT poison
        // the replay window for the authentic packet.
        let mut forged = encrypted.clone();
        forged.payload[0] ^= 0xFF;
        assert!(provider.decrypt(&forged).await.is_err());

        // First authentic decryption succeeds.
        let decrypted = provider.decrypt(&encrypted).await.unwrap();
        assert_eq!(decrypted, plaintext);

        // Replaying the exact same authenticated packet is rejected.
        assert!(
            provider.decrypt(&encrypted).await.is_err(),
            "replayed AES-256-GCM packet must be rejected"
        );
    }

    #[tokio::test]
    async fn session_key_replay_is_also_rejected() {
        let provider = EncryptionProvider::new().unwrap();
        let session_key = [0x42u8; 32];
        let encrypted = provider
            .encrypt(b"session-protected", Some(session_key))
            .await
            .unwrap();
        assert_eq!(
            provider
                .decrypt_with_session(&encrypted, &session_key)
                .await
                .unwrap(),
            b"session-protected"
        );
        assert!(
            provider
                .decrypt_with_session(&encrypted, &session_key)
                .await
                .is_err(),
            "replayed session-encrypted packet must be rejected"
        );
    }
}
