//! Sounds of spaces: read from any file the browser can play, and kept so that calls can
//! play them.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use veyvox_client::files::Outbound;
use veyvox_protocol::soundboard::SOUND_RATE;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{AudioBuffer, OfflineAudioContext, Url, js_sys::Uint8Array};

use super::{done, files};

/// The most samples of a file, over all its channels, which takes 200 MB.
const MOST_SAMPLES: usize = 50_000_000;

/// Those that were heard since the page was opened, by name. Their files are kept by the
/// browser.
#[derive(Default)]
pub(super) struct Sounds(RefCell<HashMap<String, String>>);

impl Sounds {
    pub(super) fn kept(&self, name: &str) -> Option<String> {
        self.0.borrow().get(name).cloned()
    }

    pub(super) fn keep(&self, name: &str, file: &[u8]) -> Option<String> {
        let file = files::blob_of(file, "audio/wav").ok()?;
        let address = Url::create_object_url_with_blob(&file).ok()?;
        let before = self.0.borrow_mut().insert(name.to_owned(), address.clone());
        if let Some(before) = before {
            let _ = Url::revoke_object_url(&before);
        }
        Some(address)
    }
}

/// Every sample of a file, with one channel. `None` if it is no sound or too long.
pub(super) async fn samples(file: Outbound) -> Option<Rc<[f32]>> {
    let file = files::read(file).await?;
    mixed(&file).await.ok().flatten().map(Rc::from)
}

async fn mixed(file: &[u8]) -> Result<Option<Vec<f32>>, JsValue> {
    // It is not to be played: the context only says which rate the samples get.
    let context =
        OfflineAudioContext::new_with_number_of_channels_and_length_and_sample_rate(1, 1, RATE)?;
    let file = Uint8Array::from(file).buffer();
    let sound: AudioBuffer = done(context.decode_audio_data(&file)?).await?.dyn_into()?;
    let (channels, length) = (sound.number_of_channels(), sound.length() as usize);
    if length.saturating_mul(channels as usize) > MOST_SAMPLES || channels == 0 {
        return Ok(None);
    }
    let mut mixed = vec![0.0; length];
    #[expect(clippy::cast_precision_loss, reason = "there are only a few")]
    let part = 1.0 / channels as f32;
    for channel in 0..channels {
        let channel = sound.get_channel_data(channel)?;
        for (sum, sample) in mixed.iter_mut().zip(channel) {
            *sum += sample * part;
        }
    }
    Ok(Some(mixed))
}

#[expect(clippy::cast_precision_loss, reason = "a rate is exact as this too")]
const RATE: f32 = SOUND_RATE as f32;
