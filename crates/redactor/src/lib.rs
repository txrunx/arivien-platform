//! Makes people and number plates unrecognisable. No model decides what to hide, because a
//! model can miss a face. Everything is blurred, and the place where something was detected
//! only less than the rest: enough to see that a person carries something, not who it is.

use image::{ImageBuffer, Rgb, RgbImage};
use serde_json::Value;

/// A detected thing, in parts of the picture from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Squares across the whole picture where nothing was detected. Somebody may stand there.
const ACROSS: u32 = 24;
const LARGEST_PICTURE: u32 = 4096;

const VEHICLES: [&str; 6] = ["car", "truck", "bus", "motorcycle", "van", "vehicle"];

/// `data.box` of a Frigate event: x, y, width, height. None when it is missing or odd, and
/// then the whole picture gets the strong blur.
pub fn thing(event: &Value) -> Option<Thing> {
    let b: Vec<f32> = event["data"]["box"].as_array()?.iter().filter_map(|v| v.as_f64().map(|v| v as f32)).collect();
    let [x, y, w, h] = b[..] else { return None };
    let inside = |v: f32| (0.0..=1.0).contains(&v);
    let good = [x, y, w, h].into_iter().all(inside) && w > 0.0 && h > 0.0;
    good.then(|| Thing { label: event["label"].as_str().unwrap_or_default().into(), x, y, w, h })
}

/// One colour for each square of `cell` pixels.
fn squares(from: &RgbImage, to: &mut RgbImage, (x0, y0, x1, y1): (u32, u32, u32, u32), cell: u32) {
    let cell = cell.max(8);
    for top in (y0..y1).step_by(cell as usize) {
        for left in (x0..x1).step_by(cell as usize) {
            let (right, bottom) = ((left + cell).min(x1), (top + cell).min(y1));
            let mut sum = [0u64; 3];
            for y in top..bottom {
                for x in left..right {
                    from.get_pixel(x, y).0.iter().zip(&mut sum).for_each(|(v, s)| *s += u64::from(*v));
                }
            }
            let n = u64::from(right - left) * u64::from(bottom - top);
            let colour = Rgb(sum.map(|s| (s / n) as u8));
            for y in top..bottom {
                for x in left..right {
                    to.put_pixel(x, y, colour);
                }
            }
        }
    }
}

pub fn redact(picture: &RgbImage, thing: Option<&Thing>) -> RgbImage {
    let (w, h) = picture.dimensions();
    let mut out = ImageBuffer::new(w, h);
    squares(picture, &mut out, (0, 0, w, h), w.max(h) / ACROSS);
    let Some(t) = thing else { return out };
    let edge = |v: f32, all: u32| (v.clamp(0.0, 1.0) * all as f32) as u32;
    let (x0, y0, x1, y1) = (edge(t.x, w), edge(t.y, h), edge(t.x + t.w, w), edge(t.y + t.h, h));
    let (wide, high) = (x1 - x0, y1 - y0);
    if VEHICLES.contains(&t.label.as_str()) {
        // A plate is up to a quarter of a car from behind: four squares cannot hold its letters.
        squares(picture, &mut out, (x0, y0, x1, y1), wide.max(high) / 16);
    } else if t.label == "person" && high as f32 > 1.8 * wide as f32 {
        // The whole body: a face is about an eighth of its height, so under four squares wide.
        // The head itself stays as it is, with the strong blur of the surroundings.
        let neck = y0 + high * 3 / 10;
        squares(picture, &mut out, (x0, neck, x1, y1), high / 30);
        squares(picture, &mut out, (x0, y0, x1, neck), (high / 10).max(w.max(h) / ACROSS));
    }
    // Only a part of a person, or something else: the face may be anywhere and large. Strong.
    out
}

/// JPEG in, JPEG out. Every note inside the file, such as a place, is left behind.
pub fn redact_jpeg(jpeg: &[u8], thing: Option<&Thing>) -> Result<Vec<u8>, String> {
    let picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?.to_rgb8();
    let (w, h) = picture.dimensions();
    if w == 0 || h == 0 || w > LARGEST_PICTURE || h > LARGEST_PICTURE {
        return Err(format!("a picture of {w} x {h} is not accepted"));
    }
    let mut out = vec![];
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
    redact(&picture, thing).write_with_encoder(encoder).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Such words say something about the blur and nothing about the place. "No people" would
/// even be dangerous: the camera did see somebody.
const EMPTY: [&str; 7] = ["not clear", "no people", "no person", "nobody", "pixelated", "blurr", "indistinct"];

/// What a model said about the blurred picture. It must not name anybody or read a number,
/// and a long text would look like a picture to the cloud gate.
pub fn caption(said: &str) -> Option<String> {
    let line = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe: String = line.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).filter(|c| !c.is_control()).take(200).collect();
    let says_nothing = safe.is_empty() || EMPTY.iter().any(|w| safe.to_lowercase().contains(w));
    (!says_nothing).then_some(safe)
}

