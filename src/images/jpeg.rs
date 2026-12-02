//! A JPEG's size in pixels, read off its frame header without the rest of
//! the file (`docs/performance/memory.md`, *An image too large to shrink*).
//!
//! `image`'s JPEG decoder reads its whole input before it parses a header,
//! so asking it the size of a picture past the downscale's reach read the
//! file the `read` then refused to send: 128 MiB for a 128 MiB photo. The
//! frame header (`SOFn`) comes ahead of the scan, after the metadata
//! segments, and every segment states its length — so this walks them,
//! seeking past each payload, and reads the five bytes that hold the size.

use std::io::{self, Read, Seek, SeekFrom};

/// The frames the image decoder decodes: baseline, extended sequential and
/// progressive, Huffman-coded. A lossless, hierarchical or arithmetic-coded
/// frame it refuses, so it has no size here either.
const DECODED_FRAMES: [u8; 3] = [0xC0, 0xC1, 0xC2];

/// `(width, height)` of the JPEG `source` holds from its current position —
/// `Ok(None)` when it is not one the image decoder would size: no
/// start-of-image marker, a byte where a marker belongs, a frame of a kind
/// it does not decode, the scan or the end before any frame header, or a
/// zero dimension. A stream that ends inside the headers is the read's
/// error.
pub(crate) fn frame_size(mut source: impl Read + Seek) -> io::Result<Option<(u32, u32)>> {
    if read_array::<2>(&mut source)? != [0xFF, 0xD8] {
        return Ok(None);
    }
    loop {
        if read_array::<1>(&mut source)?[0] != 0xFF {
            return Ok(None);
        }
        // Any number of fill bytes may pad a marker.
        let mut code = 0xFF;
        while code == 0xFF {
            code = read_array::<1>(&mut source)?[0];
        }
        match code {
            // Markers that stand alone, with no length: the restart
            // markers, `TEM`, and a stray start-of-image.
            0xD0..=0xD8 | 0x01 => continue,
            // The end of the image, or its scan, before a frame header.
            0xD9 | 0xDA => return Ok(None),
            // A stuffed zero belongs in scan data, never between segments.
            0x00 => return Ok(None),
            _ => {}
        }
        let length = u16::from_be_bytes(read_array(&mut source)?);
        if length < 2 {
            return Ok(None);
        }
        if is_frame_header(code) {
            if !DECODED_FRAMES.contains(&code) {
                return Ok(None);
            }
            // Sample precision, then the height and the width.
            let [_, h0, h1, w0, w1] = read_array(&mut source)?;
            let (height, width) = (u16::from_be_bytes([h0, h1]), u16::from_be_bytes([w0, w1]));
            if height == 0 || width == 0 {
                return Ok(None);
            }
            return Ok(Some((u32::from(width), u32::from(height))));
        }
        source.seek(SeekFrom::Current(i64::from(length) - 2))?;
    }
}

/// Whether `code` marks a frame header: `SOF0` to `SOF15`, less the three
/// codes in that range that are something else (`DHT`, `JPG`, `DAC`).
fn is_frame_header(code: u8) -> bool {
    (0xC0..=0xCF).contains(&code) && !matches!(code, 0xC4 | 0xC8 | 0xCC)
}

