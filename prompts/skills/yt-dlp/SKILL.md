---
name: yt-dlp
description: Download video, audio, playlists or subtitles/captions from almost any site with yt-dlp (YouTube, TikTok, X, Instagram, Vimeo, SoundCloud, podcasts and 1,000+ more). Use to save online media, extract audio, or get a transcript.
---

Run `yt-dlp` in the terminal. It is not only for YouTube: it knows over a thousand sites, and takes a page with a video in it, a direct file or stream link, or a podcast feed. Try the URL before calling a site unsupported.

```sh
yt-dlp --no-playlist -P 'DIR' -o '%(title).180B [%(id)s].%(ext)s' --print after_move:filepath 'URL'
```

That saves one item at the best quality and prints its path. Always quote the URL, and add what the request needs:

| To get | Add |
| --- | --- |
| An MP4 that plays anywhere, maybe not at the best resolution | `-t mp4` |
| At most 1080p, where the site has it | `-S res:1080` |
| MP3, or the audio as the site has it | `-t mp3`, or `-x` |
| Subtitles only, as SRT | `--skip-download --write-subs --write-auto-subs --sub-langs 'en.*' --convert-subs srt`, without `--print` |
| Subtitles in the video | `--embed-subs --sub-langs 'en.*'` |
| Part of it | `--download-sections '*1:00-2:30'` |
| A playlist, channel or feed | `--yes-playlist --download-archive 'DIR/downloaded.txt'` in place of `--no-playlist`, with `%(playlist_index)03d - ` starting the name, and `-I 1:10` for the first ten |

`-F` lists the formats for `-f ID`, `--list-subs` the subtitle languages, and `--flat-playlist --print '%(playlist_index)s %(title,url)s'` a playlist. Take a whole playlist only when asked for one.

Merging, converting and cutting need `ffmpeg`. YouTube's full list of formats needs a JavaScript runtime: `deno`, or add `--js-runtimes node`. If `yt-dlp` is missing, run `pipx install 'yt-dlp[default,curl-cffi,deno]'`. Sites change often: when one fails, update yt-dlp first.

Read the error before trying again. For media the user has to sign in to see, use `--cookies-from-browser firefox` (or their browser). Ask before accessing browser cookies, and never print cookies or signed URLs. Slow down for a rate limit with `-t sleep`. Don't work around DRM, payment or access controls: say what is blocked.

Check the command's exit status and the file: a run can exit 0 with an empty file or no subtitles. Report the path, what `ffprobe` says it is, and anything missing.