/// Frigate ids look like 1766400000.123-abc. Nothing else goes into an address or a file name.
pub fn good_id(id: &str) -> bool {
    let (time, rest) = id.split_once('-').unwrap_or((id, ""));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    id.len() <= 64 && time.split_once('.').is_some_and(|(a, b)| digits(a) && digits(b)) && !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A chessboard of 4 pixels: every detail is lost once squares are larger than that.
    fn board(w: u32, h: u32) -> RgbImage {
        ImageBuffer::from_fn(w, h, |x, y| if (x / 4 + y / 4) % 2 == 0 { Rgb([255; 3]) } else { Rgb([0; 3]) })
    }

    fn person(w: f32, h: f32) -> Thing {
        Thing { label: "person".into(), x: 0.4, y: 0.1, w, h }
    }

    /// How many different neighbours there are in a row between two points.
    fn changes(p: &RgbImage, y: u32, from: u32, to: u32) -> usize {
        (from + 1..to).filter(|x| p.get_pixel(*x, y) != p.get_pixel(*x - 1, y)).count()
    }

    fn slope(w: u32, h: u32) -> RgbImage {
        ImageBuffer::from_fn(w, h, |x, _| Rgb([(x * 255 / w) as u8; 3]))
    }

    #[test]
    fn a_head_is_at_most_four_squares_wide() {
        // The person is 576 high, so the head is about 72 wide.
        let out = redact(&slope(1280, 720), Some(&person(0.15, 0.8)));
        assert!(changes(&out, 120, 560, 560 + 72) <= 2);
    }

    #[test]
    fn the_body_keeps_more_than_the_surroundings() {
        let out = redact(&slope(1280, 720), Some(&person(0.15, 0.8)));
        assert!(changes(&out, 500, 520, 700) > changes(&out, 500, 20, 200));
    }

    #[test]
    fn without_a_box_everything_gets_the_strong_blur() {
        let out = redact(&slope(1280, 720), None);
        assert!(changes(&out, 360, 0, 1280) < ACROSS as usize + 1);
    }

    #[test]
    fn somebody_close_to_the_camera_gets_the_strong_blur() {
        assert_eq!(redact(&board(1280, 720), Some(&person(0.5, 0.8))), redact(&board(1280, 720), None));
    }

    #[test]
    fn an_odd_box_is_not_trusted() {
        assert!(thing(&json!({"label": "person", "data": {"box": [0.1, 0.1, 0.2, 0.5]}})).is_some());
        for bad in [
            json!({}),
            json!({"data": {"box": [0.1, 0.1, 0.2]}}),
            json!({"data": {"box": [100, 50, 200, 500]}}),
            json!({"data": {"box": [0.1, 0.1, 0.0, 0.5]}}),
        ] {
            assert!(thing(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        assert!(redact_jpeg(b"<html>", None).is_err());
    }

    #[test]
    fn a_picture_becomes_a_picture() {
        let mut jpeg = vec![];
        board(320, 240).write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut jpeg)).unwrap();
        let out = redact_jpeg(&jpeg, None).unwrap();
        assert_eq!(image::load_from_memory(&out).unwrap().to_rgb8().dimensions(), (320, 240));
    }

    #[test]
    fn a_caption_has_no_numbers_and_is_short() {
        assert_eq!(caption(" A car,\n plate KA01 ").unwrap(), "A car, plate KA##");
        assert_eq!(caption(&"x".repeat(900)).unwrap().len(), 200);
        assert!(caption(" ").is_none());
    }

    #[test]
    fn a_caption_about_the_blur_is_dropped() {
        for said in ["The picture is not clear enough.", "A blurry, pixelated scene", "The picture shows no people"] {
            assert!(caption(said).is_none(), "{said}");
        }
    }

    #[test]
    fn only_a_frigate_id_becomes_an_address() {
        assert!(good_id("1766400000.123-abc"));
        for bad in ["", "../config", "1.2-a/../../config", "1.2-", "1-a", "1.2-a?x"] {
            assert!(!good_id(bad), "{bad}");
        }
    }
}
