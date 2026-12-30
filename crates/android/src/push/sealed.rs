//! What a server writes to this phone, which whoever delivers it cannot read (RFC 8291, in the
//! content coding of RFC 8188). The other side of it is `crates/services/src/push/crypto.rs`.

use aes_gcm::{Aes128Gcm, KeyInit as _, Nonce, aead::Aead as _};
use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use p256::{PublicKey, SecretKey};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use veyvox_client::api::PushKeys;

const AUTH_LENGTH: usize = 16;
const SALT_LENGTH: usize = 16;
const NONCE_LENGTH: usize = 12;
/// The salt, the size of a record, and the length of the key that follows.
const HEAD_LENGTH: usize = SALT_LENGTH + 4 + 1;
/// Written after the last record. Everything after it is there to hide the length.
const LAST_RECORD: u8 = 2;

/// The keys of this phone for one server, as they are kept.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Keys {
    private: String,
    auth: String,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Keys")
    }
}

impl Keys {
    pub(crate) fn generate() -> Self {
        Self {
            private: encode(&new_secret().to_bytes()),
            auth: encode(&rand::random::<[u8; AUTH_LENGTH]>()),
        }
    }

    /// What the server has to know. `None` if they were not kept well.
    pub(crate) fn shared(&self) -> Option<PushKeys> {
        Some(PushKeys {
            p256dh: encode(&self.private()?.public_key().to_sec1_bytes()),
            auth: self.auth.clone(),
        })
    }

    fn private(&self) -> Option<SecretKey> {
        SecretKey::from_slice(&decode(&self.private)?).ok()
    }

    /// Reads a message, which is always one record. `None` if it is not from somebody who knows
    /// these keys.
    pub(crate) fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let (head, rest) = sealed.split_at_checked(HEAD_LENGTH)?;
        let (salt, [.., key_length]) = head.split_at(SALT_LENGTH) else {
            return None;
        };
        let (their_key, record) = rest.split_at_checked((*key_length).into())?;
        let their_public = PublicKey::from_sec1_bytes(their_key).ok()?;

        let private = self.private()?;
        let shared = private.diffie_hellman(&their_public);
        let info = [
            b"WebPush: info\0".as_slice(),
            &private.public_key().to_sec1_bytes(),
            their_key,
        ]
        .concat();
        let input: [u8; 32] = derive(&decode(&self.auth)?, shared.raw_secret_bytes(), &info)?;
        let key: [u8; 16] = derive(salt, &input, b"Content-Encoding: aes128gcm\0")?;
        let nonce: [u8; NONCE_LENGTH] = derive(salt, &input, b"Content-Encoding: nonce\0")?;

        let mut text = Aes128Gcm::new(&key.into())
            .decrypt(&Nonce::from(nonce), record)
            .ok()?;
        let end = text.iter().rposition(|byte| *byte != 0)?;
        (text[end] == LAST_RECORD).then(|| {
            text.truncate(end);
            text
        })
    }
}

fn derive<T: Default + AsMut<[u8]>>(salt: &[u8], input: &[u8], info: &[u8]) -> Option<T> {
    let mut output = T::default();
    Hkdf::<Sha256>::new(Some(salt), input)
        .expand(info, output.as_mut())
        .ok()?;
    Some(output)
}

/// A private key. Nearly every 32 bytes are one.
fn new_secret() -> SecretKey {
    loop {
        if let Ok(secret) = SecretKey::from_slice(&rand::random::<[u8; 32]>()) {
            return secret;
        }
    }
}

pub(crate) fn encode(bytes: &[u8]) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

fn decode(text: &str) -> Option<Vec<u8>> {
    BASE64_URL_SAFE_NO_PAD.decode(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example of RFC 8291, section 5.
    fn example() -> (Keys, Vec<u8>) {
        let keys = Keys {
            private: "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94".to_owned(),
            auth: "BTBZMqHH6r4Tts7J_aSIgg".to_owned(), // gitleaks:allow
        };
        let sealed = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6Tlz\
             AC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";
        (keys, decode(sealed).unwrap())
    }

    #[test]
    fn a_message_is_read_as_in_the_example_of_the_standard() {
        let (keys, sealed) = example();

        let text = keys.open(&sealed).unwrap();

        assert_eq!(text, b"When I grow up, I want to be a watermelon");
        assert_eq!(
            keys.shared().unwrap().p256dh,
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"
        );
    }

    #[test]
    fn a_message_for_somebody_else_or_a_changed_one_is_not_read() {
        let (keys, sealed) = example();

        assert_eq!(Keys::generate().open(&sealed), None);
        for at in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            // The size of a record says nothing where there is only one.
            if !(SALT_LENGTH..SALT_LENGTH + 4).contains(&at) {
                assert_eq!(keys.open(&changed), None, "byte {at}");
            }
            assert_eq!(keys.open(&sealed[..at]), None, "{at} bytes");
        }
    }

    #[test]
    fn new_keys_are_as_long_as_a_server_wants_them() {
        let shared = Keys::generate().shared().unwrap();

        assert_eq!(decode(&shared.p256dh).unwrap().len(), 65);
        assert_eq!(decode(&shared.auth).unwrap().len(), AUTH_LENGTH);
    }
}
