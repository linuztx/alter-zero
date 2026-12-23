<!-- Adapted from OpenAI Codex's imagegen skill (Apache-2.0, see ../LICENSE.txt): shortened, and changed for Alter Zero's `imagegen` tool and paths. -->

# The fallback CLI (`scripts/image_gen.py`)

Only for a user who asked for the CLI, the API or a control the `imagegen` tool
lacks, or agreed to it. `image-api.md` has the models, sizes and parameters.

## Before the first run

- It needs the network, the `openai` package (and `pillow` to downscale), and
  `OPENAI_API_KEY` in the environment. Install the packages where the project
  keeps its own: `uv pip install openai pillow`, or
  `python3 -m pip install openai pillow`.
- Never ask for the key in chat. The user makes one at
  https://platform.openai.com/api-keys and sets the variable themselves.
- It runs as an ordinary shell command, so the permission mode may ask the user
  to approve it. The file isn't executable: run it through `python3`, by the
  skill's `Base directory`.
- `--dry-run` prints the request and the output path, and needs no key, network
  or package.

## Commands

Generate:

```bash
python3 "<base directory>/scripts/image_gen.py" generate \
  --prompt "A minimal hero image of a ceramic coffee mug" \
  --use-case product-mockup \
  --composition "wide, with empty space for page copy" \
  --constraints "no logos, no text" \
  --size 2048x1152 --quality high \
  --out output/imagegen/mug-hero.png
```

Edit, with one `--image` for each input, named by number and role in the prompt:

```bash
python3 "<base directory>/scripts/image_gen.py" edit \
  --image input.png \
  --prompt "Replace only the background with a warm sunset; keep the subject unchanged" \
  --out output/imagegen/sunset-edit.png
```

Many different prompts at once, one JSON object a line:

```bash
mkdir -p tmp/imagegen
cat > tmp/imagegen/prompts.jsonl <<'JSONL'
{"prompt":"Hangar interior with a compact shuttle","use_case":"stylized-concept","size":"1536x1024","out":"hangar.png"}
{"prompt":"Gray wolf in profile in a snowy forest","use_case":"photorealistic-natural","size":"1024x1024","out":"wolf.png"}
JSONL
python3 "<base directory>/scripts/image_gen.py" generate-batch \
  --input tmp/imagegen/prompts.jsonl --out-dir output/imagegen/batch
rm tmp/imagegen/prompts.jsonl
```

A job may set `size`, `quality`, `background`, `output_format`, `n`, `model`,
`out` (a file name under `--out-dir`) and the prompt fields. `--n` is for
variants of one prompt, a batch for different prompts. Use it because the user
chose the CLI, not because they said "batch".

## Options

- Defaults: `--model gpt-image-2`, `--size auto`, `--quality medium`,
  `--output-format png`, `--out output/imagegen/output.png`, `--concurrency 5`.
- `--prompt-file` reads the prompt from a file. `--use-case`, `--scene`,
  `--subject`, `--style`, `--composition`, `--lighting`, `--palette`,
  `--materials`, `--text`, `--constraints` and `--negative` add its labelled
  lines, and `--no-augment` sends the prompt alone.
- Pick a name that isn't taken: without `--force`, an existing file is
  refused only after the image was made and billed. `--out-dir` names the files
  `image_1.png`, `image_2.png` and so on.
- `--downscale-max-dim 1024` also writes a smaller copy, with `-web` in its name.
- `--mask` (edit only) takes one PNG with an alpha channel, the size of the first
  image, which it applies to. The mask guides the edit; it doesn't cut exactly.

Put final images in `output/imagegen/` and temporary files in the session
scratchpad, or `tmp/imagegen/` without one. Don't edit the script or write a
runner of your own: if something is missing, ask the user.

## A transparent background

The `imagegen` tool makes one, so use it when you can. In the CLI, `gpt-image-2`
can't, which leaves two ways:

- For a simple subject, generate it on a flat colour it doesn't contain, then cut
  that out locally (needs `pillow`):

  ```bash
  python3 "<base directory>/scripts/remove_chroma_key.py" \
    --input flat.png --out cutout.png --auto-key border --soft-matte --spill-cleanup
  ```

- For hair, glass or soft edges, `gpt-image-1.5` does it itself. Ask the user
  before switching to that model, unless they named it:

  ```bash
  python3 "<base directory>/scripts/image_gen.py" generate \
    --model gpt-image-1.5 --background transparent --output-format png \
    --prompt "A clean product cutout on a transparent background" \
    --out output/imagegen/product-cutout.png
  ```
