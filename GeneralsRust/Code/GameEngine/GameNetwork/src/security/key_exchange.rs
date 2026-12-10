//! Secure key exchange using modern 2025 cryptographic standards
//!
//! This module implements secure key exchange protocols using X25519 for key agreement
//! and Ed25519 for digital signatures, providing perfect forward secrecy and mutual
//! authentication for real-time gaming applications.

use crate::error::{NetworkError, NetworkResult};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey as Ed25519PublicKey};
use ring::{constant_time, digest, hkdf, rand::SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use tracing::{info, warn};
use uuid::Uuid;
use x25519_dalek::{EphemeralSecret, PublicKey as X25519PublicKey};

/// Constant-time check for an all-zero X25519 DH output (RFC 7748 low-order point).
fn is_all_zero_secret(bytes: &[u8; 32]) -> bool {
    let mut acc = 0u8;
    for &b in bytes {
        acc |= b;
    }
    acc == 0
}

/// Derive a 32-byte AES-256-GCM session key from an X25519 shared secret via
/// HKDF-SHA256 bound to the handshake transcript (`session_id`, both nonces,
/// and both ephemeral public keys).
fn derive_hkdf_session_key(
    raw_shared: &[u8; 32],
    session_id: &Uuid,
    client_nonce: &[u8; 16],
    server_nonce: &[u8; 16],
    client_ephemeral_public: &[u8; 32],
    server_ephemeral_public: &[u8; 32],
) -> NetworkResult<[u8; 32]> {
    if is_all_zero_secret(raw_shared) {
        return Err(NetworkError::security(
            "rejected low-order X25519 public key (all-zero shared secret)",
        ));
    }
    let mut salt_bytes = [0u8; 48];
    salt_bytes[0..16].copy_from_slice(session_id.as_bytes());
    salt_bytes[16..32].copy_from_slice(client_nonce);
    salt_bytes[32..48].copy_from_slice(server_nonce);
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt_bytes);
    let prk = salt.extract(raw_shared);
    let info: [&[u8]; 3] = [
        b"cnc-generals-zh-2026-session-key-v1",
        client_ephemeral_public,
        server_ephemeral_public,
    ];
    let okm = prk
        .expand(&info, hkdf::HKDF_SHA256)
        .map_err(|_| NetworkError::security("HKDF expand failed"))?;
    let mut derived = [0u8; 32];
    okm.fill(&mut derived)
        .map_err(|_| NetworkError::security("HKDF fill failed"))?;
    Ok(derived)
}

/// Key exchange algorithm
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyExchangeAlgorithm {
    /// X25519 with Ed25519 signatures (recommended)
    X25519Ed25519,
    /// No key exchange - use pre-shared keys
    PreShared,
}

impl Default for KeyExchangeAlgorithm {
    fn default() -> Self {
        Self::X25519Ed25519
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
            algorithm: KeyExchangeAlgorithm::X25519Ed25519,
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
    /// Our ephemeral public key bytes (for HKDF transcript binding)
    local_ephemeral_public: Option<[u8; 32]>,
    /// Remote ephemeral public key
    remote_ephemeral_public: Option<X25519PublicKey>,
    /// Derived shared secret (HKDF-SHA256 output)
    shared_secret: Option<[u8; 32]>,
    /// Session nonce for uniqueness
    session_nonce: [u8; 16],
}

impl Drop for KeyExchangeSession {
    fn drop(&mut self) {
        if let Some(ref mut secret) = self.shared_secret {
            secret.fill(0);
            std::hint::black_box(secret);
        }
        self.session_nonce.fill(0);
        std::hint::black_box(&mut self.session_nonce);
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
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
        client_public_key: Vec<u8>, // X25519 public key
        client_identity: Vec<u8>,   // Ed25519 public key
        session_nonce: [u8; 16],
        signature: Vec<u8>, // Ed25519 signature
    },
    /// Respond to handshake
    Response {
        session_id: Uuid,
        server_public_key: Vec<u8>, // X25519 public key
        server_identity: Vec<u8>,   // Ed25519 public key
        session_nonce: [u8; 16],
        signature: Vec<u8>, // Ed25519 signature
    },
    /// Confirm key exchange completion
    Confirm {
        session_id: Uuid,
        confirmation_hash: Vec<u8>, // Hash of shared secret + session data
        signature: Vec<u8>,         // Ed25519 signature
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
    /// Trusted peer identities (peer_id -> Ed25519 public key)
    trusted_identities: HashMap<u8, Ed25519PublicKey>,
}

/// Secure key exchange provider
pub struct KeyExchangeProvider {
    /// Configuration
    config: KeyExchangeConfig,
    /// Our long-term identity keypair (Ed25519)
    identity_keypair: SigningKey,
    /// THREAD: sessions and trusted identities form one bundle. The provider is
    /// shared as `Arc<KeyExchangeProvider>` (owned by `SecurityManager`, itself
    /// shared across connection tasks), so handshake steps coming from different
    /// tasks are serialized here. Critical sections are synchronous; no guard is
    /// held across an `.await`.
    sessions: Mutex<KeyExchangeSessions>,
}

impl KeyExchangeProvider {
    /// Create new key exchange provider
    pub fn new() -> NetworkResult<Self> {
        Self::with_config(KeyExchangeConfig::default())
    }

