//! Writes the replay to an H.264 MP4 with AVFoundation. Runs on a background thread:
//! everything it is handed is plain data or an immutable `CGImage`, and it makes its
//! own writer. No ffmpeg. See ADR 0034.

use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetWriter, AVAssetWriterInput, AVAssetWriterInputPixelBufferAdaptor, AVAssetWriterStatus,
    AVFileTypeMPEG4, AVMediaTypeVideo, AVVideoCodecKey, AVVideoCodecTypeH264, AVVideoHeightKey,
    AVVideoWidthKey,
};
use objc2_core_foundation::{CFRetained, CGRect};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImage};
use objc2_core_media::CMTime;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use super::compose::{Palette, bgra, cg, picture};
use crate::model::layout::Rect;
use crate::model::replay::{Placed, VideoLayout, timeline};

/// Time units per second in the video.
const TIMESCALE: i32 = 600;
/// The longest the writer may take to accept a picture or to finish.
const PATIENCE: Duration = Duration::from_secs(20);

/// One step of the replay, ready to draw.
pub(crate) struct Still {
    /// The frame, as JPEG.
    pub jpeg: Vec<u8>,
    /// Where it and its mark go.
    pub placed: Placed,
    /// Its caption, drawn on the main thread.
    pub caption: Option<Retained<CGImage>>,
}

// SAFETY: a `CGImage` is immutable and thread safe. The rest is plain data.
unsafe impl Send for Still {}

/// A video to write.
pub(crate) struct Job {
    /// The steps, oldest first.
    pub stills: Vec<Still>,
    /// The video's size and parts.
    pub layout: VideoLayout,
    /// Cross-fade between steps. Off with Reduce Motion.
    pub fade: bool,
    /// The colors.
    pub palette: Palette,
    /// Where the MP4 goes. Its folder must exist.
    pub path: PathBuf,
}

fn time(seconds: f64) -> CMTime {
    // Whole units of a 600th of a second, for a video of minutes at most.
    #[allow(clippy::cast_possible_truncation)]
    let units = (seconds * f64::from(TIMESCALE)).round() as i64;
    // SAFETY: CMTimeMake only builds a struct.
    unsafe { CMTime::new(units, TIMESCALE) }
}

