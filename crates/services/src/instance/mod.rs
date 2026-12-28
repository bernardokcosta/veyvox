//! The instance itself: what it is called, what its admins decided for everybody, and
//! which version runs.

mod camera;
mod cleanup;
mod general;
pub mod info;
mod numbers;
mod streaming;
pub mod updates;

pub use camera::{CameraLimits, CameraMode, ChangeCamera};
pub use cleanup::CleanupSettings;
pub use general::{ChangeInstance, InstanceSettings};
pub use info::InstanceInfo;
pub use streaming::{ChangeStreaming, Resolution, StreamingLimits};

/// Heights a picture can be limited to.
pub const RESOLUTIONS: &[i64] = &[540, 720, 1080, 1440, 2160];
/// Pictures per second it can be limited to.
pub const FRAMERATES: &[i64] = &[30, 45, 60, 75, 90, 120];
