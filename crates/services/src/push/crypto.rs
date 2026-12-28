//! What a push service must not read, and how it knows that this server sent it.
//!
//! A notification is encrypted for one browser (RFC 8291, in the content coding of
//! RFC 8188), and the request is signed with the key the browser subscribed with
//! (VAPID, RFC 8292).

use aes_gcm::{Aes128Gcm, KeyInit as _, Nonce, aead::Aead as _};
use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use p256::{
    PublicKey, SecretKey,
    ecdsa::{Signature, SigningKey, signature::Signer as _},
};
use serde_json::json;
use sha2::Sha256;

/// Bytes of a public key: a point that is not compressed.
const PUBLIC_LENGTH: usize = 65;
const AUTH_LENGTH: usize = 16;
const SALT_LENGTH: usize = 16;
const NONCE_LENGTH: usize = 12;
/// The longest record. A notification is one, and services take no more than this.
const RECORD_SIZE: u32 = 4096;
/// Written after the last record.
const LAST_RECORD: u8 = 2;
/// How long a signature is good for: less than the day that services allow.
const SIGNATURE_SECONDS: i64 = 12 * 60 * 60;

/// The keys of this server. Every browser is bound to the ones it subscribed with, so
/// there is one pair for as long as the instance exists.
pub(super) struct ServerKeys {
    signing: SigningKey,
    public: String,
}

impl ServerKeys {
    /// New ones, as they are stored: the public key and the private key.
    pub(super) fn generate() -> (String, String) {
        let private = new_secret();
        (
            encode(&private.public_key().to_sec1_bytes()),
            encode(&private.to_bytes()),
        )
    }

    /// The stored ones, if they are a pair.
    pub(super) fn read(public: &str, private: &str) -> Option<Self> {
        let secret = SecretKey::from_slice(&decode(private)?).ok()?;
        let is_pair = *secret.public_key().to_sec1_bytes() == *decode(public)?;
        is_pair.then(|| Self {
            signing: secret.into(),
            public: public.to_owned(),
        })
    }

    /// Says to a push service at `audience` that this server sends the request and how
    /// `subject` can be reached. `now` is in seconds.
    pub(super) fn authorization(&self, audience: &str, subject: &str, now: i64) -> String {
        let claims = json!({ "aud": audience, "exp": now + SIGNATURE_SECONDS, "sub": subject });
        let signed = to_be_signed(&claims.to_string());
        let signature: Signature = self.signing.sign(signed.as_bytes());

        let signature = encode(&signature.to_bytes());
        format!("vapid t={signed}.{signature}, k={}", self.public)
    }
}

fn to_be_signed(claims: &str) -> String {
    let header = encode(br#"{"typ":"JWT","alg":"ES256"}"#);
    format!("{header}.{}", encode(claims.as_bytes()))
}

/// The keys of a browser, for one subscription.
pub(super) struct BrowserKeys {
    public: PublicKey,
    auth: [u8; AUTH_LENGTH],
}

/// Which key of a browser is not one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WrongKey {
    Public,
    Auth,
}

impl BrowserKeys {
    pub(super) fn read(public: &str, auth: &str) -> Result<Self, WrongKey> {
        let public = decode(public)
            .filter(|bytes| bytes.len() == PUBLIC_LENGTH)
            .and_then(|bytes| PublicKey::from_sec1_bytes(&bytes).ok())
            .ok_or(WrongKey::Public)?;
        let auth = decode(auth)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(WrongKey::Auth)?;
        Ok(Self { public, auth })
    }

    /// Encrypts a text that only this browser can read, or `None` if it is too long.
    pub(super) fn seal(&self, text: &[u8]) -> Option<Vec<u8>> {
        self.seal_with(text, &new_secret(), rand::random())
    }

    /// `secret` and `salt` must never be used for a second text.
    fn seal_with(
        &self,
        text: &[u8],
        secret: &SecretKey,
        salt: [u8; SALT_LENGTH],
    ) -> Option<Vec<u8>> {
        let own_public = secret.public_key().to_sec1_bytes();
        let shared = secret.diffie_hellman(&self.public);
        let info = [
            b"WebPush: info\0".as_slice(),
            &self.public.to_sec1_bytes(),
            &own_public,
        ]
        .concat();
        let input: [u8; 32] = derive(&self.auth, shared.raw_secret_bytes(), &info)?;
        let key: [u8; 16] = derive(&salt, &input, b"Content-Encoding: aes128gcm\0")?;
        let nonce: [u8; NONCE_LENGTH] = derive(&salt, &input, b"Content-Encoding: nonce\0")?;

        let mut sealed = Vec::with_capacity(text.len() + 128);
        sealed.extend(salt);
        sealed.extend(RECORD_SIZE.to_be_bytes());
        sealed.push(u8::try_from(own_public.len()).ok()?);
        sealed.extend(&*own_public);

        let record = [text, &[LAST_RECORD]].concat();
        let encrypted = Aes128Gcm::new(&key.into())
            .encrypt(&Nonce::from(nonce), record.as_slice())
            .ok()?;
        sealed.extend(encrypted);
        (sealed.len() <= RECORD_SIZE as usize).then_some(sealed)
    }
}

