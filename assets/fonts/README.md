# Bundled font

`DejaVuSansCondensed.ttf` is bundled with the template under the Bitstream Vera
license; see `LICENSE-DejaVu.txt`.

`crates/quick-ui-renderer/build.rs` rasterizes it at build time into a compact
antialiased alpha atlas for the target device scale (3x on Sailfish/aarch64,
1x on desktop) and caches the result in Cargo's `OUT_DIR`. The cache is keyed
by a content hash of the font file, charset and generator version, so an
unchanged font is not rasterized again. The runtime renderer only reads the
generated atlas; it does not link a font parser or system font library.

Supported characters: printable ASCII, Latin-1 supplement, Cyrillic,
common punctuation/dashes/quotes/ellipsis, and euro. Unsupported characters
fall back to `?`. To swap the template font, replace the `.ttf` file (and its
license) and optionally adjust the sizes/charset in `build.rs`.
