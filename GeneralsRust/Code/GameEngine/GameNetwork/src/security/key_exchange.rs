//! Post-quantum hybrid key exchange using 2026 NIST standards
//!
//! Default algorithm (`HybridX25519MlKem768MlDsa65`) combines:
//! - **Key agreement:** X25519 (RFC 7748) + NIST FIPS 203 **ML-KEM-768** (NIST Level 3)
//!   combined via transcript-bound HKDF-SHA256 (`x25519_ss || ml_kem_ss`), so session
//!   confidentiality holds if either primitive remains unbroken.
//! - **Mutual authentication:** Ed25519 + NIST FIPS 204 **ML-DSA-65** (NIST Level 3)
//!   hybrid digital signatures over the full handshake transcript.
//! - Classical `X25519Ed25519` remains available when explicitly configured for interop.

use crate::error::{NetworkError, NetworkResult};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey as Ed25519PublicKey};
use fips203::ml_kem_768;
use fips203::traits::{Decaps as KemDecaps, Encaps as KemEncaps, KeyGen as KemKeyGen, SerDes as KemSerDes};
use fips204::ml_dsa_65;
use fips204::traits::{KeyGen as DsaKeyGen, SerDes as DsaSerDes, Signer as DsaSigner, Verifier as DsaVerifier};
use ring::{constant_time, digest, hkdf, rand::SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use tracing::{info, warn};
use uuid::Uuid;
use x25519_dalek::{EphemeralSecret, PublicKey as X25519PublicKey};

/// Domain-separation context string for NIST FIPS 204 ML-DSA-65 signatures.
const PQ_SIGN_CONTEXT: &[u8] = b"cnc-generals-zh-2026-pq-kex-v1";

/// Constant-time check for an all-zero X25519 DH output (RFC 7748 low-order point).
fn is_all_zero_secret(bytes: &[u8; 32]) -> bool {
    let mut acc = 0u8;
    for &b in bytes {
        acc |= b;
    }
    acc == 0
}

fn zeroize_bytes(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Derive a 32-byte AES-256-GCM session key via HKDF-SHA256 bound to the full
/// handshake transcript. When `ml_kem_shared` is `Some`, both the X25519 DH
/// output and the FIPS 203 ML-KEM-768 shared secret are mixed into the IKM
/// alongside the ML-KEM encapsulation key and ciphertext in the HKDF info.
fn derive_hkdf_session_key(
    raw_x25519_shared: &[u8; 32],
    ml_kem_shared: Option<&[u8; 32]>,
    session_id: &Uuid,
    client_nonce: &[u8; 16],
    server_nonce: &[u8; 16],
    client_ephemeral_public: &[u8; 32],
    server_ephemeral_public: &[u8; 32],
    ml_kem_ek: Option<&[u8]>,
    ml_kem_ct: Option<&[u8]>,
) -> NetworkResult<[u8; 32]> {
    if is_all_zero_secret(raw_x25519_shared) {
        return Err(NetworkError::security(
            "rejected low-order X25519 public key (all-zero shared secret)",
        ));
    }
    let mut salt_bytes = [0u8; 48];
    salt_bytes[0..16].copy_from_slice(session_id.as_bytes());
    salt_bytes[16..32].copy_from_slice(client_nonce);
    salt_bytes[32..48].copy_from_slice(server_nonce);
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt_bytes);

    let mut derived = [0u8; 32];
    if let Some(pq_ss) = ml_kem_shared {
        let mut ikm = [0u8; 64];
        ikm[0..32].copy_from_slice(raw_x25519_shared);
        ikm[32..64].copy_from_slice(pq_ss);
        let prk = salt.extract(&ikm);
        zeroize_bytes(&mut ikm);
        let info: [&[u8]; 5] = [
            b"cnc-generals-zh-2026-pq-hybrid-session-key-v1",
            client_ephemeral_public,
            server_ephemeral_public,
            ml_kem_ek.unwrap_or(&[]),
            ml_kem_ct.unwrap_or(&[]),
        ];
        let okm = prk
            .expand(&info, hkdf::HKDF_SHA256)
            .map_err(|_| NetworkError::security("PQ hybrid HKDF expand failed"))?;
        okm.fill(&mut derived)
            .map_err(|_| NetworkError::security("PQ hybrid HKDF fill failed"))?;
    } else {
        let prk = salt.extract(raw_x25519_shared);
        let info: [&[u8]; 3] = [
            b"cnc-generals-zh-2026-session-key-v1",
            client_ephemeral_public,
            server_ephemeral_public,
        ];
        let okm = prk
            .expand(&info, hkdf::HKDF_SHA256)
            .map_err(|_| NetworkError::security("HKDF expand failed"))?;
        okm.fill(&mut derived)
            .map_err(|_| NetworkError::security("HKDF fill failed"))?;
    }
    Ok(derived)
}

/// Key exchange algorithm
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyExchangeAlgorithm {
    /// Post-quantum hybrid: X25519 + NIST FIPS 203 ML-KEM-768 key agreement
    /// with Ed25519 + NIST FIPS 204 ML-DSA-65 hybrid signatures (default).
    HybridX25519MlKem768MlDsa65,
    /// Classical X25519 with Ed25519 signatures (interop fallback).
    X25519Ed25519,
    /// No key exchange - use pre-shared keys
    PreShared,
}

impl Default for KeyExchangeAlgorithm {
    fn default() -> Self {
        Self::HybridX25519MlKem768MlDsa65
    }
}

impl KeyExchangeAlgorithm {
    /// Returns true if this algorithm mandates NIST post-quantum hybrid
    /// ML-KEM-768 + ML-DSA-65 protection.
    pub fn is_post_quantum(self) -> bool {
        matches!(self, Self::HybridX25519MlKem768MlDsa65)
    }
}

/// Key exchange configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyExchangeConfig {
    /// Algorithm to use for key exchange
    pub algorithm: KeyExchangeAlgorithm,
    /// Session timeout for key exchange
    pub session_timeout_seconds: u64,
    /// Enable perfect forward secrecy
    pub enable_pfs: bool,
    /// Maximum concurrent key exchange sessions
    pub max_concurrent_sessions: usize,
    /// Pre-shared key (for testing/LAN mode)
    pub pre_shared_key: Option<Vec<u8>>,
}

impl Default for KeyExchangeConfig {
    fn default() -> Self {
        Self {
            algorithm: KeyExchangeAlgorithm::HybridX25519MlKem768MlDsa65,
            session_timeout_seconds: 300, // 5 minutes
            enable_pfs: true,
            max_concurrent_sessions: 100,
            pre_shared_key: None,
        }
    }
}

