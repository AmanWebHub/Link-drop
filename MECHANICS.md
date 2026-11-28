# Mechanics and evidence

## Decompiled native launcher and archive rules

The supplied original is a PyInstaller-packaged Windows command-line executable. Ghidra decompilation of the native PE establishes the launcher/packaging rules below; it does not decompile the embedded yt-dlp Python implementation.

- **Windows argument capture — `0x1400010a0`:** calls `__wgetmainargs` to receive `argc` and wide-character `argv`. It allocates a new pointer array for `argc + 1` entries, copies each argument including its UTF-16 terminator, and adds a null pointer terminator. It passes the resulting arguments to `0x1400014e0`. Evidence: `ev_a0c750693ac84baa2a2d5598486b626b67edd2e4ec9a62dd201ec32d32dfc2d9`.
- **Argument conversion and Python `sys.argv` — `0x140006c20`:** allocates `argc` slots of 8 bytes each, converts each wide argument to a Python Unicode object, then calls the Python API to assign the complete array to `sys.argv`. Allocation/conversion or assignment failure returns `-1`; assignment failure reports `Failed to set sys.argv`. Evidence: `ev_fd9a3d249d4df74d768c3f3fa0621d4bc1244656d027143907f0d085e5134b00`.
- **Embedded Python startup — `0x1400070b0`:** parses runtime options, pre-initializes Python, then configures the program name, Python home, module search paths and arguments before starting the interpreter. Setup/start failures report an error and return `-1`; it flushes stdout and stderr when the runtime status is nonzero. Evidence: `ev_150a8212706e556df42653140dcbdbb6f97448def0dae7f3537021bf0a6928f9`.
- **Archive copying — `0x140001500`:** repeatedly reads and writes `min(bytes_remaining, 0x2000)` bytes, i.e. at most 8,192 bytes per copy operation. Read or write failure reports an extraction error and returns `-1`. Evidence: `ev_ac8bfd451489cb8cd0660fe27422b88711267a2f79ea10e3409c5c3a4c422f68`.
- **Archive decompression — `0x1400015f0`:** initializes the bundled zlib version `1.3.2`; feeds input in chunks capped at `0x2000` bytes and drains output through a buffer of the same size. Initialization, read, write or decompression failures return an error. Evidence: `ev_7e9bd07d5ce04b55010fce05f59d31abf7d5d71e2329ed54d7bd79ed18306ea4`.
- **Archive entry extraction — `0x140001810`:** seeks to the archive base plus the entry offset, allocates the entry's declared uncompressed size, then either inflates the compressed entry or copies an uncompressed entry in chunks capped at 8,192 bytes. It frees the allocation and returns null on failure. Evidence: `ev_e493940ae293296f32605307550febf2820f239b380cc85f65edfed9e5e6a874`.

The Rust rebuild does not implement PyInstaller's self-extraction/runtime bootstrap, so those launcher internals are documented as evidence rather than copied as irrelevant code. It preserves the same user-facing CLI intent by taking normal process arguments and invoking yt-dlp with the URL/options selected by this app.

## Download behavior in this rebuild

The native executable contains the PyInstaller/Python bootstrap, not yt-dlp's extractor or option parser. A static search of the PE found archive-extraction and startup messages, but no original YouTube format-selection rules. The embedded Python 3.14 module payload was not decoded in this investigation. Accordingly, the following are wrapper choices, explicitly **estimated**, not decompiled original behavior:

- Default yt-dlp format selector: `bv*+ba/b` (best video with audio where possible, otherwise best combined format). The GUI and CLI both use the single `DEFAULT_FORMAT_SELECTOR` constant in `src/main.rs`.
- Playlists are disabled with `--no-playlist`; existing files are protected with `--no-overwrites`.
- CLI default output is `%USERPROFILE%\Downloads\media.bin`; GUI output is user-selected.
- Audio extraction uses yt-dlp `-x`; an optional audio format is forwarded to yt-dlp. Conversion may require ffmpeg.
- yt-dlp discovery checks an explicit path, `YT_DLP_PATH`, an adjacent `bin\yt-dlp.exe`, then command lookup. The GUI may fall back to direct HTTP(S) media URLs; this is not equivalent to yt-dlp website extraction.
- The download buffer is 64 KiB and is an app implementation choice, not a value recovered from the original.
- CLI wrapper errors use exit code 2 for invalid usage and 127 when yt-dlp is missing; these are app-defined, not recovered from the original Python CLI.

The original's product version resource identifies release `2026.11.23`; the rebuild displays that reference version. Exact supported sites, extractor behavior, format priority, playlist handling and conversion defaults remain unknown because the relevant embedded Python code was not available to the static decompiler. Do not treat the native archive block size or zlib version as download-format rules.