/// Waits for `ready` to say yes, up to [`PATIENCE`].
fn wait_for(ready: impl Fn() -> bool) -> Result<(), String> {
    let deadline = Instant::now() + PATIENCE;
    while !ready() {
        if Instant::now() > deadline {
            return Err("the video writer stopped taking pictures".to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// A BGRA pixel buffer of the video's size, with `draw` run on a context over it.
fn pixels(
    layout: &VideoLayout,
    space: &CGColorSpace,
    draw: impl FnOnce(&CGContext),
) -> Result<CFRetained<CVPixelBuffer>, String> {
    let (w, h) = (layout.width as usize, layout.height as usize);
    let mut out: *mut CVPixelBuffer = std::ptr::null_mut();
    // SAFETY: `out` is a valid place for the new buffer. No attributes are needed.
    let status = unsafe {
        CVPixelBufferCreate(
            None,
            w,
            h,
            kCVPixelFormatType_32BGRA,
            None,
            NonNull::from(&mut out),
        )
    };
    let buffer = NonNull::new(out)
        .filter(|_| status == 0)
        // SAFETY: Create returned a +1 buffer.
        .map(|p| unsafe { CFRetained::from_raw(p) })
        .ok_or_else(|| format!("no pixel buffer ({status})"))?;
    let flags = CVPixelBufferLockFlags(0);
    // SAFETY: the buffer is ours and unlocked.
    unsafe { CVPixelBufferLockBaseAddress(&buffer, flags) };
    let base = CVPixelBufferGetBaseAddress(&buffer);
    let row = CVPixelBufferGetBytesPerRow(&buffer);
    // SAFETY: the base address stays valid while the buffer is locked, and the
    // context is dropped before it is unlocked.
    let ctx = unsafe { CGBitmapContextCreate(base, w, h, 8, row, Some(space), bgra()) };
    if let Some(ctx) = &ctx {
        draw(ctx);
    }
    drop(ctx);
    // SAFETY: locked above with the same flags.
    unsafe { CVPixelBufferUnlockBaseAddress(&buffer, flags) };
    Ok(buffer)
}

/// The writer's output settings: H.264 at the video's size.
fn settings(layout: &VideoLayout) -> Result<Retained<NSDictionary<NSString, AnyObject>>, String> {
    // SAFETY: reading immutable framework constants.
    let (codec, h264, width, height) = unsafe {
        (
            AVVideoCodecKey,
            AVVideoCodecTypeH264,
            AVVideoWidthKey,
            AVVideoHeightKey,
        )
    };
    let missing = || "AVFoundation has no H.264 settings".to_owned();
    let w = NSNumber::new_u32(layout.width);
    let h = NSNumber::new_u32(layout.height);
    let keys = [
        codec.ok_or_else(missing)?,
        width.ok_or_else(missing)?,
        height.ok_or_else(missing)?,
    ];
    let values: [&AnyObject; 3] = [h264.ok_or_else(missing)?, &w, &h];
    Ok(NSDictionary::from_slices(&keys, &values))
}

/// Writes `job` to its path. Blocks until the file is done, a second or two for a
/// long run. Call off the main thread.
pub(crate) fn write(job: &Job) -> Result<(), String> {
    let started = Instant::now();
    let layout = &job.layout;
    let space = CGColorSpace::new_device_rgb().ok_or("no color space")?;
    // SAFETY: reading immutable framework constants.
    let (mp4, video) = unsafe { (AVFileTypeMPEG4, AVMediaTypeVideo) };
    let (mp4, video) = mp4.zip(video).ok_or("AVFoundation has no MP4 type")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&job.path.to_string_lossy()));
    // SAFETY: a file URL and a known file type.
    let writer = unsafe { AVAssetWriter::assetWriterWithURL_fileType_error(&url, mp4) }
        .map_err(|e| format!("no video writer: {}", e.localizedDescription()))?;
    let settings = settings(layout)?;
    // SAFETY: video media with a complete H.264 settings dictionary.
    let input = unsafe {
        AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(video, Some(&settings))
    };
    // SAFETY: plain setters and calls in the order AVFoundation documents.
    let adaptor = unsafe {
        input.setExpectsMediaDataInRealTime(false);
        AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(&input, None)
    };
    // SAFETY: as above.
    unsafe {
        if !writer.canAddInput(&input) {
            return Err("the video writer took no input".to_owned());
        }
        writer.addInput(&input);
        if !writer.startWriting() {
            return Err(failure(&writer));
        }
        writer.startSessionAtSourceTime(time(0.0));
    }

    let (pictures, length) = timeline(job.stills.len(), job.fade);
    let mut drawn: HashMap<usize, CFRetained<CGImage>> = HashMap::new();
    let full = cg(
        Rect::new(0.0, 0.0, f64::from(layout.width), f64::from(layout.height)),
        f64::from(layout.height),
    );
    for p in &pictures {
        // Keep only the pictures still to come.
        drawn.retain(|step, _| *step >= p.step);
        let mut get = |step: usize| -> Option<CFRetained<CGImage>> {
            if let Some(done) = drawn.get(&step) {
                return Some(done.clone());
            }
            let still = job.stills.get(step)?;
            let made = picture(
                &still.jpeg,
                still.placed,
                still.caption.as_deref(),
                layout,
                job.palette,
                &space,
            )?;
            drawn.insert(step, made.clone());
            Some(made)
        };
        let base = get(p.step);
        let over = p
            .blend
            .and_then(|(next, alpha)| get(next).map(|i| (i, alpha)));
        let buffer = pixels(layout, &space, |ctx| draw(ctx, full, base.as_deref(), over))?;
        // SAFETY: plain getters.
        wait_for(|| unsafe { input.isReadyForMoreMediaData() })?;
        // SAFETY: a complete BGRA buffer of the input's size, at a later time.
        if !unsafe { adaptor.appendPixelBuffer_withPresentationTime(&buffer, time(p.at)) } {
            return Err(failure(&writer));
        }
    }

    let (done, finished) = mpsc::channel();
    let block = RcBlock::new(move || {
        let _ = done.send(());
    });
    // SAFETY: every append has returned. The handler only sends on a channel.
    unsafe {
        input.markAsFinished();
        writer.endSessionAtSourceTime(time(length));
        writer.finishWritingWithCompletionHandler(&block);
    }
    finished
        .recv_timeout(PATIENCE)
        .map_err(|_| "the video did not finish".to_owned())?;
    // SAFETY: a plain getter.
    if unsafe { writer.status() } != AVAssetWriterStatus::Completed {
        return Err(failure(&writer));
    }
    tracing::debug!(
        steps = job.stills.len(),
        pictures = pictures.len(),
        ms = started.elapsed().as_millis(),
        "replay video written"
    );
    Ok(())
}

/// Draws `base`, then `over` faded in on top of it.
fn draw(
    ctx: &CGContext,
    full: CGRect,
    base: Option<&CGImage>,
    over: Option<(CFRetained<CGImage>, f64)>,
) {
    let c = Some(ctx);
    CGContext::draw_image(c, full, base);
    if let Some((image, alpha)) = over {
        CGContext::save_g_state(c);
        CGContext::set_alpha(c, alpha);
        CGContext::draw_image(c, full, Some(&image));
        CGContext::restore_g_state(c);
    }
}

/// Why the writer failed, in one line.
fn failure(writer: &AVAssetWriter) -> String {
    // SAFETY: a plain getter.
    match unsafe { writer.error() } {
        Some(error) => format!("the video failed: {}", error.localizedDescription()),
        None => "the video failed".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::trail::{Frame, Mark, MarkShape};

    use super::*;
    use crate::tokens::Rgb;

    /// A small JPEG of one flat color.
    fn jpeg(width: usize, height: usize) -> Vec<u8> {
        use objc2::AllocAnyThread;
        use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
        let space = CGColorSpace::new_device_rgb().unwrap();
        // SAFETY: Core Graphics owns the pixels.
        let ctx = unsafe {
            CGBitmapContextCreate(
                std::ptr::null_mut(),
                width,
                height,
                8,
                0,
                Some(&space),
                bgra(),
            )
        }
        .unwrap();
        CGContext::set_rgb_fill_color(Some(&ctx), 0.2, 0.4, 0.6, 1.0);
        CGContext::fill_rect(
            Some(&ctx),
            cg(
                Rect::new(0.0, 0.0, width as f64, height as f64),
                height as f64,
            ),
        );
        let image = objc2_core_graphics::CGBitmapContextCreateImage(Some(&ctx)).unwrap();
        let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
        // SAFETY: an empty property dictionary is valid for JPEG.
        unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::JPEG,
                &objc2_foundation::NSDictionary::new(),
            )
        }
        .unwrap()
        .to_vec()
    }

    #[test]
    fn three_steps_make_an_mp4() {
        // Captions need AppKit on the main thread, so this test leaves them out.
        let frames: Vec<Frame> = (0..3)
            .map(|i| Frame {
                jpeg: jpeg(320, 200),
                width: 320,
                height: 200,
                mark: (i == 1).then_some(Mark {
                    shape: MarkShape::Ring,
                    x: 100.0,
                    y: 80.0,
                    width: 40.0,
                    height: 40.0,
                }),
            })
            .collect();
        let refs: Vec<&Frame> = frames.iter().collect();
        let layout = VideoLayout::for_frames(&refs).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replay.mp4");
        let job = Job {
            stills: frames
                .iter()
                .map(|f| Still {
                    jpeg: f.jpeg.clone(),
                    placed: layout.place(f),
                    caption: None,
                })
                .collect(),
            layout,
            fade: true,
            palette: Palette {
                sheet: Rgb::hex(0xFBFAF6),
                accent: Rgb::hex(0x3A5BB8),
                ink: Rgb::hex(0x22201C),
            },
            path: path.clone(),
        };
        std::thread::spawn(move || write(&job))
            .join()
            .unwrap()
            .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 1000, "{} bytes", bytes.len());
        // An MP4 starts with its `ftyp` box.
        assert_eq!(&bytes[4..8], b"ftyp");
    }
}