/// Key exchange session state
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyExchangeState {
    /// Session initialized
    Initialized,
    /// Handshake initiated
    HandshakeInitiated,
    /// Handshake response sent
    HandshakeResponse,
    /// Key exchange completed
    Completed,
    /// Session failed
    Failed,
    /// Session expired
    Expired,
}

/// Key exchange session
pub struct KeyExchangeSession {
    /// Session ID
    pub session_id: Uuid,
    /// Remote peer ID
    pub peer_id: u8,
    /// Current state
    pub state: KeyExchangeState,
    /// Created timestamp
    pub created_at: std::time::SystemTime,
    /// Last activity timestamp
    pub last_activity: std::time::SystemTime,
    /// Our ephemeral secret (X25519)
    ephemeral_secret: Option<EphemeralSecret>,
    /// Our ephemeral X25519 public key bytes (for HKDF transcript binding)
    local_ephemeral_public: Option<[u8; 32]>,
    /// Remote ephemeral X25519 public key
    remote_ephemeral_public: Option<X25519PublicKey>,
    /// Our ephemeral ML-KEM-768 decapsulation key (client side, consumed on response)
    pq_decaps_key: Option<ml_kem_768::DecapsKey>,
    /// Our ephemeral ML-KEM-768 encapsulation key bytes (for HKDF transcript binding)
    local_pq_encaps_key: Option<Vec<u8>>,
    /// Peer's authenticated ML-DSA-65 verifying key for this session
    peer_pq_identity: Option<Vec<u8>>,
    /// Derived shared secret (HKDF-SHA256 output)
    shared_secret: Option<[u8; 32]>,
    /// Session nonce for uniqueness
    session_nonce: [u8; 16],
}

impl Drop for KeyExchangeSession {
    fn drop(&mut self) {
        if let Some(ref mut secret) = self.shared_secret {
            zeroize_bytes(secret);
        }
        zeroize_bytes(&mut self.session_nonce);
    }
}

impl std::fmt::Debug for KeyExchangeSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyExchangeSession")
            .field("session_id", &self.session_id)
            .field("peer_id", &self.peer_id)
            .field("state", &self.state)
            .field("created_at", &self.created_at)
            .field("last_activity", &self.last_activity)
            .field("ephemeral_secret", &"<redacted>")
            .field("pq_decaps_key", &"<redacted>")
            .field(
                "remote_ephemeral_public",
                &self.remote_ephemeral_public.is_some(),
            )
            .field("shared_secret", &self.shared_secret.is_some())
            .field("session_nonce", &"<redacted>")
            .finish()
    }
}

impl KeyExchangeSession {
    /// Create new key exchange session
    pub fn new(session_id: Uuid, peer_id: u8) -> NetworkResult<Self> {
        let rng = SystemRandom::new();
        let mut session_nonce = [0u8; 16];
        ring::rand::SecureRandom::fill(&rng, &mut session_nonce).map_err(|e| {
            NetworkError::security(format!("failed to generate session nonce: {:?}", e))
        })?;

        Ok(Self {
            session_id,
            peer_id,
            state: KeyExchangeState::Initialized,
            created_at: std::time::SystemTime::now(),
            last_activity: std::time::SystemTime::now(),
            ephemeral_secret: None,
            local_ephemeral_public: None,
            remote_ephemeral_public: None,
            pq_decaps_key: None,
            local_pq_encaps_key: None,
            peer_pq_identity: None,
            shared_secret: None,
            session_nonce,
        })
    }

    /// Check if session is expired
    pub fn is_expired(&self, timeout_seconds: u64) -> bool {
        match self.last_activity.elapsed() {
            Ok(elapsed) => elapsed.as_secs() >= timeout_seconds,
            Err(_) => true, // Clock went backwards, consider expired
        }
    }

    /// Update last activity
    pub fn update_activity(&mut self) {
        self.last_activity = std::time::SystemTime::now();
    }

    /// Get derived encryption key material
    pub fn get_encryption_key(&self) -> Option<[u8; 32]> {
        self.shared_secret
    }
}

/// Key exchange handshake messages
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum KeyExchangeMessage {
    /// Initiate handshake
    Initiate {
        session_id: Uuid,
        client_public_key: Vec<u8>, // X25519 public key (32 bytes)
        client_identity: Vec<u8>,   // Ed25519 public key (32 bytes)
        session_nonce: [u8; 16],
        signature: Vec<u8>, // Ed25519 signature (64 bytes)
        /// NIST FIPS 203 ML-KEM-768 ephemeral encapsulation key (1184 bytes)
        #[serde(default)]
        client_pq_encaps_key: Option<Vec<u8>>,
        /// NIST FIPS 204 ML-DSA-65 long-term identity public key (1952 bytes)
        #[serde(default)]
        client_pq_identity: Option<Vec<u8>>,
        /// NIST FIPS 204 ML-DSA-65 hybrid signature (3309 bytes)
        #[serde(default)]
        pq_signature: Option<Vec<u8>>,
    },
    /// Respond to handshake
    Response {
        session_id: Uuid,
        server_public_key: Vec<u8>, // X25519 public key (32 bytes)
        server_identity: Vec<u8>,   // Ed25519 public key (32 bytes)
        session_nonce: [u8; 16],
        signature: Vec<u8>, // Ed25519 signature (64 bytes)
        /// NIST FIPS 203 ML-KEM-768 ciphertext (1088 bytes)
        #[serde(default)]
        pq_ciphertext: Option<Vec<u8>>,
        /// NIST FIPS 204 ML-DSA-65 long-term identity public key (1952 bytes)
        #[serde(default)]
        server_pq_identity: Option<Vec<u8>>,
        /// NIST FIPS 204 ML-DSA-65 hybrid signature (3309 bytes)
        #[serde(default)]
        pq_signature: Option<Vec<u8>>,
    },
    /// Confirm key exchange completion
    Confirm {
        session_id: Uuid,
        confirmation_hash: Vec<u8>, // SHA-256 of shared secret + session data
        signature: Vec<u8>,         // Ed25519 signature (64 bytes)
        /// NIST FIPS 204 ML-DSA-65 hybrid signature (3309 bytes)
        #[serde(default)]
        pq_signature: Option<Vec<u8>>,
    },
    /// Key exchange error
    Error {
        session_id: Uuid,
        error_message: String,
    },
}

/// Active sessions and trusted peer identities for a key exchange provider.
#[derive(Debug, Default)]
struct KeyExchangeSessions {
    /// Active key exchange sessions
    sessions: HashMap<Uuid, KeyExchangeSession>,
    /// Trusted peer classical identities (peer_id -> Ed25519 public key)
    trusted_identities: HashMap<u8, Ed25519PublicKey>,
    /// Trusted peer post-quantum identities (peer_id -> ML-DSA-65 public key bytes)
    trusted_pq_identities: HashMap<u8, Vec<u8>>,
}

