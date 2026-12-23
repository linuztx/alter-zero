<!-- Adapted from OpenAI Codex's imagegen skill (Apache-2.0, see ../LICENSE.txt): changed and shortened for Alter Zero's `imagegen` tool and paths. -->

# Prompting

For the built-in `imagegen` tool and the fallback CLI alike.

## Every prompt

- Go from scene to subject, details, then constraints, and say what the image is for (an ad, a UI mock, an infographic): that sets its polish. Short labeled lines beat a long paragraph.
- Say `photorealistic` when that is the goal, and name real texture: pores, wrinkles, worn fabric, grain.
- Give the framing and viewpoint (close-up, wide, top-down) when they matter, and ask for empty space where text or UI will go. Choose left or right only when the layout does.
- For people, say how much of the body shows, where they look and what their hands do.
- Put exact text in quotes with its font, size, colour and place, and ask for no other text.
- Say what must not change. In an edit, repeat it on every pass, or the image drifts.
- Start simple, then change one thing at a time.

## Input images

Label each by index and role: `Image 1: edit target`, `Image 2: style reference`. Not every image is there to be edited. To combine them, say what goes where: `place the subject from Image 2 into Image 1`.

## Generate, by use case

- `photorealistic-natural`: a moment caught by a real camera. Name the lens, light and framing, and avoid a staged look.
- `product-mockup`: the product, its materials, a clean silhouette and a readable label.
- `ui-mockup`: the fidelity first (shippable, or a wireframe), then layout, hierarchy and real controls. No concept-art words.
- `infographic-diagram`: the audience, the reading order and every label, word for word.
- `scientific-educational`: the audience, what it teaches, the labels it needs and the facts it must respect.
- `ads-marketing`: a creative brief, with the brand, audience, mood, scene and exact tagline.
- `productivity-visual`: the exact artifact (slide, chart, workflow), its real data and labels, and readable type.
- `logo-brand`: simple and scalable, with a strong silhouette and balanced empty space.
- `illustration-story`: the panels or beats, with one concrete action each.
- `stylized-concept`: the style, finish and rendering (3D, painterly, clay), with no new story elements.
- `historical-scene`: the place and date, with clothes, props and setting that match.

## Edit, by use case

- `text-localization`: change only the words. Keep the layout, type and spacing.
- `identity-preserve`: lock the face, body, pose, hair and expression. Match light and shadow.
- `precise-object-edit`: say exactly what goes or what replaces it. Keep everything around it.
- `lighting-weather`: change only light, shadow, air and weather. Keep the shapes and framing.
- `background-extraction`: a clean cutout on a genuinely transparent background, fine edges kept, no halo.
- `style-transfer`: the palette, texture and brushwork to keep, what changes, and `no extra elements`.
- `compositing`: what moves where, with matching light, perspective and scale.
- `sketch-to-render`: keep the sketch's layout, proportions and perspective, and add only materials and light.

`sample-prompts.md` has a full prompt for most of these.
