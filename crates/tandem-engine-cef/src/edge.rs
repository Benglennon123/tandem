//! The color a page shows at one point, read so the active tab can be cut from it.
//!
//! The browser asks the page's main frame ([`ASK_MESSAGE`]) and the renderer answers
//! from inside the page ([`COLOR_MESSAGE`]). It reads the backgrounds stacked at the
//! point, not pixels, so text and pictures there never count. The color goes to the
//! chrome and nowhere else. See `embed::edge` for the browser side.

/// Process message the browser sends a main frame: the point as three doubles, then
/// the canvas color as an int.
#[cfg(feature = "cef")]
pub(crate) const ASK_MESSAGE: &str = "tandem.edge?";

/// Process message the renderer answers with: the color as an int, `0xRRGGBB`.
#[cfg(feature = "cef")]
pub(crate) const COLOR_MESSAGE: &str = "tandem.edge";

/// Where to read a page's color, as fractions of the page view, so page zoom does
/// not matter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgePoint {
    /// Across, from the left.
    pub x: f64,
    /// Down, from the top.
    pub y: f64,
    /// How tall the thing beside it is. A background counts if it spans that, or is
    /// at least twice as tall.
    pub height: f64,
}

/// An element narrower than this, in CSS pixels, is a mark on the page and not the
/// page: a highlighted word, a chip, a button.
const LEAST_WIDTH: u32 = 40;

/// The script that reads the color at `point`, over `canvas`, `0xRRGGBB`. It ends in
/// `"r,g,b"`.
///
/// A document that has not painted yet answers nothing: its styles may still be on
/// their way. Backgrounds blend front to back until nothing shows through. Under them all is
/// the root's own background, which fills the canvas wherever its box ends, then
/// Chromium's dark canvas for a page in a dark `color-scheme`, then `canvas`.
///
/// Public because the app runs it in WebKit pages too.
#[must_use]
pub fn read_script(point: EdgePoint, canvas: u32) -> String {
    let [_, r, g, b] = canvas.to_be_bytes();
    format!(
        "(() => {{\
          const root = document.documentElement, body = document.body;\
          if (!root || !performance.getEntriesByType('paint').length) return '';\
          const w = innerWidth, h = innerHeight;\
          const x = Math.min(w - 1.5, Math.max(1.5, {x} * w));\
          const y = Math.min(h - 1.5, Math.max(1.5, {y} * h));\
          const half = {height} * h / 2;\
          const parse = (s) => {{\
            const m = /^rgba?\\(([^)]+)\\)$/.exec(s);\
            if (m) {{\
              const p = m[1].split(/[ ,\\/]+/).map(Number);\
              return [p[0], p[1], p[2], p[3] ?? 1];\
            }}\
            const c = new OffscreenCanvas(1, 1).getContext('2d');\
            c.fillStyle = s;\
            c.fillRect(0, 0, 1, 1);\
            const d = c.getImageData(0, 0, 1, 1).data;\
            return [d[0], d[1], d[2], d[3] / 255];\
          }};\
          const sum = [0, 0, 0];\
          let left = 1;\
          const under = ([r, g, b, a]) => {{\
            sum[0] += left * a * r; sum[1] += left * a * g; sum[2] += left * a * b;\
            left *= 1 - a;\
          }};\
          for (const e of document.elementsFromPoint(x, y).slice(0, 48)) {{\
            if (left < 0.01) break;\
            if (e === root) continue;\
            const s = getComputedStyle(e), c = parse(s.backgroundColor);\
            if (!c[3]) continue;\
            const box = e.getBoundingClientRect();\
            if (box.width < {LEAST_WIDTH}) continue;\
            if (box.height < 4 * half\
              && (box.top > Math.max(0, y - half) || box.bottom < Math.min(h, y + half))) continue;\
            c[3] *= Number(s.opacity);\
            under(c);\
          }}\
          const style = getComputedStyle(root);\
          const own = parse(style.backgroundColor);\
          if (own[3]) under(own);\
          else if (body) under(parse(getComputedStyle(body).backgroundColor));\
          let scheme = style.colorScheme;\
          if (scheme === 'normal') {{\
            const meta = document.querySelector('meta[name=\"color-scheme\" i]');\
            if (meta) scheme = meta.content.toLowerCase();\
          }}\
          const dark = scheme.includes('dark')\
            && (!scheme.includes('light') || matchMedia('(prefers-color-scheme: dark)').matches);\
          under(dark ? [18, 18, 18, 1] : [{r}, {g}, {b}, 1]);\
          return sum.map(Math.round).join(',');\
        }})()",
        x = point.x,
        y = point.y,
        height = point.height,
    )
}

/// Parses the page's answer into `0xRRGGBB`. The page can change what its script
/// sees, so anything but three channels is dropped.
#[must_use]
pub fn parse(text: &str) -> Option<u32> {
    let mut channels = text.split(',').map(|c| c.parse::<u8>().ok());
    let (r, g, b) = (channels.next()??, channels.next()??, channels.next()??);
    channels
        .next()
        .is_none()
        .then(|| u32::from_be_bytes([0, r, g, b]))
}

/// Renderer side: answers the browser's question from inside the main frame.
/// Returns true if the message was one.
#[cfg(feature = "cef")]
pub(crate) fn on_process_message(
    frame: Option<&cef::Frame>,
    message: Option<&cef::ProcessMessage>,
) -> bool {
    use cef::*;
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != ASK_MESSAGE {
        return false;
    }
    let (Some(frame), Some(ask)) = (frame.filter(|f| f.is_main() != 0), message.argument_list())
    else {
        return true;
    };
    let point = EdgePoint {
        x: ask.double(0),
        y: ask.double(1),
        height: ask.double(2),
    };
    let script = read_script(point, ask.int(3).cast_unsigned());
    let Some(color) = crate::page_read::read(frame, &script)
        .as_deref()
        .and_then(parse)
    else {
        return true;
    };
    let Some(mut answer) = process_message_create(Some(&CefString::from(COLOR_MESSAGE))) else {
        return true;
    };
    if let Some(list) = answer.argument_list() {
        list.set_int(0, color.cast_signed());
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut answer));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pages_answer() {
        assert_eq!(parse("32,33,36"), Some(0x20_21_24));
        assert_eq!(parse("255,255,255"), Some(0xFF_FF_FF));
        for bad in ["", "1,2", "1,2,3,4", "256,0,0", "-1,0,0", "NaN,0,0"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_script_holds_the_point_and_the_canvas() {
        let point = EdgePoint {
            x: 0.25,
            y: 0.5,
            height: 0.05,
        };
        let script = read_script(point, 0xFFFB_FAF6);
        assert!(script.contains("0.25 * w"));
        assert!(script.contains("0.5 * h"));
        assert!(script.contains("0.05 * h / 2"));
        assert!(script.contains("[251, 250, 246, 1]"));
    }
}