/// Secure post-quantum hybrid key exchange provider
pub struct KeyExchangeProvider {
    /// Configuration
    config: KeyExchangeConfig,
    /// Our long-term classical identity keypair (Ed25519)
    identity_keypair: SigningKey,
    /// Our long-term post-quantum identity public key (ML-DSA-65)
    pq_identity_public: ml_dsa_65::PublicKey,
    /// Our long-term post-quantum identity signing key (ML-DSA-65, ZeroizeOnDrop)
    pq_identity_secret: ml_dsa_65::PrivateKey,
    /// THREAD: sessions and trusted identities form one bundle. The provider is
    /// shared as `Arc<KeyExchangeProvider>` (owned by `SecurityManager`, itself
    /// shared across connection tasks), so handshake steps coming from different
    /// tasks are serialized here. Critical sections are synchronous; no guard is
    /// held across an `.await`.
    sessions: Mutex<KeyExchangeSessions>,
}

impl KeyExchangeProvider {
    /// Create new key exchange provider (defaults to post-quantum hybrid)
    pub fn new() -> NetworkResult<Self> {
        Self::with_config(KeyExchangeConfig::default())
    }

    /// Create key exchange provider with configuration
    pub fn with_config(config: KeyExchangeConfig) -> NetworkResult<Self> {
        let rng = SystemRandom::new();

        // Generate long-term Ed25519 identity keypair
        let mut identity_seed = [0u8; 32];
        ring::rand::SecureRandom::fill(&rng, &mut identity_seed).map_err(|e| {
            NetworkError::security(format!("failed to generate identity seed: {:?}", e))
        })?;
        let identity_keypair = SigningKey::from_bytes(&identity_seed);
        zeroize_bytes(&mut identity_seed);

        // Generate long-term NIST FIPS 204 ML-DSA-65 identity keypair
        let (pq_identity_public, pq_identity_secret) = ml_dsa_65::KG::try_keygen()
            .map_err(|e| NetworkError::security(format!("ML-DSA-65 keygen failed: {}", e)))?;

        info!(
            "Key exchange provider initialized with algorithm: {:?}",
            config.algorithm
        );
        info!(
            "Identity public key: {}",
            hex::encode(identity_keypair.verifying_key().as_bytes())
        );

        Ok(Self {
            config,
            identity_keypair,
            pq_identity_public,
            pq_identity_secret,
            sessions: Mutex::new(KeyExchangeSessions::default()),
        })
    }

    /// Get our classical Ed25519 identity public key
    pub fn get_identity_public_key(&self) -> Ed25519PublicKey {
        self.identity_keypair.verifying_key()
    }

    /// Get our post-quantum NIST FIPS 204 ML-DSA-65 identity public key bytes
    pub fn get_pq_identity_public_key(&self) -> Vec<u8> {
        self.pq_identity_public.clone().into_bytes().to_vec()
    }

