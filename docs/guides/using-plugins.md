# Plugins

A plugin bundles things the agent can use: skills, prompts that work like
commands, subagents, hooks and MCP servers. Alter Zero installs Agent Plugins,
Claude Code plugins and Codex plugins from marketplaces, catalogs that live in
a GitHub repository, behind any git URL, or in a folder on your machine.

## Add a marketplace

Run `/plugins` and go to the **+ Add** tab (**←/→** switch tabs). Two official
catalogs are offered there, one Enter away:

| Marketplace | Source |
| --- | --- |
| Claude Code's official plugin directory | `anthropics/claude-plugins-official` |
| Codex's official plugin directory | `openai/plugins` |

Or type a source and press **Enter**:

| You type | What is added |
| --- | --- |
| `owner/repo`, optionally `owner/repo@ref` | That GitHub repository, at a branch or tag if you give one |
| A git URL (`https://…`, `ssh://…`, `git@host:path`), optionally with `#ref` | That repository |
| A path such as `~/work/plugins`, `./plugins`, or `C:\work\plugins` on Windows | That folder, read in place, so edits show up without updating |

Once the catalog is ready, `/plugins` opens the new marketplace's tab.
If you've already moved to another tab or started editing, it leaves you there.

From the shell, the same is:

```bash
az plugin marketplace add anthropics/claude-plugins-official
```

Repositories are fetched with your own `git`, so a private repository works
when your Git credentials or SSH agent already give you access. On native
Windows, put Git for Windows' `git.exe` on `PATH`. A marketplace kept in a
local directory does not need Git.

A catalog at `.agents/plugins/marketplace.json` in the project you're working
in, or in your home folder, is listed without being added. It is marked
`found in this project, not added`, and installing a plugin from it adds the
marketplace.

## Install a plugin

`/plugins` has tabs for **All** plugins, the **Installed** ones, one per
marketplace, and **+ Add**. Type to search, press **Enter** on a plugin to open
its page, and choose **Install**.

| Mark | Meaning |
| --- | --- |
| `✔ enabled` | Installed and on in this directory |
| `◯ disabled` | Installed, but off in this directory |
| `+ available` | Not installed yet |
| `▲ update` | A newer version is available |
| `✘ not loaded` | Installed, but it can't be loaded; its page says why |
| `– unavailable` | Its source can't be fetched |

From the shell, name the plugin, adding `@<marketplace>` when more than one
marketplace lists it:

```bash
az plugin install context7@claude-plugins-official
```

## What a plugin adds

| A plugin's… | Becomes | Called |
| --- | --- | --- |
| Skill | A skill | `$plugin:skill` |
| Command | A skill (plugin commands are not slash commands here) | `$plugin:command` |
| Agent | A subagent type | `plugin:agent` |
| Hook | A hook, after yours and the project's | |
| MCP server | A server under **Plugin** in `/mcp` | `plugin:<plugin>:<server>` |

A plugin's agents always run on your session's model. If two enabled plugins
share a name, the second is marked `✘ not loaded`.

## What has to be trusted

