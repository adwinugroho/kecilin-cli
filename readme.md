# kecilin

A small command-line tool that shrinks PDF, JPG, and PNG files.

For PDFs it recompresses the embedded images (JPEG and plain Flate RGB/Gray),
downscales them, and compresses the PDF structure. This works especially well
on scanned documents. For JPGs it downscales and re-encodes the image. CMYK
JPEGs are supported. For PNGs it downscales and re-encodes with maximum lossless compression, so
`--quality` has no effect on them.

The original file is never modified. The result is written next to it as
`<name>-compressed.<ext>`. If the result isn't smaller, it is discarded and
the original is kept.

## Install

Requires [Rust](https://rustup.rs).

```
git clone <your-repo-url>
cd kecilin-cli
cargo install --path .
```

This installs the `kecilin` binary to `~/.cargo/bin`. Make sure that folder
is in your `PATH`.

## Usage

```
kecilin <INPUT> [OPTIONS]
```

| Option | Default | Description |
|---|---|---|
| `-q`, `--quality` | 60 | JPEG quality, 1-100 |
| `-m`, `--max-dim` | 1800 | Max image width/height in pixels (1800 is about 150 DPI on A4) |

Examples:

```
kecilin scan.pdf
kecilin scan.pdf -q 50 -m 1400
kecilin photo.jpg -q 70
kecilin screenshot.png -m 1400
```

Tips:

- Downscaling (`--max-dim`) saves far more than lowering quality.
- Try quality 50-70 with max-dim 1800 first. If text looks fuzzy, raise
  `--max-dim` to 2400.
- Lower values give smaller files but blurrier text.

## Limitations

- In PDFs, these images are skipped (a log line is printed): Indexed and
  ICCBased color spaces, 1-bit images, CCITT/JBIG2, and Flate images that
  use a predictor.
- Converting Flate images to JPEG is lossy. Screenshots and sharp graphics
  may show artifacts.
- JPG output drops EXIF metadata, including orientation.
- Images with transparency masks (`/SMask`) are resized independently of
  the mask, so check those pages visually.
- PNG compression is lossless, so already well-compressed PNGs often come out
  "not smaller" and the original is kept.

## Build without installing

```
cargo build --release
./target/release/kecilin file.pdf
```

## Uninstall

```
cargo uninstall kecilin-cli
```

## Built with

- [lopdf](https://github.com/J-F-Liu/lopdf) for reading and writing PDFs
- [image](https://github.com/image-rs/image) for JPEG/PNG decoding, encoding and resizing
- [zune-jpeg](https://github.com/etemesi254/zune-image) for CMYK JPEG decoding
- [clap](https://github.com/clap-rs/clap) for the command-line interface

## License

MIT