    fn lock_sessions(&self) -> MutexGuard<'_, KeyExchangeSessions> {
        self.sessions
            .lock()
            .expect("KeyExchangeProvider session lock poisoned")
    }

    /// Add trusted peer classical Ed25519 identity
    pub async fn add_trusted_identity(&self, peer_id: u8, public_key: Ed25519PublicKey) {
        let mut store = self.lock_sessions();
        store.trusted_identities.insert(peer_id, public_key);
        info!(
            "Added trusted identity for peer {}: {}",
            peer_id,
            hex::encode(public_key.as_bytes())
        );
    }

    /// Add trusted peer post-quantum ML-DSA-65 identity public key bytes
    pub async fn add_trusted_pq_identity(
        &self,
        peer_id: u8,
        public_key_bytes: Vec<u8>,
    ) -> NetworkResult<()> {
        let arr: [u8; ml_dsa_65::PK_LEN] = public_key_bytes
            .as_slice()
            .try_into()
            .map_err(|_| NetworkError::security("invalid ML-DSA-65 public key length"))?;
        let _ = ml_dsa_65::PublicKey::try_from_bytes(arr)
            .map_err(|e| NetworkError::security(format!("invalid ML-DSA-65 public key: {}", e)))?;
        let mut store = self.lock_sessions();
        store.trusted_pq_identities.insert(peer_id, public_key_bytes);
        Ok(())
    }

    /// Remove trusted peer identity
    pub async fn remove_trusted_identity(&self, peer_id: u8) -> bool {
        let mut store = self.lock_sessions();
        let removed_ed = store.trusted_identities.remove(&peer_id).is_some();
        let removed_pq = store.trusted_pq_identities.remove(&peer_id).is_some();
        removed_ed || removed_pq
    }

    fn sign_pq(&self, data: &[u8]) -> NetworkResult<Vec<u8>> {
        let sig = self
            .pq_identity_secret
            .try_sign(data, PQ_SIGN_CONTEXT)
            .map_err(|e| NetworkError::security(format!("ML-DSA-65 signing failed: {}", e)))?;
        Ok(sig.to_vec())
    }

    fn verify_pq(pk_bytes: &[u8], data: &[u8], sig_bytes: &[u8]) -> NetworkResult<()> {
        let pk_arr: [u8; ml_dsa_65::PK_LEN] = pk_bytes
            .try_into()
            .map_err(|_| NetworkError::security("invalid ML-DSA-65 public key length"))?;
        let pk = ml_dsa_65::PublicKey::try_from_bytes(pk_arr)
            .map_err(|e| NetworkError::security(format!("invalid ML-DSA-65 public key: {}", e)))?;
        let sig_arr: [u8; ml_dsa_65::SIG_LEN] = sig_bytes
            .try_into()
            .map_err(|_| NetworkError::security("invalid ML-DSA-65 signature length"))?;
        if !pk.verify(data, &sig_arr, PQ_SIGN_CONTEXT) {
            return Err(NetworkError::security(
                "ML-DSA-65 post-quantum signature verification failed",
            ));
        }
        Ok(())
    }

    /// Initiate key exchange with peer
    pub async fn initiate_key_exchange(&self, peer_id: u8) -> NetworkResult<KeyExchangeMessage> {
        if self.config.algorithm == KeyExchangeAlgorithm::PreShared {
            return Err(NetworkError::security(
                "key exchange not needed with pre-shared keys",
            ));
        }

        // Check session limit
        {
            let store = self.lock_sessions();
            if store.sessions.len() >= self.config.max_concurrent_sessions {
                return Err(NetworkError::resource_exhausted(
                    "too many concurrent key exchange sessions",
                ));
            }
        }

        // Create new session
        let session_id = Uuid::new_v4();
        let mut session = KeyExchangeSession::new(session_id, peer_id)?;

        // Generate ephemeral X25519 keypair
        let ephemeral_secret =
            EphemeralSecret::random_from_rng(&mut rand::rand_core::UnwrapErr(rand::rngs::SysRng));
        let ephemeral_public = X25519PublicKey::from(&ephemeral_secret);

        session.ephemeral_secret = Some(ephemeral_secret);
        session.local_ephemeral_public = Some(*ephemeral_public.as_bytes());
        session.state = KeyExchangeState::HandshakeInitiated;
        session.update_activity();

        // Generate ephemeral ML-KEM-768 keypair when post-quantum hybrid is active
        let (client_pq_encaps_key, client_pq_identity) = if self.config.algorithm.is_post_quantum()
        {
            let (ek, dk) = ml_kem_768::KG::try_keygen()
                .map_err(|e| NetworkError::security(format!("ML-KEM-768 keygen failed: {}", e)))?;
            let ek_bytes = ek.into_bytes().to_vec();
            session.pq_decaps_key = Some(dk);
            session.local_pq_encaps_key = Some(ek_bytes.clone());
            (Some(ek_bytes), Some(self.get_pq_identity_public_key()))
        } else {
            (None, None)
        };

        // Create signed initiate message
        let client_public_key = ephemeral_public.as_bytes().to_vec();
        let client_identity = self.identity_keypair.verifying_key().as_bytes().to_vec();
        let session_nonce = session.session_nonce;

        let signature_data = self.create_initiate_signature_data(
            &session_id,
            &client_public_key,
            &client_identity,
            &session_nonce,
            client_pq_encaps_key.as_deref(),
            client_pq_identity.as_deref(),
        )?;
        let signature = self
            .identity_keypair
            .sign(&signature_data)
            .to_bytes()
            .to_vec();
        let pq_signature = if self.config.algorithm.is_post_quantum() {
            Some(self.sign_pq(&signature_data)?)
        } else {
            None
        };

        // Store session
        {
            let mut store = self.lock_sessions();
            store.sessions.insert(session_id, session);
        }

        info!(
            "Initiated {:?} key exchange with peer {} (session: {})",
            self.config.algorithm, peer_id, session_id
        );

        Ok(KeyExchangeMessage::Initiate {
            session_id,
            client_public_key,
            client_identity,
            session_nonce,
            signature,
            client_pq_encaps_key,
            client_pq_identity,
            pq_signature,
        })
    }

    /// Handle key exchange initiate message
    pub async fn handle_initiate(
        &self,
        message: KeyExchangeMessage,
        peer_id: u8,
    ) -> NetworkResult<KeyExchangeMessage> {
        if let KeyExchangeMessage::Initiate {
            session_id,
            client_public_key,
            client_identity,
            session_nonce,
            signature,
            client_pq_encaps_key,
            client_pq_identity,
            pq_signature,
        } = message
        {
            let require_pq = self.config.algorithm.is_post_quantum();

            // Verify client classical identity
            let client_ed25519_public = Ed25519PublicKey::try_from(client_identity.as_slice())
                .map_err(|e| {
                    NetworkError::security(format!("invalid client identity key: {:?}", e))
                })?;

            // Check trusted classical and (when pinned) post-quantum identities
            {
                let store = self.lock_sessions();
                if let Some(trusted_key) = store.trusted_identities.get(&peer_id) {
                    if trusted_key.as_bytes() != client_ed25519_public.as_bytes() {
                        return Err(NetworkError::security("client identity not trusted"));
                    }
                } else {
                    warn!(
                        "Peer {} not in trusted identities, proceeding with caution",
                        peer_id
                    );
                }
                if let Some(trusted_pq) = store.trusted_pq_identities.get(&peer_id) {
                    let presented = client_pq_identity.as_deref().ok_or_else(|| {
                        NetworkError::security("missing client ML-DSA-65 identity key")
                    })?;
                    if constant_time::verify_slices_are_equal(trusted_pq, presented).is_err() {
                        return Err(NetworkError::security(
                            "client post-quantum identity not trusted",
                        ));
                    }
                }
            }

            // Anti-downgrade: require PQ artifacts when configured for PQ hybrid
            if require_pq
                && (client_pq_encaps_key.is_none()
                    || client_pq_identity.is_none()
                    || pq_signature.is_none())
            {
                return Err(NetworkError::security(
                    "post-quantum downgrade rejected: missing ML-KEM-768 / ML-DSA-65 fields",
                ));
            }

            // Verify Ed25519 signature over full transcript
            let signature_data = self.create_initiate_signature_data(
                &session_id,
                &client_public_key,
                &client_identity,
                &session_nonce,
                client_pq_encaps_key.as_deref(),
                client_pq_identity.as_deref(),
            )?;
            let signature = Signature::try_from(signature.as_slice())
                .map_err(|e| NetworkError::security(format!("invalid signature: {:?}", e)))?;

            client_ed25519_public
                .verify(&signature_data, &signature)
                .map_err(|e| {
                    NetworkError::security(format!("signature verification failed: {}", e))
                })?;

            // Verify ML-DSA-65 post-quantum signature when hybrid PQ is active
            if require_pq {
                let pq_pk = client_pq_identity.as_deref().ok_or_else(|| {
                    NetworkError::security("missing client ML-DSA-65 identity key")
                })?;
                let pq_sig = pq_signature
                    .as_deref()
                    .ok_or_else(|| NetworkError::security("missing client ML-DSA-65 signature"))?;
                Self::verify_pq(pq_pk, &signature_data, pq_sig)?;
            }

            // Enforce concurrent session cap and reject duplicate session IDs
            {
                let mut store = self.lock_sessions();
                store
                    .sessions
                    .retain(|_, s| !s.is_expired(self.config.session_timeout_seconds));
                if store.sessions.contains_key(&session_id) {
                    return Err(NetworkError::security("duplicate key exchange session id"));
                }
                if store.sessions.len() >= self.config.max_concurrent_sessions {
                    return Err(NetworkError::resource_exhausted(
                        "too many concurrent key exchange sessions",
                    ));
                }
            }

            // Create response session
            let mut session = KeyExchangeSession::new(session_id, peer_id)?;
            session.state = KeyExchangeState::HandshakeResponse;
            session.peer_pq_identity = client_pq_identity.clone();
            session.update_activity();

            // Store client's ephemeral X25519 public key
            let client_ephemeral_bytes = <[u8; 32]>::try_from(client_public_key.as_slice())
                .map_err(|_| NetworkError::security("invalid client public key length"))?;
            let client_ephemeral_public = X25519PublicKey::from(client_ephemeral_bytes);
            session.remote_ephemeral_public = Some(client_ephemeral_public);

            // Generate our ephemeral X25519 keypair
            let ephemeral_secret =
                EphemeralSecret::random_from_rng(&mut rand::rand_core::UnwrapErr(rand::rngs::SysRng));
            let ephemeral_public = X25519PublicKey::from(&ephemeral_secret);
            let server_ephemeral_bytes = *ephemeral_public.as_bytes();
            session.local_ephemeral_public = Some(server_ephemeral_bytes);

            let raw_x25519_shared = ephemeral_secret.diffie_hellman(&client_ephemeral_public);

            // Perform ML-KEM-768 encapsulation when PQ hybrid is active
            let (pq_ciphertext, mut pq_shared_opt) = if require_pq {
                let ek_slice = client_pq_encaps_key.as_deref().ok_or_else(|| {
                    NetworkError::security("missing client ML-KEM-768 encapsulation key")
                })?;
                let ek_arr: [u8; ml_kem_768::EK_LEN] = ek_slice
                    .try_into()
                    .map_err(|_| NetworkError::security("invalid ML-KEM-768 encaps key length"))?;
                let ek = ml_kem_768::EncapsKey::try_from_bytes(ek_arr).map_err(|e| {
                    NetworkError::security(format!("invalid ML-KEM-768 encaps key: {}", e))
                })?;
                let (ssk, ct) = ek.try_encaps().map_err(|e| {
                    NetworkError::security(format!("ML-KEM-768 encapsulation failed: {}", e))
                })?;
                let ssk_bytes: [u8; 32] = ssk.into_bytes();
                (Some(ct.into_bytes().to_vec()), Some(ssk_bytes))
            } else {
                (None, None)
            };

            let derived_key = derive_hkdf_session_key(
                raw_x25519_shared.as_bytes(),
                pq_shared_opt.as_ref(),
                &session_id,
                &session_nonce,
                &session.session_nonce,
                &client_ephemeral_bytes,
                &server_ephemeral_bytes,
                client_pq_encaps_key.as_deref(),
                pq_ciphertext.as_deref(),
            )?;
            if let Some(ref mut pq_ss) = pq_shared_opt {
                zeroize_bytes(pq_ss);
            }
            session.shared_secret = Some(derived_key);

            // Create response message
            let server_public_key = ephemeral_public.as_bytes().to_vec();
            let server_identity = self.identity_keypair.verifying_key().as_bytes().to_vec();
            let server_pq_identity = if require_pq {
                Some(self.get_pq_identity_public_key())
            } else {
                None
            };
            let server_nonce = session.session_nonce;

            // Sign response with Ed25519 (+ ML-DSA-65 in hybrid mode)
            let response_signature_data = self.create_response_signature_data(
                &session_id,
                &server_public_key,
                &server_identity,
                &server_nonce,
                pq_ciphertext.as_deref(),
                server_pq_identity.as_deref(),
            )?;
            let response_signature = self
                .identity_keypair
                .sign(&response_signature_data)
                .to_bytes()
                .to_vec();
            let pq_signature = if require_pq {
                Some(self.sign_pq(&response_signature_data)?)
            } else {
                None
            };

            // Store session
            {
                let mut store = self.lock_sessions();
                store.sessions.insert(session_id, session);
            }

            info!(
                "Responded to {:?} key exchange from peer {} (session: {})",
                self.config.algorithm, peer_id, session_id
            );

            Ok(KeyExchangeMessage::Response {
                session_id,
                server_public_key,
                server_identity,
                session_nonce: server_nonce,
                signature: response_signature,
                pq_ciphertext,
                server_pq_identity,
                pq_signature,
            })
        } else {
            Err(NetworkError::security("expected initiate message"))
        }
    }

    /// Handle key exchange response message
    pub async fn handle_response(
        &self,
        message: KeyExchangeMessage,
    ) -> NetworkResult<KeyExchangeMessage> {
        if let KeyExchangeMessage::Response {
            session_id,
            server_public_key,
            server_identity,
            session_nonce,
            signature,
            pq_ciphertext,
            server_pq_identity,
            pq_signature,
        } = message
        {
            let require_pq = self.config.algorithm.is_post_quantum();

            // Verify server classical identity
            let server_ed25519_public = Ed25519PublicKey::try_from(server_identity.as_slice())
                .map_err(|e| {
                    NetworkError::security(format!("invalid server identity key: {:?}", e))
                })?;

            let mut store = self.lock_sessions();

            let (session_peer_id, trusted_key, trusted_pq_key) = {
                let session = store
                    .sessions
                    .get(&session_id)
                    .ok_or_else(|| NetworkError::security("unknown session"))?;

                if session.state != KeyExchangeState::HandshakeInitiated {
                    return Err(NetworkError::security("invalid session state for response"));
                }

                (
                    session.peer_id,
                    store.trusted_identities.get(&session.peer_id).cloned(),
                    store.trusted_pq_identities.get(&session.peer_id).cloned(),
                )
            };

            // Check if server is trusted
            if let Some(trusted_key) = &trusted_key {
                if trusted_key.as_bytes() != server_ed25519_public.as_bytes() {
                    return Err(NetworkError::security("server identity not trusted"));
                }
            } else {
                warn!(
                    "Server peer {} not in trusted identities, proceeding with caution",
                    session_peer_id
                );
            }
            if let Some(trusted_pq) = &trusted_pq_key {
                let presented = server_pq_identity.as_deref().ok_or_else(|| {
                    NetworkError::security("missing server ML-DSA-65 identity key")
                })?;
                if constant_time::verify_slices_are_equal(trusted_pq, presented).is_err() {
                    return Err(NetworkError::security(
                        "server post-quantum identity not trusted",
                    ));
                }
            }

            // Anti-downgrade: require PQ artifacts when configured for PQ hybrid
            if require_pq
                && (pq_ciphertext.is_none()
                    || server_pq_identity.is_none()
                    || pq_signature.is_none())
            {
                return Err(NetworkError::security(
                    "post-quantum downgrade rejected: missing server ML-KEM-768 / ML-DSA-65 fields",
                ));
            }

            // Verify Ed25519 signature over full transcript
            let signature_data = self.create_response_signature_data(
                &session_id,
                &server_public_key,
                &server_identity,
                &session_nonce,
                pq_ciphertext.as_deref(),
                server_pq_identity.as_deref(),
            )?;
            let signature = Signature::try_from(signature.as_slice())
                .map_err(|e| NetworkError::security(format!("invalid signature: {:?}", e)))?;

            server_ed25519_public
                .verify(&signature_data, &signature)
                .map_err(|e| {
                    NetworkError::security(format!("signature verification failed: {}", e))
                })?;

            // Verify ML-DSA-65 post-quantum signature
            if require_pq {
                let pq_pk = server_pq_identity.as_deref().ok_or_else(|| {
                    NetworkError::security("missing server ML-DSA-65 identity key")
                })?;
                let pq_sig = pq_signature
                    .as_deref()
                    .ok_or_else(|| NetworkError::security("missing server ML-DSA-65 signature"))?;
                Self::verify_pq(pq_pk, &signature_data, pq_sig)?;
            }

            // Derive hybrid HKDF-SHA256 session key bound to the full transcript
            let server_ephemeral_bytes = <[u8; 32]>::try_from(server_public_key.as_slice())
                .map_err(|_| NetworkError::security("invalid server public key length"))?;
            let server_ephemeral_public = X25519PublicKey::from(server_ephemeral_bytes);

            let session = store
                .sessions
                .get_mut(&session_id)
                .ok_or_else(|| NetworkError::security("unknown session"))?;

            let ephemeral_secret = session
                .ephemeral_secret
                .take()
                .ok_or_else(|| NetworkError::security("no ephemeral secret"))?;
            let client_ephemeral_bytes = session
                .local_ephemeral_public
                .ok_or_else(|| NetworkError::security("missing local ephemeral public key"))?;

            let raw_x25519_shared = ephemeral_secret.diffie_hellman(&server_ephemeral_public);

            let mut pq_shared_opt = if require_pq {
                let dk = session
                    .pq_decaps_key
                    .take()
                    .ok_or_else(|| NetworkError::security("missing ML-KEM-768 decapsulation key"))?;
                let ct_slice = pq_ciphertext
                    .as_deref()
                    .ok_or_else(|| NetworkError::security("missing ML-KEM-768 ciphertext"))?;
                let ct_arr: [u8; ml_kem_768::CT_LEN] = ct_slice
                    .try_into()
                    .map_err(|_| NetworkError::security("invalid ML-KEM-768 ciphertext length"))?;
                let ct = ml_kem_768::CipherText::try_from_bytes(ct_arr).map_err(|e| {
                    NetworkError::security(format!("invalid ML-KEM-768 ciphertext: {}", e))
                })?;
                let ssk = dk.try_decaps(&ct).map_err(|e| {
                    NetworkError::security(format!("ML-KEM-768 decapsulation failed: {}", e))
                })?;
                Some(ssk.into_bytes())
            } else {
                None
            };

            let derived_key = derive_hkdf_session_key(
                raw_x25519_shared.as_bytes(),
                pq_shared_opt.as_ref(),
                &session_id,
                &session.session_nonce,
                &session_nonce,
                &client_ephemeral_bytes,
                &server_ephemeral_bytes,
                session.local_pq_encaps_key.as_deref(),
                pq_ciphertext.as_deref(),
            )?;
            if let Some(ref mut pq_ss) = pq_shared_opt {
                zeroize_bytes(pq_ss);
            }
            session.shared_secret = Some(derived_key);
            session.remote_ephemeral_public = Some(server_ephemeral_public);
            session.peer_pq_identity = server_pq_identity;
            session.state = KeyExchangeState::Completed;
            session.update_activity();

            // Create confirmation message signed with Ed25519 (+ ML-DSA-65 in hybrid mode)
            let confirmation_hash = self.create_confirmation_hash(&session_id, &derived_key)?;
            let confirm_signature_data =
                self.create_confirm_signature_data(&session_id, &confirmation_hash)?;
            let confirm_signature = self
                .identity_keypair
                .sign(&confirm_signature_data)
                .to_bytes()
                .to_vec();
            let pq_confirm_signature = if require_pq {
                Some(self.sign_pq(&confirm_signature_data)?)
            } else {
                None
            };

            info!(
                "Completed {:?} key exchange with server (session: {})",
                self.config.algorithm, session_id
            );

            Ok(KeyExchangeMessage::Confirm {
                session_id,
                confirmation_hash,
                signature: confirm_signature,
                pq_signature: pq_confirm_signature,
            })
        } else {
            Err(NetworkError::security("expected response message"))
        }
    }

    /// Handle key exchange confirmation message
    pub async fn handle_confirm(&self, message: KeyExchangeMessage) -> NetworkResult<()> {
        if let KeyExchangeMessage::Confirm {
            session_id,
            confirmation_hash,
            signature,
            pq_signature,
        } = message
        {
            let require_pq = self.config.algorithm.is_post_quantum();
            let mut store = self.lock_sessions();

            let (client_identity, client_pq_identity) = {
                let session = store
                    .sessions
                    .get(&session_id)
                    .ok_or_else(|| NetworkError::security("unknown session"))?;

                if session.state != KeyExchangeState::HandshakeResponse {
                    return Err(NetworkError::security("invalid session state for confirm"));
                }

                let ed_id = store
                    .trusted_identities
                    .get(&session.peer_id)
                    .cloned()
                    .ok_or_else(|| NetworkError::security("unknown client identity"))?;
                let pq_id = store
                    .trusted_pq_identities
                    .get(&session.peer_id)
                    .cloned()
                    .or_else(|| session.peer_pq_identity.clone());
                (ed_id, pq_id)
            };

            let session = store
                .sessions
                .get_mut(&session_id)
                .ok_or_else(|| NetworkError::security("unknown session"))?;

            // Verify Ed25519 signature
            let signature_data =
                self.create_confirm_signature_data(&session_id, &confirmation_hash)?;
            let signature = Signature::try_from(signature.as_slice())
                .map_err(|e| NetworkError::security(format!("invalid signature: {:?}", e)))?;

            client_identity
                .verify(&signature_data, &signature)
                .map_err(|e| {
                    NetworkError::security(format!("signature verification failed: {}", e))
                })?;

            // Verify ML-DSA-65 signature when PQ hybrid is active
            if require_pq {
                let pq_pk = client_pq_identity.as_deref().ok_or_else(|| {
                    NetworkError::security("missing client ML-DSA-65 identity for confirm")
                })?;
                let pq_sig = pq_signature.as_deref().ok_or_else(|| {
                    NetworkError::security("missing ML-DSA-65 confirm signature")
                })?;
                Self::verify_pq(pq_pk, &signature_data, pq_sig)?;
            }

            // Verify confirmation hash in constant time
            let shared_secret = session
                .shared_secret
                .ok_or_else(|| NetworkError::security("no shared secret"))?;
            let expected_hash = self.create_confirmation_hash(&session_id, &shared_secret)?;

            if constant_time::verify_slices_are_equal(&confirmation_hash, &expected_hash).is_err() {
                return Err(NetworkError::security("confirmation hash mismatch"));
            }

            session.state = KeyExchangeState::Completed;
            session.update_activity();

            info!(
                "Key exchange confirmed and completed (session: {})",
                session_id
            );
            Ok(())
        } else {
            Err(NetworkError::security("expected confirm message"))
        }
    }

    /// Get completed session key material
    pub async fn get_session_key(&self, session_id: Uuid) -> NetworkResult<[u8; 32]> {
        let store = self.lock_sessions();
        let session = store
            .sessions
            .get(&session_id)
            .ok_or_else(|| NetworkError::security("unknown session"))?;

        if session.state != KeyExchangeState::Completed {
            return Err(NetworkError::security("session not completed"));
        }

        session
            .shared_secret
            .ok_or_else(|| NetworkError::security("no shared secret available"))
    }

    /// Lookup the peer identifier associated with a session id.
    pub async fn peer_for_session(&self, session_id: Uuid) -> Option<u8> {
        let store = self.lock_sessions();
        store.sessions.get(&session_id).map(|session| session.peer_id)
    }

    /// Get session for peer
    pub async fn get_session_for_peer(&self, peer_id: u8) -> Option<Uuid> {
        let store = self.lock_sessions();
        for (session_id, session) in store.sessions.iter() {
            if session.peer_id == peer_id && session.state == KeyExchangeState::Completed {
                return Some(*session_id);
            }
        }
        None
    }

    /// Clean up expired sessions
    pub async fn cleanup_expired_sessions(&self) -> usize {
        let mut store = self.lock_sessions();
        let initial_count = store.sessions.len();

        store
            .sessions
            .retain(|_, session| !session.is_expired(self.config.session_timeout_seconds));

        let removed = initial_count - store.sessions.len();
        if removed > 0 {
            info!("Cleaned up {} expired key exchange sessions", removed);
        }
        removed
    }

    /// Create signature data for initiate message
    fn create_initiate_signature_data(
        &self,
        session_id: &Uuid,
        client_public_key: &[u8],
        client_identity: &[u8],
        session_nonce: &[u8; 16],
        client_pq_encaps_key: Option<&[u8]>,
        client_pq_identity: Option<&[u8]>,
    ) -> NetworkResult<Vec<u8>> {
        let mut data = Vec::new();
        data.extend_from_slice(b"INITIATE");
        data.extend_from_slice(session_id.as_bytes());
        data.extend_from_slice(client_public_key);
        data.extend_from_slice(client_identity);
        data.extend_from_slice(session_nonce);
        if let Some(ek) = client_pq_encaps_key {
            data.extend_from_slice(b"MLKEM768_EK");
            data.extend_from_slice(&(ek.len() as u32).to_le_bytes());
            data.extend_from_slice(ek);
        }
        if let Some(pq_id) = client_pq_identity {
            data.extend_from_slice(b"MLDSA65_PK");
            data.extend_from_slice(&(pq_id.len() as u32).to_le_bytes());
            data.extend_from_slice(pq_id);
        }
        Ok(data)
    }

    /// Create signature data for response message
    fn create_response_signature_data(
        &self,
        session_id: &Uuid,
        server_public_key: &[u8],
        server_identity: &[u8],
        session_nonce: &[u8; 16],
        pq_ciphertext: Option<&[u8]>,
        server_pq_identity: Option<&[u8]>,
    ) -> NetworkResult<Vec<u8>> {
        let mut data = Vec::new();
        data.extend_from_slice(b"RESPONSE");
        data.extend_from_slice(session_id.as_bytes());
        data.extend_from_slice(server_public_key);
        data.extend_from_slice(server_identity);
        data.extend_from_slice(session_nonce);
        if let Some(ct) = pq_ciphertext {
            data.extend_from_slice(b"MLKEM768_CT");
            data.extend_from_slice(&(ct.len() as u32).to_le_bytes());
            data.extend_from_slice(ct);
        }
        if let Some(pq_id) = server_pq_identity {
            data.extend_from_slice(b"MLDSA65_PK");
            data.extend_from_slice(&(pq_id.len() as u32).to_le_bytes());
            data.extend_from_slice(pq_id);
        }
        Ok(data)
    }

    /// Create signature data for confirm message
    fn create_confirm_signature_data(
        &self,
        session_id: &Uuid,
        confirmation_hash: &[u8],
    ) -> NetworkResult<Vec<u8>> {
        let mut data = Vec::new();
        data.extend_from_slice(b"CONFIRM");
        data.extend_from_slice(session_id.as_bytes());
        data.extend_from_slice(confirmation_hash);
        Ok(data)
    }

    /// Create confirmation hash
    fn create_confirmation_hash(
        &self,
        session_id: &Uuid,
        shared_secret: &[u8],
    ) -> NetworkResult<Vec<u8>> {
        let mut data = Vec::new();
        data.extend_from_slice(session_id.as_bytes());
        data.extend_from_slice(shared_secret);
        data.extend_from_slice(b"KEY_EXCHANGE_COMPLETE");

        let hash = digest::digest(&digest::SHA256, &data);
        Ok(hash.as_ref().to_vec())
    }

    /// Get key exchange statistics
    pub async fn get_stats(&self) -> KeyExchangeStats {
        let store = self.lock_sessions();

        let mut state_counts = HashMap::new();
        for session in store.sessions.values() {
            *state_counts.entry(session.state).or_insert(0) += 1;
        }

        KeyExchangeStats {
            algorithm: self.config.algorithm,
            total_sessions: store.sessions.len(),
            trusted_identities: store.trusted_identities.len(),
            state_counts,
        }
    }
}

