<!-- Adapted from OpenAI Codex's imagegen skill (Apache-2.0, see ../LICENSE.txt): shortened, and changed for Alter Zero's `imagegen` tool and paths. -->

# Prompting

For the `imagegen` tool and the fallback CLI alike.

## Any image

- Order the prompt: scene, subject, details, constraints, intended use. The use (an
  ad, a UI mockup, an infographic) sets the level of polish.
- Give the framing and viewpoint (close-up, wide, top-down), and say where empty
  space is needed for copy. Leave left and right open unless the layout decides.
- For a photo, write `photorealistic` and ask for real texture: pores, wrinkles,
  worn fabric, grain, small imperfections.
- For people, say how much of the body shows, where they look and what their hands
  do (`full body visible`, `looking down at the book`).
- For text, quote it or write it in CAPITALS, ask for it verbatim with no other
  characters, and give its font style, size, colour and place. Spell unusual words
  letter by letter.
- Number each input image and give its role (`Image 1: edit target`,
  `Image 2: style reference`), and say how they combine (`place the subject from
  Image 2 into Image 1`). Not every image you are given is one to edit.
- For an edit, write `change only X; keep Y unchanged`, and repeat it each round.
- Start simple, then change one thing at a time.

## By use case

`Use case: <name>` can open the prompt, and the CLI takes it as `--use-case`.
`sample-prompts.md` has an example of nearly every one.

New images:

- `photorealistic-natural`: a real photo caught in the moment. Name the lens, light
  and framing, and avoid studio polish.
- `product-mockup`: the product, its materials, a clean silhouette and a label that
  can be read.
- `ui-mockup`: say first whether it is a wireframe or a finished screen, then the
  layout, the hierarchy and real interface elements. No concept-art words.
- `infographic-diagram`: the audience, the flow, and every label, verbatim.
- `scientific-educational`: the audience, the lesson, the labels, what has to be
  accurate, arrows and white space.
- `ads-marketing`: a creative brief: brand, audience, mood, scene and the exact
  tagline.
- `productivity-visual`: name the thing (slide, chart, workflow), its canvas and
  hierarchy, and give it real labels and data.
- `logo-brand`: simple and scalable, a strong silhouette, balanced empty space and
  no ornament.
- `illustration-story`: the panels or beats, one concrete action in each.
- `stylized-concept`: the style, the material finish and the rendering (3D, painted,
  clay), with no new story.
- `historical-scene`: the place and date, with clothes, props and setting to match.

Edits:

- `text-localization`: change only the words. Keep the layout, type and spacing.
- `identity-preserve`: lock the face, body, pose, hair and expression, and match the
  light and shadows.
- `precise-object-edit`: say exactly what to remove or replace, and keep the texture
  and light around it.
- `lighting-weather`: change the light, shadows, air and weather, never the geometry,
  the framing or who is in it.
- `background-extraction`: a clean cutout on a transparent background, with fine
  edges and label text kept, no halo and no restyling.
- `style-transfer`: name the style to keep (palette, texture, brushwork) and what
  changes, and add `no extra elements`.
- `compositing`: say what moves where, by image number, and match light, perspective
  and scale. Keep the base framing.
- `sketch-to-render`: keep the layout, proportions and perspective, choose materials
  and light, and add nothing.