A plugin's skills, commands and agents work as soon as it's installed. Its
hooks and MCP servers can run programs, so they wait for your approval in the
same review that covers project hooks and servers
([how it works](permissions-and-safety.md#nothing-runs-on-its-own-unseen)).
Installing from `/plugins` opens that review straight away; installing from the
shell leaves it for the next time Alter Zero starts. Updating or reinstalling
an app-managed copy gives it a new directory. Review its hooks and servers
again, even if the commands look the same: the scripts they run can change.
A plugin loaded directly from a local folder stays in place.

Every plugin's page carries the same warning: plugins can run code on your
computer, so install only plugins you trust.

## Turn a plugin off in one directory

An installed plugin is on in every directory until you turn it off there. In
`/plugins`, press **Space** on an installed plugin, or use **Disable in this
directory** on its page. From the shell, `az plugin disable <plugin>`
acts on the directory you run it in. If another chat replaces the plugin
before your change is saved, check the new copy in `/plugins` and choose
again. Your earlier choice won't apply to the replacement.

## Update and remove

| To | In `/plugins` | From the shell |
| --- | --- | --- |
| Update a plugin | **Update** on its page | `az plugin update <plugin>` |
| Update every plugin | | `az plugin update` |
| Fetch a marketplace's newest catalog | **Ctrl+U** on its tab | `az plugin marketplace update [<name>]` |
| Uninstall a plugin | **Uninstall** on its page | `az plugin uninstall <plugin>` |
| Remove a marketplace | **Ctrl+R** on its tab | `az plugin marketplace remove <name>` |

Uninstalling deletes the plugin's copy and its data folder. Removing a
marketplace also uninstalls every plugin installed from it. The page asks you
to confirm first, but `plugin marketplace remove` doesn't. If the registry
can't be saved, the previous installation and its data are restored. A
marketplace that's a folder on your machine is always current, so it never
needs updating.

**Esc** can cancel an install, marketplace addition or Git update while it
waits for another writer. Once it starts changing the live files, it finishes
or rolls back. A new chat in `/agents` waits for the change to finish
before starting plugins. **Esc** cancels opening the chat, not the other
writer's change. Already running chats remain accessible.

If **Couldn't reload plugins** names a lock file or `plugins.json`, check
its permissions and fix any JSON errors. An unreadable registry doesn't
turn off unrelated plugins. If you disabled one, it can stay off until
Alter Zero verifies a later enable, even if the CLI already saved it.
Alter Zero retries failed reads within 30 seconds; reopen `/plugins` to
try immediately. Don't repeat a change that succeeded.

If a plugin folder or its manifest is temporarily unreadable after a
change, restore access. Alter Zero retries automatically, including any
pending review in the chat that made the change. Open chats can keep using
the same enabled copy. A disabled or removed plugin never returns on retry.
For an invalid manifest, check the plugin's page and correct the definition.
Then choose **Disable in this directory** and **Enable in this directory**
to load it again. A plugin in a local marketplace folder with no manifest
of its own takes one from the marketplace's catalog, so its page may name
`marketplace.json` as the file to fix.

If you see **Cleanup incomplete**, the change succeeded but some old files
couldn't be deleted. The warning names the old copy or staging folder.
On a short terminal, scroll up before pressing another key. The CLI prints
the warning on stderr and still exits with `0` if stderr is unavailable.

In a [shared chat](commands-and-keys.md#in-a-shared-live-chat), either
terminal can browse plugins and turn installed plugins on or off for the
project. Use the original terminal to install, update or uninstall a plugin,
or to add, update or remove a marketplace. These changes affect other projects.

Changes apply to the other chats running in the same instance, even while
you're away from them. Turning off a plugin also disconnects its MCP servers.
Switching chats doesn't undo an operation in progress. A new or changed
server still needs your approval in the original terminal. If the review
is delayed, return to the chat where you made the change. New items don't
change a review page you're already answering. If two chats enable the
same plugin at once, the first change gets the review. The other chat
asks you to check the updated row.

If another chat updates the catalog, the plugin page keeps the highlighted
action or selects **Back** if that action is gone. A queued update or
removal won't act on a replacement. If the plugins a marketplace removal
would delete have changed, review the new list and confirm again.

## Manage plugins from the command line

```text
az plugin install <plugin>[@<marketplace>]
az plugin uninstall <plugin>[@<marketplace>]
az plugin update [<plugin>[@<marketplace>]]
az plugin enable <plugin>[@<marketplace>]
az plugin disable <plugin>[@<marketplace>]
az plugin list [--available]
az plugin marketplace add <source>
az plugin marketplace list
az plugin marketplace update [<name>]
az plugin marketplace remove <name>
```

`plugin list` shows what's installed and whether it's on in this directory;
`--available` lists everything the marketplaces offer. `enable` and `disable`
act on the current directory, so `cd` to the project first. The commands exit
with `0` on success, `1` when something failed, and `2` for a mistake in the
command line.

## Where plugins live

Plugins are kept under `~/.alter-zero/`: the list of marketplaces and installed
plugins in `plugins.json`, and the downloaded copies and each plugin's data
under `plugins/`. `ALTER_ZERO_PLUGINS_DIR` moves both. To start a run without
any plugins, set `ALTER_ZERO_PLUGINS=0`.

## What isn't supported

- Plugins whose marketplace entry fetches them from npm, an archive or a
  command are listed with the reason but can't be installed.
- Dependencies between plugins, plugin settings (`userConfig`), automatic
  updates, and installing a plugin for one project only.
- LSP servers, output styles and themes that a plugin contains are not used.

## Related

- [Skills](using-skills.md) and [Subagents](using-subagents.md): what a
  plugin's skills, commands and agents become.
- [Hooks](using-hooks.md) and [MCP servers](using-mcp-servers.md): what plugin
  hooks and servers can do once trusted.
- [docs/extensions/plugins.md](../extensions/plugins.md): how plugin support is
  built.