/// Key exchange statistics
#[derive(Debug, Clone)]
pub struct KeyExchangeStats {
    /// Current algorithm
    pub algorithm: KeyExchangeAlgorithm,
    /// Total active sessions
    pub total_sessions: usize,
    /// Number of trusted identities
    pub trusted_identities: usize,
    /// Session state counts
    pub state_counts: HashMap<KeyExchangeState, usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_key_exchange_provider_creation() {
        let provider = KeyExchangeProvider::new().unwrap();
        let stats = provider.get_stats().await;
        assert_eq!(
            stats.algorithm,
            KeyExchangeAlgorithm::HybridX25519MlKem768MlDsa65
        );
        assert!(stats.algorithm.is_post_quantum());
        assert_eq!(stats.total_sessions, 0);
    }

    #[tokio::test]
    async fn test_complete_key_exchange() {
        // Setup client and server (default post-quantum hybrid X25519+ML-KEM-768+ML-DSA-65)
        let client_provider = KeyExchangeProvider::new().unwrap();
        let server_provider = KeyExchangeProvider::new().unwrap();

        // Exchange both classical and post-quantum identity keys
        client_provider
            .add_trusted_identity(1, server_provider.get_identity_public_key())
            .await;
        server_provider
            .add_trusted_identity(0, client_provider.get_identity_public_key())
            .await;
        client_provider
            .add_trusted_pq_identity(1, server_provider.get_pq_identity_public_key())
            .await
            .unwrap();
        server_provider
            .add_trusted_pq_identity(0, client_provider.get_pq_identity_public_key())
            .await
            .unwrap();

        // Step 1: Client initiates
        let initiate_msg = client_provider.initiate_key_exchange(1).await.unwrap();

        // Step 2: Server responds
        let response_msg = server_provider
            .handle_initiate(initiate_msg, 0)
            .await
            .unwrap();

        // Step 3: Client confirms
        let confirm_msg = client_provider.handle_response(response_msg).await.unwrap();

        // Step 4: Server handles confirmation
        server_provider.handle_confirm(confirm_msg).await.unwrap();

        // Both should have completed sessions with identical 256-bit hybrid keys
        let cid = client_provider.get_session_for_peer(1).await.unwrap();
        let sid = server_provider.get_session_for_peer(0).await.unwrap();
        assert_eq!(cid, sid);
        assert_eq!(
            client_provider.get_session_key(cid).await.unwrap(),
            server_provider.get_session_key(sid).await.unwrap(),
        );
    }

