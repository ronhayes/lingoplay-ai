//! Ed25519 signatures: what the app's updates and the game pages scripts delivered in layout
//! updates are signed with (the private key exists only as a secret of the release workflow).

use anyhow::{Result, anyhow};

/// Ed25519 public key that upstream page scripts are signed with (base64 of the 32 raw bytes).
pub const PUBLIC_KEY: &str = "kQ2qBATJSRXwW3PtomkxkIUplaHqPHwoq+z3zJjTpWk=";

/// Ed25519 public key for LingoPlay AI release files. Only our own release workflow has the
/// matching private key (GitHub secret UPDATE_SIGNING_KEY), so an upstream release cannot pass
/// as an update to this fork. Page scripts keep the upstream key above.
pub const UPDATER_PUBLIC_KEY: &str = "+SuUKENBdJyBugsyWTMSwlJjG/H9HZK0Kqa7KuuxA+I=";

/// Does `sig_b64` (base64 Ed25519 signature) sign `data` with `pub_b64`?
pub fn verify(data: &[u8], sig_b64: &str, pub_b64: &str) -> Result<()> {
    use base64::Engine;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    let b64 = base64::engine::general_purpose::STANDARD;
    let key: [u8; 32] = b64.decode(pub_b64.trim())?.try_into().map_err(|_| anyhow!("bad public key"))?;
    let sig: [u8; 64] = b64.decode(sig_b64.trim())?.try_into().map_err(|_| anyhow!("bad signature"))?;
    VerifyingKey::from_bytes(&key)?.verify(data, &Signature::from_bytes(&sig)).map_err(|_| anyhow!("the signature does not match"))
}

/// Verify an artifact with an explicit purpose domain.  A signature for one
/// artifact class cannot be replayed as another class.
pub fn verify_domain(domain: &[u8], data: &[u8], sig_b64: &str, pub_b64: &str) -> Result<()> {
    let mut signed = Vec::with_capacity(domain.len() + 1 + data.len());
    signed.extend_from_slice(domain);
    signed.push(0);
    signed.extend_from_slice(data);
    verify(&signed, sig_b64, pub_b64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn domain_separation_rejects_another_artifact_class() {
        use base64::Engine;
        let key = SigningKey::from_bytes(&[7; 32]);
        let b64 = base64::engine::general_purpose::STANDARD;
        let public = b64.encode(key.verifying_key().to_bytes());
        let mut signed = b"catalog-v1\0".to_vec();
        signed.extend_from_slice(b"payload");
        let sig = b64.encode(key.sign(&signed).to_bytes());
        assert!(verify_domain(b"catalog-v1", b"payload", &sig, &public).is_ok());
        assert!(verify_domain(b"layout-v1", b"payload", &sig, &public).is_err());
    }
}
