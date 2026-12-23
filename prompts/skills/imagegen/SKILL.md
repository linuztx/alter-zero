---
name: imagegen
description: Generate or edit raster images (photos, illustrations, textures, sprites, mockups, transparent cutouts) with the imagegen tool. Not for SVG/vector or code-native assets, an existing icon or logo system, or visuals built in HTML/CSS/canvas.
# Adapted from OpenAI Codex's imagegen system skill (Apache-2.0): shortened, and
# changed for Alter Zero's imagegen tool, its paths and the read tool. Complete
# terms in LICENSE.txt; scripts/image_gen.py and scripts/remove_chroma_key.py
# are Codex's own, unmodified.
license: Complete terms in LICENSE.txt
---

Use the `imagegen` tool for bitmaps: photos, illustrations, sprites, textures, product shots, mockups. It runs on the user's ChatGPT sign-in and needs no `OPENAI_API_KEY`.

Write SVG, HTML/CSS or canvas instead for simple shapes and diagrams, and for icons, logos or UI that belong with what the project already draws in code. When the user asked for a picture, don't hand them an SVG or CSS stand-in.

## Make an image

1. **Decide: new or edit.** Changing an image while keeping parts of it is an edit. Images given only for style, composition or mood are references for a new one.
2. **Name the images it needs** in `referenced_image_paths`, by absolute path, at most 5. Look at a local one with `read` first. For an image with no file, such as an MCP tool's, set `num_last_images_to_include` instead, to the smallest count of the newest images that covers every one you need. Never provide both `referenced_image_paths` and `num_last_images_to_include`, and neither for a new image without references. If an image can't be reached either way, ask the user to attach it again.
3. **Set `transparent_background`** for a cutout, and keep the result's alpha.
4. **Call once per image.** Several assets or variants are several calls, each with its own prompt.
5. **Look at the result:** subject, style, layout, exact text, and what had to stay the same. To fix it, change one thing and repeat what must not change.

## Write the prompt

Use short labelled lines, and only the ones that help:

```text
Asset type: landing page hero
Primary request: a minimal hero image of a ceramic coffee mug
Input images: Image 1: edit target; Image 2: style reference
Scene/backdrop:
Subject:
Style/medium: clean product photography
Composition/framing: wide, with empty space for page copy
Lighting/mood: soft studio lighting
Text (verbatim): "<exact text>"
Constraints: no logos, no watermark
```

- Tidy a detailed request into these lines and add nothing. To a vague one, add only framing, lighting and polish that serve it, never new people, objects, brands, slogans or story.
- For an edit, say `change only X; keep Y unchanged`, every time.
- Quote text exactly, say how it is set, and spell unusual words letter by letter.
- The tool takes no size, quality or format. Ask for a wide, square or tall image in the prompt, then resize or convert the saved file when it has to be exact.

`references/prompting.md` has advice for each kind of image and `references/sample-prompts.md` has full examples. Read one when the image is demanding or the first result misses.

## Where it goes

The result names the file it saved, and the user already sees the image.

- For the project, or a place the user named: copy it there and update whatever uses it. Never leave project files pointing at the generated-images folder.
- For a preview: leave it where it is.
- Don't overwrite an existing asset unless asked. Save `hero-v2.png` beside it.

Tell the user the final path and the prompt you used.

## The fallback CLI

`scripts/image_gen.py` has what the tool lacks: size, quality, masks, output format, the model, batches from a file. It calls OpenAI's API with the user's own `OPENAI_API_KEY`, so use it only when they ask for it or agree to it, not for an ordinary wish about size, quality or a "batch" of images. If the tool fails or is missing, tell them the CLI exists and needs that key.

Read `references/cli.md` before running it, and `references/image-api.md` for its models and parameters. `scripts/remove_chroma_key.py` cuts out a flat background. Don't edit either script or write your own in their place, and ask before switching to `gpt-image-1.5`.