    #[tokio::test]
    async fn test_post_quantum_downgrade_and_signature_tampering_rejected() {
        let pq_server = KeyExchangeProvider::new().unwrap();
        let classical_client = KeyExchangeProvider::with_config(KeyExchangeConfig {
            algorithm: KeyExchangeAlgorithm::X25519Ed25519,
            ..Default::default()
        })
        .unwrap();
        pq_server
            .add_trusted_identity(1, classical_client.get_identity_public_key())
            .await;

        // 1. Classical client attempting to downgrade a PQ-hybrid server must be rejected.
        let classical_init = classical_client.initiate_key_exchange(0).await.unwrap();
        assert!(
            pq_server.handle_initiate(classical_init, 1).await.is_err(),
            "post-quantum downgrade must be rejected"
        );

        // 2. Tampering with ML-DSA-65 signature while keeping Ed25519 signature intact must fail.
        let pq_client = KeyExchangeProvider::new().unwrap();
        pq_server
            .add_trusted_identity(2, pq_client.get_identity_public_key())
            .await;
        let mut init = pq_client.initiate_key_exchange(0).await.unwrap();
        if let KeyExchangeMessage::Initiate {
            ref mut pq_signature,
            ..
        } = init
        {
            pq_signature.as_mut().unwrap()[0] ^= 0xFF;
        }
        assert!(
            pq_server.handle_initiate(init, 2).await.is_err(),
            "tampered ML-DSA-65 signature must be rejected"
        );
    }

