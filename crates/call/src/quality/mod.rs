//! How good something is sent: what was chosen, what the server allows, and what the
//! computer and the connection can keep up with.

mod camera;
mod effort;
mod governor;
mod limits;
mod screen;
mod sound;
mod strain;
mod uplink;

pub use camera::{CameraChoice, camera_outgoing, camera_plan};
pub use effort::Effort;
pub use governor::{Governor, Strain};
pub use limits::{CapturePlan, default_limits};
pub use screen::{
    ScreenChoice, ScreenCodec, ScreenMode, ScreenPlan, screen_audio_outgoing, screen_outgoing,
    screen_plan, step_count,
};
pub use sound::{VOICE_KBPS, microphone_layer, microphone_outgoing};
pub use strain::{Load, strain};
pub use uplink::ShareLimit;
