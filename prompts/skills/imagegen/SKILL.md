---
name: imagegen
description: Generate or edit raster images (photos, illustrations, textures, sprites, mockups, transparent cutouts) with the imagegen tool. Not for SVG/vector or code-native assets, an existing icon or logo system, or visuals built in HTML/CSS/canvas.
# Adapted from OpenAI Codex's imagegen system skill (Apache-2.0): changed and
# shortened for Alter Zero's imagegen tool, its paths and the read tool.
# Complete terms in LICENSE.txt; scripts/image_gen.py and
# scripts/remove_chroma_key.py are Codex's own, unmodified.
license: Complete terms in LICENSE.txt
---

Make or change a raster image with the built-in `imagegen` tool. It works through the user's ChatGPT sign-in and needs no `OPENAI_API_KEY`.

When the picture belongs to existing SVG, icon, HTML/CSS or canvas work, edit that source instead. When the user asked for a photo, illustration, sprite or banner, don't hand them an SVG or CSS stand-in.

## Generate or edit

- **Generate** a new image from the prompt. Images given only for style, composition or mood are references, and the result is still a new image.
- **Edit** when an existing image should change and the rest of it stay the same.
- Name edit targets and references by absolute path in `referenced_image_paths`, at most 5. Look at one you haven't seen with `read` first. Use `num_last_images_to_include` only for an image with no file, such as one an MCP tool returned, with the smallest count of the newest images that covers every target. Never provide both `referenced_image_paths` and `num_last_images_to_include`, and leave out both when there is no input image. If neither reaches an image, ask the user to attach it again.
- For a cutout, set `transparent_background`, which the prompt alone can't do, and keep the alpha channel.
- For several assets or variants, make one call each, with its own prompt.
- The tool takes no size, quality or format. Describe the shape in the prompt, and resize or convert the saved file.

## Prompt

Keep everything the user specified. A detailed request only needs structure. A generic one can take framing, lighting or polish that serves it, never new characters, objects, brands, slogans or colours. Use the lines that help:

```text
Use case: product-mockup
Asset type: landing page hero
Primary request: a minimal hero image of a ceramic coffee mug
Input images: Image 1: style reference
Scene/backdrop: plain studio surface
Subject: one matte mug
Style/medium: clean product photography
Composition/framing: wide, with empty space for the headline
Lighting/mood: soft studio light
Color palette: warm neutrals
Materials/textures: matte ceramic
Text (verbatim): "Slow mornings"
Constraints: no logos, no other text, no watermark
Avoid: clutter
```

- Quote exact text, say how and where it is set, and spell an unusual word letter by letter.
- In an edit, give each image's role and repeat `change only X; keep Y unchanged` on every pass.
- `references/prompting.md` has a tip for each use case, and `references/sample-prompts.md` a full prompt to copy. Read the part you need.

## Finish

1. Check the result: subject, style, composition, text, and whatever had to stay. Fix one thing at a time.
2. The tool saves each image in this session's generated-images folder and names the file. Copy an image the project uses to where the user said, or into the workspace, and update the code that uses it. Leave a preview where it is: the user already sees it.
3. Never overwrite an asset the user didn't ask to replace. Save `hero-v2.png` beside it.
4. Report the saved paths and the final prompt.

## The fallback CLI

`scripts/image_gen.py` calls the Image API and bills the user's `OPENAI_API_KEY`. Use it only when the user asks for the CLI, the API, a certain model or a mask. An ordinary size, quality or file path is no reason to, and neither is the word "batch". If `imagegen` fails or isn't there, say this fallback exists and wait for a yes.

Read `references/cli.md` before running it, and `references/image-api.md` for models, sizes, masks and transparency. Never edit the script, never ask for a key in the chat, and ask before using `gpt-image-1.5` unless the user named it. `scripts/remove_chroma_key.py` cuts out a flat-colour background locally.
