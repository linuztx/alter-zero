<!-- Adapted from OpenAI Codex's imagegen skill (Apache-2.0, see ../LICENSE.txt): shortened, and changed for Alter Zero's `imagegen` tool and paths. -->

# Image API parameters

For the fallback CLI only: the `imagegen` tool takes none of these.

| Model | Use it for | Sizes | `input_fidelity` |
| --- | --- | --- | --- |
| `gpt-image-2` | The default for everything | `auto`, or any that fits the limits below | Always high: don't set it |
| `gpt-image-1.5` | Transparent backgrounds | `auto`, `1024x1024`, `1536x1024`, `1024x1536` | `low` or `high` |
| `gpt-image-1` | Older workflows | the same three and `auto` | `low` or `high` |
| `gpt-image-1-mini` | Cheap drafts | the same three and `auto` | `low` or `high` |

## `gpt-image-2` sizes

Both edges a multiple of 16 and at most 3840, a ratio of at most 3:1, and 655,360
to 8,294,400 pixels in all. Above 2560x1440 is experimental.

| | Square | Landscape | Portrait |
| --- | --- | --- | --- |
| Standard | `1024x1024`, the fastest | `1536x1024` | `1024x1536` |
| 2K | `2048x2048` | `2048x1152` | |
| 4K | | `3840x2160` | `2160x3840` |

## Parameters

- `quality`: `low` for drafts and thumbnails; `medium`, `high` or `auto` for final
  images, small text, diagrams and faces. Higher costs more and takes longer.
- `n`: 1 to 10 images from one prompt.
- `background`: `transparent`, `opaque` or `auto`. It isn't the scene behind the
  subject. `transparent` needs `png` or `webp`, and any model but `gpt-image-2`.
- `output_format`: `png`, `jpeg` or `webp`. `output_compression`, 0 to 100, is for
  the last two.
- `moderation`: `auto` or `low`.
- Edits only: `image`, up to 16 of them, `mask`, and `input_fidelity`. Each file
  is under 50 MB. `gpt-image-1.5` keeps the first five images closest, and
  `gpt-image-1` and its mini the first.

The CLI calls `POST /v1/images/generations` and `POST /v1/images/edits`, and
writes the images they return. When a model refuses an option, leave it out only
if the user didn't ask for it.