    #[tokio::test]
    async fn test_classical_interop_mode_still_works() {
        let cfg = KeyExchangeConfig {
            algorithm: KeyExchangeAlgorithm::X25519Ed25519,
            ..Default::default()
        };
        let client = KeyExchangeProvider::with_config(cfg.clone()).unwrap();
        let server = KeyExchangeProvider::with_config(cfg).unwrap();
        client
            .add_trusted_identity(1, server.get_identity_public_key())
            .await;
        server
            .add_trusted_identity(0, client.get_identity_public_key())
            .await;

        let init = client.initiate_key_exchange(1).await.unwrap();
        let resp = server.handle_initiate(init, 0).await.unwrap();
        let confirm = client.handle_response(resp).await.unwrap();
        server.handle_confirm(confirm).await.unwrap();

        let cid = client.get_session_for_peer(1).await.unwrap();
        let sid = server.get_session_for_peer(0).await.unwrap();
        assert_eq!(
            client.get_session_key(cid).await.unwrap(),
            server.get_session_key(sid).await.unwrap()
        );
    }

    #[test]
    fn test_key_exchange_session() {
        let session_id = Uuid::new_v4();
        let session = KeyExchangeSession::new(session_id, 1).unwrap();

        assert_eq!(session.session_id, session_id);
        assert_eq!(session.peer_id, 1);
        assert_eq!(session.state, KeyExchangeState::Initialized);
        assert!(!session.is_expired(300)); // 5 minutes
    }

