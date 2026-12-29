//! Who made a release.

use std::{fmt, str::FromStr};

use base64::prelude::*;
use ring::{
    rand::SystemRandom,
    signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey},
};

/// What a signature is made for, before what is signed. A signature for anything else that
/// this key signs one day is none for a release.
const PURPOSE: &[u8] = b"veyvox-update-1\n";

/// Why a release is not to be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Forged {
    /// It is not signed by the owner of the key.
    #[error("the signature of the release is not right")]
    Signature,
    /// It is, but it is no list that this version of the app understands.
    #[error("the list of the release cannot be read")]
    List,
}

/// Why something is no key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("it is no key for releases")]
pub struct Unusable;

/// The public key of who makes the releases, an Ed25519 key in base64.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key([u8; 32]);

impl Key {
    /// Whether the owner of the key signed this.
    ///
    /// # Errors
    ///
    /// [`Forged::Signature`] if not.
    pub fn check(&self, signed: &[u8], signature: &str) -> Result<(), Forged> {
        let signature = BASE64_STANDARD
            .decode(signature.trim_ascii())
            .map_err(|_| Forged::Signature)?;
        UnparsedPublicKey::new(&ED25519, &self.0)
            .verify(&with_purpose(signed), &signature)
            .map_err(|_| Forged::Signature)
    }
}

impl FromStr for Key {
    type Err = Unusable;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes = BASE64_STANDARD
            .decode(text.trim_ascii())
            .map_err(|_| Unusable)?;
        bytes.try_into().map(Self).map_err(|_| Unusable)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&BASE64_STANDARD.encode(self.0))
    }
}

/// The private key. Only what makes releases has it.
pub struct Signer {
    pair: Ed25519KeyPair,
    secret: Vec<u8>,
}

impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Signer").finish_non_exhaustive()
    }
}

impl Signer {
    /// A new one.
    ///
    /// # Errors
    ///
    /// [`Unusable`] if the system has no random numbers.
    pub fn generate() -> Result<Self, Unusable> {
        let secret = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| Unusable)?;
        Self::of(secret.as_ref().to_vec())
    }

    /// The one that was written down with [`Self::secret`].
    ///
    /// # Errors
    ///
    /// [`Unusable`] if it is another text.
    pub fn read(secret: &str) -> Result<Self, Unusable> {
        let secret = BASE64_STANDARD
            .decode(secret.trim_ascii())
            .map_err(|_| Unusable)?;
        Self::of(secret)
    }

    fn of(secret: Vec<u8>) -> Result<Self, Unusable> {
        let pair = Ed25519KeyPair::from_pkcs8(&secret).map_err(|_| Unusable)?;
        Ok(Self { pair, secret })
    }

    /// What has to stay secret, PKCS #8 in base64.
    #[must_use]
    pub fn secret(&self) -> String {
        BASE64_STANDARD.encode(&self.secret)
    }

    /// The key that everybody may know.
    #[must_use]
    pub fn key(&self) -> Key {
        let mut key = [0; 32];
        key.copy_from_slice(self.pair.public_key().as_ref());
        Key(key)
    }

    /// The signature under something, in base64.
    #[must_use]
    pub fn sign(&self, what: &[u8]) -> String {
        BASE64_STANDARD.encode(self.pair.sign(&with_purpose(what)))
    }
}

fn with_purpose(what: &[u8]) -> Vec<u8> {
    [PURPOSE, what].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_owner_of_the_key_can_sign() {
        let (signer, other) = (Signer::generate().unwrap(), Signer::generate().unwrap());
        let signature = signer.sign(b"a list");

        assert_eq!(signer.key().check(b"a list", &signature), Ok(()));
        let refused = Err(Forged::Signature);
        assert_eq!(signer.key().check(b"another", &signature), refused);
        assert_eq!(other.key().check(b"a list", &signature), refused);
        assert_eq!(signer.key().check(b"a list", "no base64"), refused);
        assert_eq!(signer.key().check(b"a list", ""), refused);
    }

    #[test]
    fn a_signature_for_something_else_does_not_count() {
        let signer = Signer::generate().unwrap();
        let bare = BASE64_STANDARD.encode(signer.pair.sign(b"a list"));
        assert_eq!(signer.key().check(b"a list", &bare), Err(Forged::Signature));
    }

    #[test]
    fn keys_can_be_written_down() {
        let signer = Signer::generate().unwrap();
        let again = Signer::read(&format!("{}\n", signer.secret())).unwrap();
        assert_eq!(again.key(), signer.key());
        assert_eq!(signer.key().to_string().parse(), Ok(signer.key()));
        assert_eq!("c2hvcnQ=".parse::<Key>(), Err(Unusable));
        assert!(Signer::read("c2hvcnQ=").is_err());
    }

    #[test]
    fn the_secret_is_never_printed() {
        let signer = Signer::generate().unwrap();
        assert_eq!(format!("{signer:?}"), "Signer(..)");
    }
}
