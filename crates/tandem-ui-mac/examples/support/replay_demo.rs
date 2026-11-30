//! An agent tab with a replay to play: `--demo replay`. Its frames are drawn here,
//! a plain stand-in for a page, since the chrome example has no web content.

// Drawing a bitmap and encoding a JPEG are `unsafe` framework calls.
#![allow(unsafe_code)]

use objc2::AllocAnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::NSDictionary;
use tandem_core::TabId;
use tandem_core::trail::{Frame, Mark, MarkShape, Step, Target};
use tandem_ui_mac::model::Browser;

const W: usize = 1280;
const H: usize = 800;

/// A rect from the top left, as the frames' marks are.
fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect::new(CGPoint::new(x, H as f64 - y - h), CGSize::new(w, h))
}

/// A stand-in page: a header, a search field, a heading and lines of text. `lines`
/// changes the text, so each frame differs.
fn page(heading: f64, lines: usize) -> anyhow::Result<Vec<u8>> {
    use anyhow::Context as _;
    let space = CGColorSpace::new_device_rgb().context("no color space")?;
    let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: Core Graphics owns the pixels.
    let ctx =
        unsafe { CGBitmapContextCreate(std::ptr::null_mut(), W, H, 8, 0, Some(&space), info) }
            .context("no bitmap")?;
    let c = Some(&*ctx);
    let fill = |r: f64, g: f64, b: f64, at: CGRect| {
        CGContext::set_rgb_fill_color(c, r, g, b, 1.0);
        CGContext::fill_rect(c, at);
    };
    fill(1.0, 1.0, 1.0, rect(0.0, 0.0, W as f64, H as f64));
    fill(0.96, 0.96, 0.95, rect(0.0, 0.0, W as f64, 64.0));
    fill(0.2, 0.2, 0.2, rect(32.0, 22.0, 120.0, 20.0));
    fill(0.98, 0.98, 0.98, rect(400.0, 16.0, 480.0, 32.0));
    CGContext::set_rgb_stroke_color(c, 0.7, 0.7, 0.7, 1.0);
    CGContext::stroke_rect(c, rect(400.0, 16.0, 480.0, 32.0));
    fill(0.12, 0.12, 0.12, rect(160.0, 120.0, heading, 28.0));
    for i in 0..lines {
        let width = 820.0 - (i % 3) as f64 * 90.0;
        fill(
            0.55,
            0.55,
            0.55,
            rect(160.0, 180.0 + i as f64 * 26.0, width, 10.0),
        );
    }
    fill(
        0.2,
        0.36,
        0.72,
        rect(160.0, 180.0 + lines as f64 * 26.0 + 16.0, 80.0, 12.0),
    );
    let image = CGBitmapContextCreateImage(c).context("no image")?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    // SAFETY: an empty property dictionary is valid for JPEG.
    unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::JPEG, &NSDictionary::new())
    }
    .context("no jpeg")
    .map(|d| d.to_vec())
}

fn frame(heading: f64, lines: usize, mark: Option<Mark>) -> anyhow::Result<Frame> {
    Ok(Frame {
        jpeg: page(heading, lines)?,
        width: W as u32,
        height: H as u32,
        mark,
    })
}

/// Opens an agent tab that searched for tandem bicycles, with a frame per step.
pub(crate) fn replay_tab(b: &mut Browser) -> anyhow::Result<TabId> {
    let tab = b.open_agent_tab(
        "claude",
        "https://en.wikipedia.org/wiki/Tandem_bicycle",
        "Tandem bicycle - Wikipedia",
    );
    let wiki = "en.wikipedia.org/wiki";
    let search = Mark {
        shape: MarkShape::Box,
        x: 400.0,
        y: 16.0,
        width: 480.0,
        height: 32.0,
    };
    let link = Mark {
        shape: MarkShape::Ring,
        x: 180.0,
        // The blue link under nine lines of text.
        y: 416.0,
        width: 40.0,
        height: 40.0,
    };
    let steps: [(Vec<Step>, Option<Frame>); 3] = [
        (
            vec![
                Step::Went {
                    to: format!("{wiki}/Main_Page"),
                },
                Step::Landed {
                    title: "Wikipedia, the free encyclopedia".into(),
                    place: format!("{wiki}/Main_Page"),
                },
            ],
            None,
        ),
        (
            vec![
                Step::Read,
                Step::Typed {
                    into: Some(Target::new("searchbox", "Search Wikipedia")),
                    text: Some("tandem bicycle".into()),
                    submitted: true,
                },
                Step::Landed {
                    title: "Tandem bicycle - Wikipedia".into(),
                    place: format!("{wiki}/Tandem_bicycle"),
                },
            ],
            Some(frame(360.0, 12, Some(search))?),
        ),
        (
            vec![Step::Clicked {
                target: Some(Target::new("link", "History")),
            }],
            Some(frame(220.0, 9, Some(link))?),
        ),
    ];
    // The first step's frame: the main page, just loaded.
    let mut first = true;
    for (steps, shot) in steps {
        for step in steps {
            b.push_step(tab, step)?;
        }
        if first {
            b.push_frame(tab, frame(520.0, 6, None)?)?;
            first = false;
        }
        if let Some(shot) = shot {
            b.push_frame(tab, shot)?;
        }
    }
    b.activate(tab)?;
    Ok(tab)
}