/// The next `N` bytes of `source`.
fn read_array<const N: usize>(source: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    source.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::Cursor;
    use std::rc::Rc;

    /// A `width` × `height` picture encoded as a baseline JPEG.
    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 90]))
            .write_to(&mut out, image::ImageFormat::Jpeg)
            .expect("encode");
        out.into_inner()
    }

    /// What the image decoder says the size of `bytes` is.
    fn decoded_size(bytes: &[u8]) -> (u32, u32) {
        image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Jpeg)
            .into_dimensions()
            .expect("the decoder sizes it")
    }

    /// `bytes` with an application segment of `payload` bytes after the
    /// start-of-image marker, the way EXIF and ICC data sit ahead of the
    /// frame header.
    fn with_segment(bytes: &[u8], code: u8, payload: usize) -> Vec<u8> {
        let length = u16::try_from(payload + 2).expect("a segment's length");
        let mut out = bytes[..2].to_vec();
        out.extend_from_slice(&[0xFF, code]);
        out.extend_from_slice(&length.to_be_bytes());
        out.extend(std::iter::repeat_n(0xAB, payload));
        out.extend_from_slice(&bytes[2..]);
        out
    }

    /// A reader that counts the bytes it hands out.
    struct Counting {
        inner: Cursor<Vec<u8>>,
        read: Rc<Cell<usize>>,
    }

    impl Read for Counting {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.inner.read(buf)?;
            self.read.set(self.read.get() + n);
            Ok(n)
        }
    }

    impl Seek for Counting {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.inner.seek(to)
        }
    }

    #[test]
    fn a_jpeg_is_the_size_the_decoder_says() {
        for (width, height) in [(1, 1), (16, 8), (300, 2000), (3000, 2000), (65_000, 2)] {
            let bytes = jpeg(width, height);
            assert_eq!(decoded_size(&bytes), (width, height));
            assert_eq!(
                frame_size(Cursor::new(&bytes)).expect("reads"),
                Some((width, height)),
                "{width}x{height}"
            );
        }
    }

    #[test]
    fn the_segments_ahead_of_the_frame_are_passed_over_unread() {
        // Three 60 KiB metadata segments ahead of the frame header, and a
        // scan of several megabytes after it.
        let mut bytes = jpeg(640, 480);
        for code in [0xE1, 0xE2, 0xED] {
            bytes = with_segment(&bytes, code, 60_000);
        }
        bytes.extend(std::iter::repeat_n(0, 4 << 20));
        assert_eq!(decoded_size(&bytes), (640, 480));
        let read = Rc::new(Cell::new(0));
        let source = Counting {
            inner: Cursor::new(bytes),
            read: Rc::clone(&read),
        };
        assert_eq!(frame_size(source).expect("reads"), Some((640, 480)));
        assert!(read.get() < 1024, "read {} bytes to size it", read.get());
    }

    #[test]
    fn fill_bytes_and_standalone_markers_are_stepped_over() {
        let bytes = jpeg(33, 44);
        let mut padded = bytes[..2].to_vec();
        padded.extend_from_slice(&[0xFF, 0xD0, 0xFF, 0x01, 0xFF, 0xFF, 0xFF]);
        // The fill bytes run into the next marker's code.
        padded.extend_from_slice(&bytes[3..]);
        assert_eq!(
            frame_size(Cursor::new(&padded)).expect("reads"),
            Some((33, 44))
        );
    }

    #[test]
    fn what_the_decoder_would_not_size_has_no_size() {
        let bytes = jpeg(20, 10);
        let frame = bytes
            .windows(2)
            .position(|pair| pair == [0xFF, 0xC0])
            .expect("a baseline frame header");

        // Not a JPEG at all.
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::new(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("encode");
        assert_eq!(
            frame_size(Cursor::new(png.into_inner())).expect("reads"),
            None
        );

        // A lossless frame, which the decoder refuses.
        let mut lossless = bytes.clone();
        lossless[frame + 1] = 0xC3;
        assert!(decoded_size_is_refused(&lossless));
        assert_eq!(frame_size(Cursor::new(&lossless)).expect("reads"), None);

        // A zero height.
        let mut flat = bytes.clone();
        flat[frame + 5..frame + 7].copy_from_slice(&[0, 0]);
        assert_eq!(frame_size(Cursor::new(&flat)).expect("reads"), None);

        // The scan before any frame header.
        let scan_first = [0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02];
        assert_eq!(frame_size(Cursor::new(&scan_first)).expect("reads"), None);

        // A byte where a marker belongs.
        let stray = [0xFF, 0xD8, 0x42, 0xFF, 0xC0];
        assert_eq!(frame_size(Cursor::new(&stray)).expect("reads"), None);

        // A file that ends inside the headers is the read's error.
        let cut = &bytes[..frame + 4];
        assert_eq!(
            frame_size(Cursor::new(cut)).expect_err("cut short").kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    /// Whether the image decoder refuses to size `bytes`.
    fn decoded_size_is_refused(bytes: &[u8]) -> bool {
        image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Jpeg)
            .into_dimensions()
            .is_err()
    }
}