    /// Create key exchange provider with configuration
    pub fn with_config(config: KeyExchangeConfig) -> NetworkResult<Self> {
        let rng = SystemRandom::new();

        // Generate long-term identity keypair
        let mut identity_seed = [0u8; 32];
        ring::rand::SecureRandom::fill(&rng, &mut identity_seed).map_err(|e| {
            NetworkError::security(format!("failed to generate identity seed: {:?}", e))
        })?;

        let identity_keypair = SigningKey::from_bytes(&identity_seed);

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
            sessions: Mutex::new(KeyExchangeSessions::default()),
        })
    }

    /// Get our identity public key
    pub fn get_identity_public_key(&self) -> Ed25519PublicKey {
        self.identity_keypair.verifying_key().clone()
    }

    fn lock_sessions(&self) -> MutexGuard<'_, KeyExchangeSessions> {
        self.sessions
            .lock()
            .expect("KeyExchangeProvider session lock poisoned")
    }

    /// Add trusted peer identity
    pub async fn add_trusted_identity(&self, peer_id: u8, public_key: Ed25519PublicKey) {
        let mut store = self.lock_sessions();
        store.trusted_identities.insert(peer_id, public_key);
        info!(
            "Added trusted identity for peer {}: {}",
            peer_id,
            hex::encode(public_key.as_bytes())
        );
    }

    /// Remove trusted peer identity
    pub async fn remove_trusted_identity(&self, peer_id: u8) -> bool {
        let mut store = self.lock_sessions();
        store.trusted_identities.remove(&peer_id).is_some()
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

        // Generate ephemeral keypair
        let ephemeral_secret =
            EphemeralSecret::random_from_rng(&mut rand::rand_core::UnwrapErr(rand::rngs::SysRng));
        let ephemeral_public = X25519PublicKey::from(&ephemeral_secret);

        session.ephemeral_secret = Some(ephemeral_secret);
        session.local_ephemeral_public = Some(*ephemeral_public.as_bytes());
        session.state = KeyExchangeState::HandshakeInitiated;
        session.update_activity();

        // Create signed initiate message
        let client_public_key = ephemeral_public.as_bytes().to_vec();
        let client_identity = self.identity_keypair.verifying_key().as_bytes().to_vec();
        let session_nonce = session.session_nonce;

        // Sign the handshake data
        let signature_data = self.create_initiate_signature_data(
            &session_id,
            &client_public_key,
            &client_identity,
            &session_nonce,
        )?;
        let signature = self
            .identity_keypair
            .sign(&signature_data)
            .to_bytes()
            .to_vec();

        // Store session
        {
            let mut store = self.lock_sessions();
            store.sessions.insert(session_id, session);
        }

        info!(
            "Initiated key exchange with peer {} (session: {})",
            peer_id, session_id
        );

        Ok(KeyExchangeMessage::Initiate {
            session_id,
            client_public_key,
            client_identity,
            session_nonce,
            signature,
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
        } = message
        {
            // Verify client identity
            let client_ed25519_public = Ed25519PublicKey::try_from(client_identity.as_slice())
                .map_err(|e| {
                    NetworkError::security(format!("invalid client identity key: {:?}", e))
                })?;

            // Check if client is trusted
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
            }

            // Verify signature
            let signature_data = self.create_initiate_signature_data(
                &session_id,
                &client_public_key,
                &client_identity,
                &session_nonce,
            )?;
            let signature = Signature::try_from(signature.as_slice())
                .map_err(|e| NetworkError::security(format!("invalid signature: {:?}", e)))?;

            client_ed25519_public
                .verify(&signature_data, &signature)
                .map_err(|e| {
                    NetworkError::security(format!("signature verification failed: {}", e))
                })?;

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
            session.update_activity();

            // Store client's ephemeral public key
            let client_ephemeral_bytes = <[u8; 32]>::try_from(client_public_key.as_slice())
                .map_err(|_| NetworkError::security("invalid client public key length"))?;
            let client_ephemeral_public = X25519PublicKey::from(client_ephemeral_bytes);
            session.remote_ephemeral_public = Some(client_ephemeral_public);

            // Generate our ephemeral keypair
            let ephemeral_secret =
                EphemeralSecret::random_from_rng(&mut rand::rand_core::UnwrapErr(rand::rngs::SysRng));
            let ephemeral_public = X25519PublicKey::from(&ephemeral_secret);
            let server_ephemeral_bytes = *ephemeral_public.as_bytes();
            session.local_ephemeral_public = Some(server_ephemeral_bytes);

            // Derive HKDF-SHA256 session key bound to the full handshake transcript
            let raw_shared = ephemeral_secret.diffie_hellman(&client_ephemeral_public);
            let derived_key = derive_hkdf_session_key(
                raw_shared.as_bytes(),
                &session_id,
                &session_nonce,
                &session.session_nonce,
                &client_ephemeral_bytes,
                &server_ephemeral_bytes,
            )?;
            session.shared_secret = Some(derived_key);
            // Note: ephemeral secret is consumed and not stored for security

            // Create response message
            let server_public_key = ephemeral_public.as_bytes().to_vec();
            let server_identity = self.identity_keypair.verifying_key().as_bytes().to_vec();
            let server_nonce = session.session_nonce;

            // Sign response
            let response_signature_data = self.create_response_signature_data(
                &session_id,
                &server_public_key,
                &server_identity,
                &server_nonce,
            )?;
            let response_signature = self
                .identity_keypair
                .sign(&response_signature_data)
                .to_bytes()
                .to_vec();

            // Store session
            {
                let mut store = self.lock_sessions();
                store.sessions.insert(session_id, session);
            }

            info!(
                "Responded to key exchange from peer {} (session: {})",
                peer_id, session_id
            );

            Ok(KeyExchangeMessage::Response {
                session_id,
                server_public_key,
                server_identity,
                session_nonce: server_nonce,
                signature: response_signature,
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
        } = message
        {
            // Verify server identity
            let server_ed25519_public = Ed25519PublicKey::try_from(server_identity.as_slice())
                .map_err(|e| {
                    NetworkError::security(format!("invalid server identity key: {:?}", e))
                })?;

            let mut store = self.lock_sessions();

            // Look up the session and its trusted identity up front so the mutable
            // session borrow below does not overlap the identity lookup.
            let (session_peer_id, trusted_key) = {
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

            // Verify signature
            let signature_data = self.create_response_signature_data(
                &session_id,
                &server_public_key,
                &server_identity,
                &session_nonce,
            )?;
            let signature = Signature::try_from(signature.as_slice())
                .map_err(|e| NetworkError::security(format!("invalid signature: {:?}", e)))?;

            server_ed25519_public
                .verify(&signature_data, &signature)
                .map_err(|e| {
                    NetworkError::security(format!("signature verification failed: {}", e))
                })?;

            // Derive HKDF-SHA256 session key bound to the full handshake transcript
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

            let raw_shared = ephemeral_secret.diffie_hellman(&server_ephemeral_public);
            let derived_key = derive_hkdf_session_key(
                raw_shared.as_bytes(),
                &session_id,
                &session.session_nonce,
                &session_nonce,
                &client_ephemeral_bytes,
                &server_ephemeral_bytes,
            )?;
            session.shared_secret = Some(derived_key);
            session.remote_ephemeral_public = Some(server_ephemeral_public);
            session.state = KeyExchangeState::Completed;
            session.update_activity();

            // Create confirmation message
            let confirmation_hash =
                self.create_confirmation_hash(&session_id, &derived_key)?;
            let confirm_signature_data =
                self.create_confirm_signature_data(&session_id, &confirmation_hash)?;
            let confirm_signature = self
                .identity_keypair
                .sign(&confirm_signature_data)
                .to_bytes()
                .to_vec();

            info!(
                "Completed key exchange with server (session: {})",
                session_id
            );

            Ok(KeyExchangeMessage::Confirm {
                session_id,
                confirmation_hash,
                signature: confirm_signature,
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
        } = message
        {
            let mut store = self.lock_sessions();

            // Resolve the client identity first (immutable lookups) so the mutable
            // session borrow below does not overlap the trusted-identities map.
            let client_identity = {
                let session = store
                    .sessions
                    .get(&session_id)
                    .ok_or_else(|| NetworkError::security("unknown session"))?;

                if session.state != KeyExchangeState::HandshakeResponse {
                    return Err(NetworkError::security("invalid session state for confirm"));
                }

                store.trusted_identities.get(&session.peer_id).cloned()
            }
            .ok_or_else(|| NetworkError::security("unknown client identity"))?;

            let session = store
                .sessions
                .get_mut(&session_id)
                .ok_or_else(|| NetworkError::security("unknown session"))?;

            // Verify signature
            let signature_data =
                self.create_confirm_signature_data(&session_id, &confirmation_hash)?;
            let signature = Signature::try_from(signature.as_slice())
                .map_err(|e| NetworkError::security(format!("invalid signature: {:?}", e)))?;

            client_identity
                .verify(&signature_data, &signature)
                .map_err(|e| {
                    NetworkError::security(format!("signature verification failed: {}", e))
                })?;

            // Verify confirmation hash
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
    ) -> NetworkResult<Vec<u8>> {
        let mut data = Vec::new();
        data.extend_from_slice(b"INITIATE");
        data.extend_from_slice(session_id.as_bytes());
        data.extend_from_slice(client_public_key);
        data.extend_from_slice(client_identity);
        data.extend_from_slice(session_nonce);
        Ok(data)
    }

    /// Create signature data for response message
    fn create_response_signature_data(
        &self,
        session_id: &Uuid,
        server_public_key: &[u8],
        server_identity: &[u8],
        session_nonce: &[u8; 16],
    ) -> NetworkResult<Vec<u8>> {
        let mut data = Vec::new();
        data.extend_from_slice(b"RESPONSE");
        data.extend_from_slice(session_id.as_bytes());
        data.extend_from_slice(server_public_key);
        data.extend_from_slice(server_identity);
        data.extend_from_slice(session_nonce);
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
        assert_eq!(stats.algorithm, KeyExchangeAlgorithm::X25519Ed25519);
        assert_eq!(stats.total_sessions, 0);
    }

    #[tokio::test]
    async fn test_complete_key_exchange() {
        // Setup client and server
        let client_provider = KeyExchangeProvider::new().unwrap();
        let server_provider = KeyExchangeProvider::new().unwrap();

        // Exchange identity keys
        let client_identity = client_provider.get_identity_public_key();
        let server_identity = server_provider.get_identity_public_key();

        client_provider
            .add_trusted_identity(1, server_identity)
            .await;
        server_provider
            .add_trusted_identity(0, client_identity)
            .await;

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

        // Both should have completed sessions
        let client_stats = client_provider.get_stats().await;
        let server_stats = server_provider.get_stats().await;

        assert!(
            client_stats
                .state_counts
                .get(&KeyExchangeState::Completed)
                .unwrap_or(&0)
                > &0
        );
        assert!(
            server_stats
                .state_counts
                .get(&KeyExchangeState::Completed)
                .unwrap_or(&0)
                > &0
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
            &Uuid::new_v4(),
            &[1u8; 16],
            &[2u8; 16],
            &[3u8; 32],
            &[4u8; 32],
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
            "HKDF-SHA256 derived keys must match on both peers"
        );
    }
}
