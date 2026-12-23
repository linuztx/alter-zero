<!-- Adapted from OpenAI Codex's imagegen skill (Apache-2.0, see ../LICENSE.txt): changed and shortened for Alter Zero's `imagegen` tool and paths. -->

# Image API reference

What the fallback CLI can set (`cli.md`). None of it is an argument of the built-in `imagegen` tool.

## Models

| Model | Sizes | Input fidelity | Use it for |
| --- | --- | --- | --- |
| `gpt-image-2` | `auto`, or any size below | always high, so don't set it | the default for everything |
| `gpt-image-1.5` | `1024x1024`, `1536x1024`, `1024x1536`, `auto` | `low`, `high` | a true transparent background |
| `gpt-image-1` | the same three, `auto` | `low`, `high` | older workflows |
| `gpt-image-1-mini` | the same three, `auto` | `low`, `high` | cheap drafts |

Each takes `quality` `low`, `medium`, `high` or `auto`.

A `gpt-image-2` size is `WIDTHxHEIGHT` with both edges multiples of 16, no edge over 3840, the long edge at most 3 times the short one, and 655,360 to 8,294,400 pixels in all. More pixels than `2560x1440` is experimental. Usual ones are `1024x1024` (the fastest), `1536x1024`, `1024x1536`, `2048x2048`, `2048x1152`, `3840x2160` (4K landscape) and `2160x3840` (4K portrait). Larger sizes and higher quality cost more and take longer.

## Parameters

- `n`: 1 to 10 images.
- `background`: `transparent`, `opaque` or `auto`. This is the output's transparency, not the scene in the prompt.
- `output_format`: `png`, `jpeg` or `webp`, with `output_compression` 0 to 100 for the last two.
- `moderation`: `auto` or `low`.
- `image`: up to 16 for an edit. `gpt-image-1` and `gpt-image-1-mini` keep the most detail from the first, `gpt-image-1.5` from the first 5.
- `mask`: a picture with an alpha channel, for the first image and of the same size and format. Prefer PNG. It guides the edit, so don't promise exact edges.
- `input_fidelity`: `high` keeps more of the inputs, and costs more input tokens.

Input images and masks are under 50 MB each.

## Transparent backgrounds

`gpt-image-2` can't make one. Either generate the subject on a flat colour and cut it out locally:

```bash
python3 "<base directory>/scripts/remove_chroma_key.py" --input in.png --out out.png --auto-key border --soft-matte --despill
```

or, for hair, glass, smoke or anything that cuts out badly, use `gpt-image-1.5` with `background=transparent` and PNG or WebP, after the user agrees to that model. Never drop the transparency they asked for to make a request succeed.