fn derive<const LENGTH: usize>(salt: &[u8], input: &[u8], info: &[u8]) -> Option<[u8; LENGTH]> {
    let mut output = [0; LENGTH];
    Hkdf::<Sha256>::new(Some(salt), input)
        .expand(info, &mut output)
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

fn encode(bytes: &[u8]) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

fn decode(text: &str) -> Option<Vec<u8>> {
    BASE64_URL_SAFE_NO_PAD.decode(text).ok()
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::{VerifyingKey, signature::Verifier as _};

    use super::*;

    /// The example of RFC 8291, section 5 and appendix A.
    #[test]
    fn a_text_is_encrypted_as_in_the_example_of_the_standard() {
        let browser = BrowserKeys::read(
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "BTBZMqHH6r4Tts7J_aSIgg",
        );
        let browser = browser.unwrap_or_else(|key| panic!("{key:?}"));
        let secret = decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw").unwrap();
        let salt = decode("DGv6ra1nlYgDCS1FRnbzlw").unwrap();

        let sealed = browser.seal_with(
            b"When I grow up, I want to be a watermelon",
            &SecretKey::from_slice(&secret).unwrap(),
            salt.try_into().unwrap(),
        );

        assert_eq!(
            encode(&sealed.unwrap()),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6Tlz\
             AC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    /// The example of RFC 8292, section 2.4.
    #[test]
    fn a_request_is_signed_as_in_the_example_of_the_standard() {
        const SIGNED: &str = "eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiJ9.\
            eyJhdWQiOiJodHRwczovL3B1c2guZXhhbXBsZS5uZXQiLCJleHAiOjE0NTM1MjM3NjgsInN1YiI6Im1haWx0bzpwdXNoQGV4YW1wbGUuY29tIn0";
        const SIGNATURE: &str = "i3CYb7t4xfxCDquptFOepC9GAu_HLGkMlMuCGSK2rpiUfnK9ojFwDXb1JrErtmysazNjjvW2L9OkSSHzvoD1oA";
        const PUBLIC: &str = "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs";
        let claims = r#"{"aud":"https://push.example.net","exp":1453523768,"sub":"mailto:push@example.com"}"#;

        assert_eq!(to_be_signed(claims), SIGNED);
        let key = VerifyingKey::from_sec1_bytes(&decode(PUBLIC).unwrap()).unwrap();
        let signature = Signature::from_slice(&decode(SIGNATURE).unwrap()).unwrap();
        key.verify(SIGNED.as_bytes(), &signature).unwrap();
    }

    #[test]
    fn a_signature_belongs_to_the_public_key_beside_it() {
        let (public, private) = ServerKeys::generate();
        let keys = ServerKeys::read(&public, &private).unwrap();

        let written = keys.authorization("https://push.example.net", "mailto:push@example.com", 5);

        let (token, key) = written
            .strip_prefix("vapid t=")
            .and_then(|rest| rest.split_once(", k="))
            .unwrap();
        assert_eq!(key, public);
        let (signed, signature) = token.rsplit_once('.').unwrap();
        let claims = signed.split_once('.').unwrap().1;
        assert_eq!(
            decode(claims).unwrap(),
            br#"{"aud":"https://push.example.net","exp":43205,"sub":"mailto:push@example.com"}"#
        );
        let key = VerifyingKey::from_sec1_bytes(&decode(&public).unwrap()).unwrap();
        let signature = Signature::from_slice(&decode(signature).unwrap()).unwrap();
        key.verify(signed.as_bytes(), &signature).unwrap();
    }

    #[test]
    fn keys_that_are_no_pair_are_not_used() {
        let ((public, private), (other, _)) = (ServerKeys::generate(), ServerKeys::generate());

        assert!(ServerKeys::read(&public, &private).is_some());
        assert!(ServerKeys::read(&other, &private).is_none());
        assert!(ServerKeys::read(&public, "x").is_none());
    }

    #[test]
    fn a_key_of_a_browser_has_its_length_and_is_a_point() {
        let (public, _) = ServerKeys::generate();
        let auth = encode(&[1; 16]);
        let wrong = |public: &str, auth: &str| BrowserKeys::read(public, auth).err();

        assert_eq!(wrong(&public, &auth), None);
        assert_eq!(wrong(&encode(&[4; 65]), &auth), Some(WrongKey::Public));
        assert_eq!(wrong(&auth, &auth), Some(WrongKey::Public));
        assert_eq!(wrong(&public, "short"), Some(WrongKey::Auth));
    }

    #[test]
    fn what_no_service_takes_is_not_encrypted() {
        let (public, _) = ServerKeys::generate();
        let browser = BrowserKeys::read(&public, &encode(&[1; 16])).ok().unwrap();

        assert!(browser.seal(&[0; 3900]).is_some());
        assert!(browser.seal(&[0; 4096]).is_none());
    }
}
