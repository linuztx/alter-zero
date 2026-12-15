# Technical credits

Alongside the projects acknowledged in the [README](../README.md#acknowledgements), Alter Zero uses these protocols, libraries, and visual resources:

- The [Model Context Protocol](https://modelcontextprotocol.io) for the standard that connects the agent to external tools and services.
- [ratatui-image](https://github.com/benjajaja/ratatui-image) for rendering images inside the terminal.
- [tokio](https://tokio.rs) for the asynchronous event loop.
- [Kali Linux](https://www.kali.org/docs/containers/official-kalilinux-docker-images/) for the official `kali-rolling` image the headless container is built on.
- [syntect](https://github.com/trishume/syntect) and [two-face](https://github.com/CosmicHorrorDev/two-face) for syntax highlighting.
- OpenAI's [tiktoken](https://github.com/openai/tiktoken), whose `o200k_base` and `cl100k_base` vocabularies Alter Zero's token estimate was fitted against.
- OpenAI's [Codex](https://github.com/openai/codex), whose `imagegen` system skill (Apache-2.0) is the built-in `imagegen` skill, whose client-side image tool the `imagegen` tool follows, and whose goal continuation prompt (Apache-2.0) the `/goal` continuation note adapts (`prompts/goal_continuation.md`).
- [Catppuccin](https://catppuccin.com), [Dracula](https://draculatheme.com), [Nord](https://www.nordtheme.com), [Gruvbox](https://github.com/morhetz/gruvbox), [Solarized](https://ethanschoonover.com/solarized), [Monokai](https://monokai.nl), and One Dark for the palettes behind the themes.

Thanks to [@yxxbc](https://github.com/yxxbc) for proposing that Alter Zero’s documentation be organized into topic folders in [PR #30](https://github.com/linuztx/alter-zero/pull/30).