    #[tokio::test]
    async fn test_session_cleanup() {
        let mut config = KeyExchangeConfig::default();
        config.session_timeout_seconds = 1; // 1 second for testing

        let provider = KeyExchangeProvider::with_config(config).unwrap();

        // Create a session
        let _msg = provider.initiate_key_exchange(1).await.unwrap();

        let initial_stats = provider.get_stats().await;
        assert_eq!(initial_stats.total_sessions, 1);

        // Wait for expiration
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        // Clean up
        let removed = provider.cleanup_expired_sessions().await;
        assert_eq!(removed, 1);

        let final_stats = provider.get_stats().await;
        assert_eq!(final_stats.total_sessions, 0);
    }

    #[tokio::test]
    async fn rejects_low_order_x25519_key_and_duplicate_session_id() {
        // Low-order all-zero DH shared secret must be rejected per RFC 7748.
        let err = derive_hkdf_session_key(
            &[0u8; 32],
            Some(&[0x55u8; 32]),
            &Uuid::new_v4(),
            &[1u8; 16],
            &[2u8; 16],
            &[3u8; 32],
            &[4u8; 32],
            None,
            None,
        );
        assert!(err.is_err(), "all-zero X25519 shared secret must be rejected");

        // Duplicate session_id initiation must be rejected by the responder.
        let client = KeyExchangeProvider::new().unwrap();
        let server = KeyExchangeProvider::new().unwrap();
        server
            .add_trusted_identity(1, client.get_identity_public_key())
            .await;
        client
            .add_trusted_identity(2, server.get_identity_public_key())
            .await;

        let initiate = client.initiate_key_exchange(2).await.unwrap();
        let response = server.handle_initiate(initiate.clone(), 1).await.unwrap();
        assert!(
            server.handle_initiate(initiate, 1).await.is_err(),
            "duplicate key exchange session id must be rejected"
        );

        let confirm = client.handle_response(response).await.unwrap();
        server.handle_confirm(confirm).await.unwrap();

        let cid = client.get_session_for_peer(2).await.unwrap();
        let sid = server.get_session_for_peer(1).await.unwrap();
        assert_eq!(cid, sid);
        assert_eq!(
            client.get_session_key(cid).await.unwrap(),
            server.get_session_key(sid).await.unwrap(),
            "Hybrid PQ HKDF-SHA256 derived keys must match on both peers"
        );
    }
}
