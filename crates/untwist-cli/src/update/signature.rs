use ring::signature::{UnparsedPublicKey, ED25519};

pub const SIGNATURE_SUFFIX: &str = ".sha256.sig";
pub const KEY_BYTES: usize = 32;
const SIGNATURE_BYTES: usize = 64;
const RELEASE_KEY: &str = include_str!("../../release-key.pub");

pub type Key = [u8; KEY_BYTES];

pub fn parse_key(text: &str) -> Option<Key> {
    let text = text.trim();
    if text.len() != KEY_BYTES * 2 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut key = [0u8; KEY_BYTES];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(key)
}

pub fn release_key() -> Option<Key> {
    parse_key(RELEASE_KEY)
}

pub fn verify(key: &Key, message: &[u8], signature: &[u8], name: &str) -> Result<(), String> {
    let refused = || {
        format!(
            "the signature of {name} does not match the release signing key built into this \
             binary; nothing was installed"
        )
    };
    if signature.len() != SIGNATURE_BYTES {
        return Err(refused());
    }
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message, signature)
        .map_err(|_| refused())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub fn pair(seed: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
    }

    pub fn public(pair: &Ed25519KeyPair) -> Key {
        pair.public_key().as_ref().try_into().unwrap()
    }

    #[test]
    fn the_committed_release_key_is_empty_or_one_ed25519_key_in_hex() {
        assert!(RELEASE_KEY.trim().is_empty() || release_key().is_some());
    }

    #[test]
    fn a_key_is_64_hex_digits() {
        let hex = "0f".repeat(32);
        assert_eq!(parse_key(&format!("{hex}\n")), Some([0x0f; 32]));
        assert_eq!(parse_key(&hex[..62]), None);
        assert_eq!(parse_key(&"zz".repeat(32)), None);
        assert_eq!(parse_key(""), None);
    }

    #[test]
    fn only_a_signature_by_the_key_over_the_same_bytes_passes() {
        let signer = pair(7);
        let key = public(&signer);
        let message = b"abc  untwist-v9.0.0-x.tar.gz\n";
        let signature = signer.sign(message);

        assert!(verify(&key, message, signature.as_ref(), "x").is_ok());
        let other = b"abd  untwist-v9.0.0-x.tar.gz\n";
        assert!(verify(&key, other, signature.as_ref(), "x").is_err());
        let stranger = pair(8).sign(message);
        assert!(verify(&key, message, stranger.as_ref(), "x").is_err());
        assert!(verify(&key, message, &signature.as_ref()[..63], "x").is_err());
    }
}
