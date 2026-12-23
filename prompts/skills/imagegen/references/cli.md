<!-- Adapted from OpenAI Codex's imagegen skill (Apache-2.0, see ../LICENSE.txt): changed and shortened for Alter Zero's `imagegen` tool and paths. -->

# The fallback CLI (`scripts/image_gen.py`)

For when the user chose the CLI, the API or a control only they have. Everything else goes through the built-in `imagegen` tool.

## Set up

The `Base directory` line at the top of the loaded skill names its folder. The scripts are seeded without the executable bit, so run them through `python3`:

```bash
export IMAGE_GEN="<base directory>/scripts/image_gen.py"
uv pip install openai pillow   # pillow only to downscale or cut out a background
```

Outside a uv-managed environment, install them with that environment's own package manager, such as `python3 -m pip install openai pillow`.

A real call needs network access and `OPENAI_API_KEY`, and the permission mode may ask the user to approve it. Without a key, ask the user to create one at https://platform.openai.com/api-keys and set the variable themselves, never to paste it in the chat. `--dry-run` needs neither, and prints the request and the output paths.

## Commands

Generate:

```bash
python3 "$IMAGE_GEN" generate \
  --prompt "A cozy alpine cabin at dawn" \
  --size 1536x1024 --quality high \
  --out output/imagegen/alpine-cabin.png
```

Edit, with `--image` repeated for each input, in the order the prompt names them:

```bash
python3 "$IMAGE_GEN" edit \
  --image input.png \
  --prompt "Replace only the background with a warm sunset; keep the subject unchanged" \
  --out output/imagegen/sunset-edit.png
```

Many different prompts at once, one JSON object a line, in a file in the session scratchpad:

```bash
jobs="<scratchpad>/prompts.jsonl"
cat > "$jobs" <<'JSON'
{"prompt":"Hangar interior with a compact shuttle","use_case":"stylized-concept","size":"1536x1024","out":"hangar.png"}
{"prompt":"Gray wolf in profile in a snowy forest","use_case":"photorealistic-natural","out":"wolf.png"}
JSON
python3 "$IMAGE_GEN" generate-batch --input "$jobs" --out-dir output/imagegen/batch
```

A transparent background, once the user agreed to `gpt-image-1.5`:

```bash
python3 "$IMAGE_GEN" generate \
  --model gpt-image-1.5 --background transparent --output-format png \
  --prompt "A clean product cutout on a transparent background" \
  --out output/imagegen/product-cutout.png
```

## Options

- `--model` is `gpt-image-2` unless set, `--size` `auto`, `--quality` `medium` and `--output-format` `png`. Use `--quality low` for drafts, and `medium` or `high` for finals, dense text, diagrams and faces. `image-api.md` lists the sizes each model takes.
- `--n` makes variants of one prompt. Different assets need their own prompts, through `generate-batch`.
- `--out` names the file, or `--out-dir` the folder for `image_1.png`, `image_2.png`. Keep finals under `output/imagegen/`. Pick a name that isn't taken: an existing file is refused only after the image was made and billed, unless `--force` is given.
- `--prompt-file`, `--output-compression`, `--moderation` and `--downscale-max-dim N` (a smaller copy, `-web` added to its name) work in every command.
- `--use-case`, `--scene`, `--subject`, `--style`, `--composition`, `--lighting`, `--palette`, `--materials`, `--text`, `--constraints` and `--negative` add the prompt's labeled lines. `--no-augment` sends the prompt as it is.
- `edit` alone takes one `--mask` and `--input-fidelity low|high`, which `gpt-image-2` refuses.
- `generate-batch` needs `--out-dir`, and takes `--concurrency` (5 unless set), `--max-attempts` and `--fail-fast`. Each line can set its own `model`, `size`, `quality`, `background`, `output_format`, `n`, `out` and prompt lines.

Run the bundled script as it is: don't write another runner or change it. If it lacks something, ask the user.
