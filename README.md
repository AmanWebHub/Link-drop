# LinkDrop command-line guide (Windows CMD)

LinkDrop can download a YouTube video from Command Prompt (CMD) or from its desktop window. For YouTube, it starts the separate `yt-dlp` program, so install `yt-dlp.exe` first. The command-line version of this app does not download the video by itself.

## 1. Open Command Prompt

1. Press **Windows key + R**, type `cmd`, then press **Enter**.
2. Go to the app folder. If you have the project folder open in File Explorer, click the address bar, type `cmd`, and press **Enter** to open CMD at that folder. Then enter:

```bat
cd /d "D:\Projects\GPT Test\Craft Anthing\yt-dlp\app"
```

If you built the app yourself, build it first from this folder:

```bat
cargo build
```

The development executable is `target\debug\linkdrop.exe`. Replace that with the location of your installed/released app if it is elsewhere.

## 2. Make sure yt-dlp is available

The app looks for yt-dlp in this order:

1. A path passed using `--yt-dlp-path`.
2. The `YT_DLP_PATH` environment variable.
3. A `bin\yt-dlp.exe` next to the app's parent folders.
4. `yt-dlp.exe` or `yt-dlp` available through your Windows `PATH`.

If yt-dlp is not on `PATH`, you can pass its full path on each download:

```bat
target\debug\linkdrop.exe --yt-dlp-path "C:\Tools\yt-dlp.exe" "https://www.youtube.com/watch?v=VIDEO_ID" --output "%USERPROFILE%\Downloads\my-video.%(ext)s"
```

You can alternatively set the path once for the current CMD window (update the example path to where you installed it):

```bat
set "YT_DLP_PATH=C:\Tools\yt-dlp.exe"
```

## 3. Download a YouTube video

With yt-dlp available through one of the methods above, run this command; LinkDrop saves the video in your Downloads folder using the video's title and the detected file extension:

```bat
target\debug\linkdrop.exe "https://www.youtube.com/watch?v=VIDEO_ID"
```

You can optionally choose a name while still allowing yt-dlp to select the extension:

```bat
target\debug\linkdrop.exe "https://www.youtube.com/watch?v=VIDEO_ID" --output "%USERPROFILE%\Downloads\my-video.%(ext)s"
```

Replace the sample URL with the video link. Quotes are important around URLs and paths, especially when they contain `&`, spaces, or other CMD characters. LinkDrop asks yt-dlp to download one video (not a playlist), avoids overwriting existing files, and by default selects the best available video and audio combination. The destination uses yt-dlp's output template syntax; `%(ext)s` lets yt-dlp choose the file extension. This default format and these options are LinkDrop settings, not recovered defaults from the original program.

## Useful options

```text
--help                         Show the app's command help
--version                      Show the app version
--output, -o <file/template>   Choose where/name to save the download
--format, -f <format>          Choose a yt-dlp format selector
--extract-audio, -x            Save audio only (requires ffmpeg for conversion)
--audio-format <format>        Audio format, for example mp3 (used with -x)
--yt-dlp-path <file.exe>       Use a specific yt-dlp executable
```

Examples:

```bat
:: Show available commands
target\debug\linkdrop.exe --help

:: Pick a format selector
target\debug\linkdrop.exe "https://www.youtube.com/watch?v=VIDEO_ID" -f "bv*+ba/b" -o "%USERPROFILE%\Downloads\video.%(ext)s"

:: Extract audio as MP3 (ffmpeg must also be installed and available)
target\debug\linkdrop.exe "https://www.youtube.com/watch?v=VIDEO_ID" -x --audio-format mp3 -o "%USERPROFILE%\Downloads\audio.%(ext)s"
```

The app forwards yt-dlp's progress and error messages to CMD and returns its exit code. If a download fails, read the message printed in the terminal; common causes are an unavailable video, missing yt-dlp, or a destination file that already exists. This compact build disables playlists and does not provide the full range of yt-dlp's configuration options.

## Desktop window

Run `target\debug\linkdrop.exe` with no arguments to open the desktop window. Paste a YouTube video link to download through yt-dlp, or use a direct media-file link for other sources. YouTube downloads use the video's title and detected extension; yt-dlp must be installed as described above. For direct media links, leaving the optional save field blank saves in Downloads with a name and extension inferred from the server's filename, media type, or link. If a name already exists, the app adds a number instead of overwriting it. You can enter a folder to save elsewhere, or provide a full file path if you want to choose the name. To save audio from CMD, use `-x` and `--audio-format` as shown above.
