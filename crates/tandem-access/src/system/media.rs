//! The camera and the microphone, through AVFoundation.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
};

use super::Reply;
use crate::State;

/// Which device.
#[derive(Debug, Clone, Copy)]
pub(super) enum Kind {
    /// The camera.
    Video,
    /// The microphone.
    Audio,
}

fn media_type(kind: Kind) -> Option<&'static AVMediaType> {
    // SAFETY: framework constants, read once they are linked.
    unsafe {
        match kind {
            Kind::Video => AVMediaTypeVideo,
            Kind::Audio => AVMediaTypeAudio,
        }
    }
}

/// Where access to the device stands.
pub(super) fn state(kind: Kind) -> State {
    let Some(media) = media_type(kind) else {
        return State::Unavailable;
    };
    // SAFETY: `media` is video or audio, the only types the call takes.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) };
    match status {
        AVAuthorizationStatus::NotDetermined => State::NotAsked,
        AVAuthorizationStatus::Authorized => State::Allowed,
        _ => State::Denied,
    }
}

/// Asks for the device.
pub(super) fn ask(kind: Kind, reply: Reply) {
    let Some(media) = media_type(kind) else {
        reply.send(State::Unavailable);
        return;
    };
    let handler = RcBlock::new(move |granted: Bool| {
        reply.send(if granted.as_bool() {
            State::Allowed
        } else {
            State::Denied
        });
    });
    // SAFETY: `media` is video or audio. The handler only sends a plain value.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &handler) };
}
