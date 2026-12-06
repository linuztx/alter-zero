//! The one reader type every picture this process decodes is read through,
//! so each codec is compiled into the binary once
//! (`docs/performance/binary-size.md`, *One reader type for every picture*).
//!
//! `image::ImageReader<R>` and every decoder under it — PNG, JPEG, GIF and
//! WebP — are generic over the reader `R`, and Rust compiles a generic
//! function once for each type it is used with. A header read from a
//! `Cursor<&[u8]>`, a decode from a `BufReader<File>` and a size read from
//! a `Cursor<&Vec<u8>>` were three copies of all four decoders. Here the
//! reader is a boxed [`Source`] behind a `BufReader` — one type, whatever it
//! reads from — so the decoders are compiled once. The buffer is in front of
//! the trait object, not behind it: WebP's lossless decoder refills its bits
//! a few bytes at a time, and each of those is then a read of the buffer,
//! inlined, with a dynamic call only when the buffer runs dry.
//!
//! Every decode in the crate starts here: [`open`] for a file, [`new`] or
//! [`with_format`] for anything else, [`dimensions`] for a file's size, and
//! [`buffered`] for a decoder driven directly (the fitted PNG decode,
//! [`super::fitted`]). Boundary code: [`open`] and [`dimensions`] touch the
//! file system.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek};
use std::path::Path;

use image::ImageFormat;

/// What a picture is read from: anything seekable — a file, bytes behind a
/// `Cursor`. [`buffered`] puts the buffer in front of it.
pub trait Source: Read + Seek {}

impl<T: Read + Seek> Source for T {}

/// What every decoder reads: a [`Source`] behind a trait object and a
/// buffer, so it is one type whatever the source is.
pub type Buffered<'a> = BufReader<Box<dyn Source + 'a>>;

/// The `image` reader every decode goes through: one type, so one copy of
/// each decoder.
pub type Reader<'a> = image::ImageReader<Buffered<'a>>;

/// `source` as the one type a decoder reads.
pub fn buffered<'a>(source: impl Source + 'a) -> Buffered<'a> {
    BufReader::new(Box::new(source))
}

/// A [`Reader`] over `source`, its format not yet known — guess it from the
/// content (`with_guessed_format`), or set it.
pub fn new<'a>(source: impl Source + 'a) -> Reader<'a> {
    Reader::new(buffered(source))
}

/// A [`Reader`] over `source`, read as a `format` picture.
pub fn with_format<'a>(source: impl Source + 'a, format: ImageFormat) -> Reader<'a> {
    Reader::with_format(buffered(source), format)
}

/// A [`Reader`] over the file at `path`, its format taken from the
/// extension as `image::ImageReader::open` takes it (`None` for one that
/// names no format). Nothing is read yet.
///
/// # Errors
/// The file cannot be opened.
pub fn open(path: impl AsRef<Path>) -> io::Result<Reader<'static>> {
    let path = path.as_ref();
    let mut reader = new(File::open(path)?);
    if let Ok(format) = ImageFormat::from_path(path) {
        reader.set_format(format);
    }
    Ok(reader)
}

/// The pixel size of the picture at `path`, read from its header — its
/// format sniffed from the content, the extension only where that names
/// nothing — or `None` when it can't be opened or isn't a picture. No pixel
/// is decoded, so a 12-megapixel screenshot costs a few hundred bytes of I/O.
#[must_use]
pub fn dimensions(path: impl AsRef<Path>) -> Option<(u32, u32)> {
    open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, Cursor};

    /// A `width` × `height` picture encoded as a PNG.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 7]))
            .write_to(&mut out, ImageFormat::Png)
            .expect("encode");
        out.into_inner()
    }

    #[test]
    fn open_takes_the_format_from_the_extension_as_image_does() {
        let dir = tempfile::tempdir().unwrap();
        for (name, format) in [
            ("a.png", Some(ImageFormat::Png)),
            ("b.JPG", Some(ImageFormat::Jpeg)),
            ("c.webp", Some(ImageFormat::WebP)),
            ("d.dat", None),
            ("e", None),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, png(3, 2)).unwrap();
            let theirs = image::ImageReader::open(&path).unwrap().format();
            assert_eq!(open(&path).unwrap().format(), format, "{name}");
            assert_eq!(theirs, format, "{name}: the image crate agrees");
        }
    }

    #[test]
    fn open_reports_a_file_that_is_not_there() {
        let dir = tempfile::tempdir().unwrap();
        let error = open(dir.path().join("gone.png")).err().expect("no file");
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn dimensions_reads_the_content_whatever_the_name_says() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["shot.png", "mislabelled.jpg", "no-extension"] {
            let path = dir.path().join(name);
            std::fs::write(&path, png(5, 3)).unwrap();
            assert_eq!(dimensions(&path), Some((5, 3)), "{name}");
        }
    }

    #[test]
    fn dimensions_of_what_is_not_a_picture_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("notes.png");
        std::fs::write(&text, "not a picture").unwrap();
        assert_eq!(dimensions(&text), None);
        assert_eq!(dimensions(dir.path().join("gone.png")), None);
    }

    /// A source that counts the times a decoder reaches it, by either door.
    struct Counting<'a> {
        inner: Cursor<&'a [u8]>,
        reaches: &'a std::cell::Cell<usize>,
    }

    impl std::io::Read for Counting<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.reaches.set(self.reaches.get() + 1);
            self.inner.read(buf)
        }
    }

    impl BufRead for Counting<'_> {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            self.reaches.set(self.reaches.get() + 1);
            self.inner.fill_buf()
        }

        fn consume(&mut self, amount: usize) {
            self.inner.consume(amount);
        }
    }

    impl Seek for Counting<'_> {
        fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
            self.inner.seek(pos)
        }
    }

    #[test]
    fn a_decoder_reaches_its_source_once_a_buffer_not_once_a_few_bytes() {
        // The source is behind a trait object, so every reach is a dynamic
        // call: WebP's lossless decoder refills its bits seven bytes at a
        // time, and must find a buffer in front of the source rather than
        // the source itself.
        let noise = image::RgbaImage::from_fn(128, 128, |x, y| {
            let n = (x * 7919 + y * 104_729).wrapping_mul(2_654_435_761);
            image::Rgba(n.to_le_bytes())
        });
        let mut bytes = Cursor::new(Vec::new());
        noise
            .write_to(&mut bytes, ImageFormat::WebP)
            .expect("encode");
        let bytes = bytes.into_inner();
        let reaches = std::cell::Cell::new(0);
        let source = Counting {
            inner: Cursor::new(&bytes),
            reaches: &reaches,
        };
        let decoded = with_format(source, ImageFormat::WebP)
            .decode()
            .expect("decodes");
        assert_eq!(decoded.to_rgba8(), noise);
        assert!(
            reaches.get() <= bytes.len() / 4096 + 8,
            "{} reaches for {} bytes",
            reaches.get(),
            bytes.len()
        );
    }

    #[test]
    fn a_reader_over_bytes_decodes_what_a_file_reader_does() {
        let bytes = png(4, 4);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, &bytes).unwrap();
        let from_file = open(&path).unwrap().decode().unwrap();
        let from_bytes = with_format(Cursor::new(&bytes[..]), ImageFormat::Png)
            .decode()
            .unwrap();
        assert_eq!(from_bytes.to_rgb8(), from_file.to_rgb8());
        let sniffed = new(Cursor::new(&bytes[..])).with_guessed_format().unwrap();
        assert_eq!(sniffed.format(), Some(ImageFormat::Png));
        assert_eq!(sniffed.into_dimensions().unwrap(), (4, 4));
    }
}
