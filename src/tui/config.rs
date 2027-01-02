//! What the boundary reads out of the environment before anything runs: the
//! provider table, the API-key store, the persisted `/model` selection,
//! `/settings` knobs and `/mascot`/`/spinner` looks (each per working
//! directory, `docs/config/per-directory-state.md`), the per-project permission
//! rules, and where each of those files lives.
//!
//! Everything here is a *lookup* — resolve a path, read a file, merge the
//! process environment over it — with no state of its own, so the loop can
//! call any of it at any time. The rule the whole module follows is
//! dotenv's: a real process env var wins over a stored value, and an empty
//! value counts as unset (see [`resolve_env`]).
//!
//! The formats themselves are pure and live in the library (`llm::config`'s
//! `ProvidersFile`/`EnvFile`/`Settings`, `settings::SettingsFile`,
//! `permission::PermissionsFile`); this module owns only the filesystem and
//! `std::env` side of them. Writes are best-effort by design: a read-only home
//! must never kill the TUI, so [`save_selection`] / [`save_setting`] /
//! [`save_permissions`] swallow their errors.
//!
//! See `docs/llm/llm.md`, `docs/tools/permissions.md`, `docs/sessions/checkpoint.md`.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use alter_zero::app::{
    LocalChoice, Look, LookFile, ProviderChoice, SigninKind, SubscriptionChoice,
};
use alter_zero::checkpoint;
use alter_zero::llm::config::Provider;
use alter_zero::llm::model_cache::{self, CachedListing};
use alter_zero::llm::{
    self, AuthScheme, EnvFile, ModelConfig, ModelSelection, ProvidersFile, ReasoningSupport,
    Selection, Settings, ThinkingMode, ThinkingSettings,
};
use alter_zero::permission::{PermissionMode, PermissionRules, PermissionsFile, SkillScope};
use alter_zero::scratchpad;
use alter_zero::settings::{SessionSettings, SettingKey, SettingsFile};
use alter_zero::stream;
use alter_zero::terminal_title;
use alter_zero::ui;
use alter_zero::warnings::{ConfigFile, FileFault};

use super::host::{self, local_date, os_context, user_context};

/// Is the built-in dummy backend forced on? (`ALTER_ZERO_DUMMY` set to a truthy
/// value). Keeps `smoke.sh` — which sets nothing — on the dummy, and lets a
/// developer force it even with a key configured. See `docs/llm/llm.md`.
pub(crate) fn dummy_forced() -> bool {
    std::env::var("ALTER_ZERO_DUMMY").ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// The user's own provider file — `{config_home}/providers.toml`, beside the
/// `.env` store its keys go to (`docs/providers/user-providers.md`). `None` with no
/// config home: the built-ins alone.
pub(crate) fn user_providers_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("providers.toml"))
}

/// Read the provider table, and what was wrong with the file it came from —
/// one row per problem, each led by the file (`~`-relative), for the warning
/// that says so (`docs/providers/user-providers.md`):
///
/// - `ALTER_ZERO_PROVIDERS_FILE` names a file that stands **alone**: its
///   providers and none of the built-ins, which is what keeps a smoke run
///   hermetic.
/// - Otherwise the built-in providers with the user's own
///   [`user_providers_path`] laid over them: new ids added, shipped ones
///   patched key by key. No such file is the normal case, and no issue.
///
/// `in_use` is a running session's provider, kept when a re-read no longer
/// gives a usable definition of it — `ProvidersFile::with_user_layer`'s rule.
///
/// Never `./providers.toml`. The working directory is a checkout the user may
/// not have written, and a provider block there could send a stored key to a
/// host of its choosing before the first frame — the startup capability probe
/// lists models unasked. That is the risk the startup review exists for
/// (`docs/config/project-config.md`), so the file is read from the config home only.
///
/// # Errors
/// Why the file could not be used at all — unreadable, not TOML, no table of
/// providers — led by the file. What stands instead is the caller's:
/// [`startup_providers`] at launch, the session's own table on a re-read.
///
/// Boundary code — env + filesystem; the layering is
/// `ProvidersFile::with_user_layer`'s.
pub(crate) fn load_providers(
    home: Option<&Path>,
    in_use: Option<(&str, &Provider)>,
) -> Result<(ProvidersFile, Vec<String>), String> {
    let standalone = alter_zero::env_paths::var("ALTER_ZERO_PROVIDERS_FILE")
        .filter(|path| !path.as_os_str().is_empty());
    let Some(path) = standalone.clone().or_else(user_providers_path) else {
        // No config home: no file of the user's own to lay over the
        // built-ins.
        return ProvidersFile::with_user_layer("", in_use);
    };
    let shown = ui::display_cwd(&path, home);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        // Most sessions have no file of their own: the built-ins, nothing
        // said — and a file deleted mid-session is no file.
        Err(err) if err.kind() == io::ErrorKind::NotFound && standalone.is_none() => String::new(),
        Err(err) => return Err(format!("{shown}: {err}")),
    };
    let read = if standalone.is_some() {
        ProvidersFile::standalone(&text, in_use)
    } else {
        ProvidersFile::with_user_layer(&text, in_use)
    };
    match read {
        Ok((table, issues)) => {
            let issues = issues
                .into_iter()
                .map(|issue| format!("{shown}: {issue}"))
                .collect();
            Ok((table, issues))
        }
        Err(reason) => Err(format!("{shown}: {reason}")),
    }
}

/// The provider table a session starts on — [`load_providers`]'s, or the
/// built-ins when the file can't be used at all, its row saying so.
pub(crate) fn startup_providers(home: Option<&Path>) -> (ProvidersFile, Vec<String>) {
    load_providers(home, None).unwrap_or_else(|reason| {
        let issue = format!("{reason} — using the built-in providers");
        (ProvidersFile::builtin(), vec![issue])
    })
}

/// The environment variable a provider's API key is read from (its `api_key_env`
/// or the sanitized `<ID>_API_KEY` default), for both the key lookup and the
/// "set X" hint.
pub(crate) fn key_env_name(providers: &ProvidersFile, provider: &str) -> String {
    providers.get(provider).map_or_else(
        || alter_zero::llm::config::default_key_env(provider),
        |p| p.key_env(provider),
    )
}

/// A value from the real process environment (which wins, dotenv-style) or the
/// loaded `.env` store, ignoring empty values.
pub(crate) fn resolve_env(env_file: &EnvFile, name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| {
            env_file
                .get(name)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        })
}

/// Resolve a provider's API key: its own env var (process env then `.env`),
/// else the name that variable had before a rename (a token stored under
/// `OPENAI_CHATGPT_REFRESH_TOKEN` still signs in — `docs/providers/chatgpt.md`), else
/// the generic `ALTER_ZERO_API_KEY`, where the provider [takes
/// it](takes_shared_key). Empty values count as unset.
pub(crate) fn resolve_api_key(
    providers: &ProvidersFile,
    env_file: &EnvFile,
    provider: &str,
) -> Option<String> {
    let key_env = key_env_name(providers, provider);
    resolve_env(env_file, &key_env)
        .or_else(|| {
            alter_zero::llm::chatgpt::legacy_key_env(&key_env)
                .and_then(|legacy| resolve_env(env_file, legacy))
        })
        .or_else(|| {
            takes_shared_key(providers, provider)
                .then(|| resolve_env(env_file, "ALTER_ZERO_API_KEY"))
                .flatten()
        })
}

/// Does the generic `ALTER_ZERO_API_KEY` stand in for a key this provider
/// has none of? Not where a key is optional: that is a server on this machine
/// or the network, the shared key is a hosted provider's, and one that
/// resolved would both configure a server nobody set up and hand the key to
/// whatever listens on its port (`docs/providers/local-models.md`).
pub(crate) fn takes_shared_key(providers: &ProvidersFile, provider: &str) -> bool {
    providers
        .get(provider)
        .is_none_or(|provider| !provider.auth.key_optional())
}

/// Build the resolved [`ModelConfig`] for a provider/model (with the resolved
/// key + temperature + thinking mode + vision support + context window
/// merged in), or `None` when the provider isn't in the file. `thinking` is
/// the mode riding the request payload — `None` for a model with no
/// reasoning (or a fetch that doesn't care, like the `/models` listing). See
/// `docs/llm/reasoning.md`. `vision` is the model's known image-input support —
/// `Some(false)` makes the backend degrade attachments instead of letting
/// the provider fail the turn; `None` = unknown, attach optimistically. See
/// `docs/tools/tools.md`. `context` is the window the session gauges against,
/// which the Ollama wire sends as `options.num_ctx` (`docs/providers/ollama.md`).
///
/// A provider whose base is environment-configurable (`api_base_env` —
/// Ollama's `OLLAMA_HOST`) has that variable resolved here, the way the key
/// is: the process env first, then the `.env` store.
#[allow(clippy::too_many_arguments)] // the capability trio plus the window, resolved together
pub(crate) fn model_config_for(
    providers: &ProvidersFile,
    env_file: &EnvFile,
    provider: &str,
    model: &str,
    temperature: Option<f32>,
    thinking: Option<ThinkingMode>,
    vision: Option<bool>,
    context: Option<u64>,
    service_tier: Option<String>,
) -> Option<ModelConfig> {
    let sel = Selection {
        provider_id: provider.to_string(),
        model: model.to_string(),
        api_key: resolve_api_key(providers, env_file, provider),
        temperature,
        thinking,
        vision,
        context,
        api_base: resolve_api_base(providers, env_file, provider),
        cache_key: Some(session_cache_key().to_string()),
        service_tier,
    };
    providers.model_config(&sel)
}

/// A provider's environment-configured base (`api_base_env`), when the file
/// names such a variable and it resolves (process env, then `.env`). `None`
/// leaves the file's base in force.
pub(crate) fn resolve_api_base(
    providers: &ProvidersFile,
    env_file: &EnvFile,
    provider: &str,
) -> Option<String> {
    let var = providers.get(provider)?.api_base_env.as_deref()?;
    resolve_env(env_file, var)
}

/// The per-session cache-affinity key every backend build shares, minted once
/// per process (pid + startup time — unique enough for a routing hint whose
/// caches live minutes). Sent as `prompt_cache_key` (and OpenRouter's
/// `session_id`) so this session's requests keep landing on the same
/// provider/server and hitting its warm prompt cache; a fresh key on the next
/// run just means one cold request. Boundary code — the time read stays out
/// of the pure core (see `docs/llm/prompt-caching.md`).
pub(crate) fn session_cache_key() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        format!("alter-zero-{}-{now}", std::process::id())
    })
}

/// The **API-key** rows the `/login` flow shows: every provider whose key is
/// pasted, tagged with its env var and whether one already resolves (the ✓).
/// A subscription provider is excluded — it is signed in to, not keyed, and
/// listing it beside the others would offer a key field for a flow that has
/// none — and so is a server whose key is optional: it is pointed at, under
/// **Sign in with a local model** ([`local_choices`]). See `docs/llm/llm.md`,
/// `docs/providers/copilot.md` and `docs/providers/local-models.md`.
pub(crate) fn provider_choices(
    providers: &ProvidersFile,
    env_file: &EnvFile,
) -> Vec<ProviderChoice> {
    choices_where(providers, env_file, |p| p.auth == AuthScheme::ApiKey)
}

/// **Every** provider, however it authenticates — what the `/model` picker
/// fetches from. Deliberately not [`provider_choices`]: that one answers
/// "which providers does `/login` offer a key field for?", and a signed-in
/// GitHub Copilot is exactly the provider that has models and no key field.
pub(crate) fn all_provider_choices(
    providers: &ProvidersFile,
    env_file: &EnvFile,
) -> Vec<ProviderChoice> {
    choices_where(providers, env_file, |_| true)
}

/// The shared build behind both: one row per provider the predicate keeps.
fn choices_where(
    providers: &ProvidersFile,
    env_file: &EnvFile,
    keep: impl Fn(&Provider) -> bool,
) -> Vec<ProviderChoice> {
    providers
        .ids()
        .into_iter()
        .filter(|id| providers.get(id).is_some_and(&keep))
        .map(|id| {
            let provider = providers.get(&id);
            let name = provider.map_or_else(|| id.clone(), |p| p.name.clone());
            let configured = is_configured(providers, env_file, &id);
            // What the key step introduces the provider with, and where its
            // keys are made: both come from the file, so adding a provider is
            // still one `[providers.<id>]` block (`docs/llm/llm.md`).
            let description = provider
                .and_then(|p| p.description.clone())
                .unwrap_or_default();
            let key_url = provider
                .and_then(|p| p.api_key_url.clone())
                .unwrap_or_default();
            ProviderChoice {
                env_var: key_env_name(providers, &id),
                id,
                name,
                configured,
                description,
                key_url,
            }
        })
        .collect()
}

/// Is a provider configured — the `/login` row's ✓, and whether `/model`
/// fetches from it? A key resolving, for any provider. A provider that needs
/// no key is configured by being *pointed at* instead: its host variable
/// resolving (`OLLAMA_HOST`, `LMSTUDIO_HOST`, which `/login` writes once the
/// connection test passes), or the environment naming it the active provider
/// outright (`docs/providers/local-models.md`). Without that rule every `/model` open
/// would fetch from a server most users don't run and paint its refusal in
/// red. And a keyless provider naming no host variable at all — a local
/// llama.cpp or vLLM server a user described in their own file — is
/// configured by that description alone (`docs/providers/user-providers.md`).
fn is_configured(providers: &ProvidersFile, env_file: &EnvFile, id: &str) -> bool {
    if resolve_api_key(providers, env_file, id).is_some() {
        return true;
    }
    // An explicit selection can point at a keyless server. It cannot
    // supply a missing credential after /logout.
    let Some(local) = providers.get(id).filter(|p| p.auth.key_optional()) else {
        return false;
    };
    local.configured_by_definition()
        || local
            .api_base_env
            .as_deref()
            .is_some_and(|var| resolve_env(env_file, var).is_some())
        || std::env::var("ALTER_ZERO_PROVIDER")
            .ok()
            .is_some_and(|env| alter_zero::llm::chatgpt::canonical_provider_id(&env) == id)
}

/// The **local model** rows the `/login` flow shows: every provider whose key
/// is optional — a server the user runs (Ollama, LM Studio, a keyless one of
/// their own) — with what its page needs: the variable its address is saved
/// under, the address in force (that variable's value, else the file's own
/// server address, the API path left for the config to add back), and the
/// variable a token would go to. See `docs/providers/local-models.md`.
pub(crate) fn local_choices(providers: &ProvidersFile, env_file: &EnvFile) -> Vec<LocalChoice> {
    providers
        .providers
        .iter()
        .filter(|(_, p)| p.auth.key_optional())
        .map(|(id, p)| {
            let host = match &p.api_base_env {
                // Shown as stored: it is what the user (or `/login`) wrote.
                Some(var) => resolve_env(env_file, var).unwrap_or_else(|| own_address(p)),
                // Fixed by the block: the base itself, which is what is tested.
                None => p.kwargs.api_base.trim().trim_end_matches('/').to_string(),
            };
            LocalChoice {
                id: id.clone(),
                name: p.name.clone(),
                description: p.description.clone().unwrap_or_default(),
                install_url: p.api_key_url.clone().unwrap_or_default(),
                configured: is_configured(providers, env_file, id),
                host_env: p.api_base_env.clone(),
                host,
                token_env: key_env_name(providers, id),
            }
        })
        .collect()
}

/// A local server's own address, as its block names it — the server, without
/// the API path the config adds back (`http://127.0.0.1:1234` for LM Studio's
/// `…/v1`); Ollama's base, in its own grammar, is its address already. What
/// the `/login` field offers when nothing is stored, and the example a typo
/// is answered with (`docs/providers/local-models.md`).
pub(crate) fn own_address(provider: &Provider) -> String {
    let base = provider.kwargs.api_base.trim();
    if provider.wire_api == llm::WireApi::Ollama {
        base.to_string()
    } else {
        llm::local::server_address(base, base)
    }
}

/// The **subscription** rows the `/login` flow shows: every provider whose
/// `auth` names a sign-in flow, described by the file and tagged with whether
/// a token already resolves. See `docs/providers/copilot.md`.
pub(crate) fn subscription_choices(
    providers: &ProvidersFile,
    env_file: &EnvFile,
) -> Vec<SubscriptionChoice> {
    providers
        .providers
        .iter()
        .filter(|(_, p)| p.auth.is_subscription())
        .map(|(id, p)| SubscriptionChoice {
            id: id.clone(),
            name: p.name.clone(),
            description: p.description.clone().unwrap_or_default(),
            configured: resolve_api_key(providers, env_file, id).is_some(),
            kinds: signin_kinds(p.auth),
        })
        .collect()
}

/// Which sign-in pages a scheme offers, the first being its default. The
/// provider file decides, so a row's page is never guessed from what the
/// flow happens to have filled in yet — and a scheme listing two puts the
/// choice to the user (`KeyStep::SigninMethod`).
fn signin_kinds(auth: AuthScheme) -> Vec<SigninKind> {
    match auth {
        // The browser by default, and OpenAI's device code for a headless
        // machine — the two flows Codex itself offers (`docs/providers/chatgpt.md`).
        AuthScheme::ChatGptCodex => vec![SigninKind::BrowserLink, SigninKind::DeviceCode],
        // A browser page with a link and a wait (`docs/providers/claude.md`,
        // `docs/providers/antigravity.md`).
        AuthScheme::AnthropicConsole | AuthScheme::GoogleAntigravity => {
            vec![SigninKind::BrowserLink]
        }
        // One flow each, a device code: GitHub's own for Copilot, Cline's
        // WorkOS one, which is also the way its extension and CLI sign in
        // (`docs/providers/cline.md`), and the one Grok's own CLI runs for xAI — which
        // works over SSH and in a container, with no callback to reach
        // (`docs/providers/xai.md`). Meta Muse shares its device page
        // (`docs/providers/meta.md`).
        AuthScheme::GithubCopilot
        | AuthScheme::ClineAccount
        | AuthScheme::XaiGrok
        | AuthScheme::MetaMuse => {
            vec![SigninKind::DeviceCode]
        }
        AuthScheme::ApiKey | AuthScheme::OptionalKey => vec![SigninKind::DeviceCode],
    }
}

/// The app's config home — where the `.env` key store and `config.json` live:
/// `ALTER_ZERO_CONFIG_DIR`, else `~/.alter-zero`, else `None` (no home or
/// override, so file persistence is disabled). Every per-user file resolves
/// under it — `providers.toml`, the `.env` key store, the checkpoints root and
/// the sessions root (`resume::sessions_root`) alike — so moving it moves the
/// whole state dir. See `docs/llm/llm.md`.
pub(crate) fn config_home() -> Option<PathBuf> {
    alter_zero::env_paths::var("ALTER_ZERO_CONFIG_DIR")
        .filter(|dir| !dir.as_os_str().is_empty())
        .or_else(|| host::home_dir().map(|home| home.join(".alter-zero")))
}

/// The `/login` store path: `ALTER_ZERO_ENV_FILE`, else `{config_home}/.env`.
/// Without either, use the process environment only, never the project's `.env`.
pub(crate) fn env_file_path() -> Option<PathBuf> {
    alter_zero::env_paths::var("ALTER_ZERO_ENV_FILE")
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| config_home().map(|dir| dir.join(".env")))
}

/// Load the `.env` key store; an absent or unreadable file yields an empty one.
pub(crate) fn load_env_file(path: Option<&Path>) -> EnvFile {
    path.and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| EnvFile::parse(&text))
        .unwrap_or_default()
}

/// The persisted `/model` selections' path (`{config_home}/config.json`), or
/// `None` when there's no config home — persistence is then disabled. See
/// `docs/llm/llm.md`.
pub(crate) fn settings_file_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("config.json"))
}

/// Where the `/model` picker keeps each provider's listing
/// (`{config_home}/model-cache/`), or `None` when there's no config home —
/// the picker then fetches every list on every open, as it did before the
/// cache. See `docs/llm/model-cache.md`.
pub(crate) fn model_cache_dir() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("model-cache"))
}

/// The listing kept for `provider`, if one was and it reads: an absent,
/// unreadable, oversized-past-[`model_cache::CACHE_FILE_MAX_BYTES`] or
/// corrupt file — or one of another format version — is no cache at all
/// (the `load_settings` posture: never in the way). Read through a buffer,
/// never into one string first (`docs/performance/memory.md`).
pub(crate) fn load_model_listing(dir: &Path, provider: &str) -> Option<CachedListing> {
    let file = std::fs::File::open(dir.join(model_cache::file_name(provider))).ok()?;
    let reader = io::BufReader::new(io::Read::take(file, model_cache::CACHE_FILE_MAX_BYTES));
    CachedListing::read_from(reader, provider)
}

/// Keep `listing` as `provider`'s, replacing what was kept — written beside
/// the file then renamed over it, so another instance reading at that moment
/// reads the old listing or the new one, never half of either. Best-effort
/// like every write here: a cache that could not be written is a list
/// fetched again next time, never an error the user sees.
pub(crate) fn store_model_listing(dir: &Path, provider: &str, listing: &CachedListing) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let path = dir.join(model_cache::file_name(provider));
    let temp = dir.join(format!(
        ".{}.{}.tmp",
        model_cache::file_name(provider),
        std::process::id()
    ));
    let written = std::fs::File::create(&temp).ok().is_some_and(|file| {
        let mut out = io::BufWriter::new(file);
        listing.write_to(&mut out).is_ok() && io::Write::flush(&mut out).is_ok()
    });
    if !written || std::fs::rename(&temp, &path).is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}

/// Drop what was kept for each of `providers` — a `/login` save just
/// changed what they sign in with or where they point, so their kept lists
/// may be another account's or another server's. Best-effort.
pub(crate) fn forget_model_listings(dir: &Path, providers: &[String]) {
    for provider in providers {
        let _ = std::fs::remove_file(dir.join(model_cache::file_name(provider)));
    }
}

/// Every provider that `var` configures — its key (or token) is stored
/// under it, or its address is read from it. What a `/login` save of `var`
/// changes, and so whose kept lists it makes stale (`docs/llm/model-cache.md`).
pub(crate) fn providers_reading(providers: &ProvidersFile, var: &str) -> Vec<String> {
    providers
        .ids()
        .into_iter()
        .filter(|id| {
            key_env_name(providers, id) == var
                || providers
                    .get(id)
                    .and_then(|p| p.api_base_env.as_deref())
                    .is_some_and(|base| base == var)
        })
        .collect()
}

/// The persisted per-project permissions path
/// (`{config_home}/permissions.json`) — the "don't ask again" command rules
/// and the manual/edit mode, keyed by project directory — or `None` when
/// there's no config home (persistence is then disabled, and every session
/// starts asking afresh). See `docs/tools/permissions.md`.
pub(crate) fn permissions_file_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("permissions.json"))
}

/// Load the permissions file; an absent, unreadable, or corrupt file yields
/// the empty one (the `load_settings` posture — never block startup).
pub(crate) fn load_permissions(path: Option<&Path>) -> PermissionsFile {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| PermissionsFile::parse(&text))
        .unwrap_or_default()
}

/// Persist the session's command allowlist as this project's, keeping the
/// mode its entry saves (`PermissionsFile::record_commands`) — the live rules
/// carry the run's `ALTER_ZERO_PERMISSION_MODE` seed, which is never saved.
pub(crate) fn save_permission_commands(
    path: Option<&Path>,
    project: &str,
    rules: &PermissionRules,
) -> bool {
    save_permissions(path, |file| file.record_commands(project, rules))
}

/// Remember one exact PowerShell script, without rewriting Bash rules or the
/// mode the project saved (`PermissionsFile::record_powershell_script`).
pub(crate) fn save_permission_powershell_script(
    path: Option<&Path>,
    project: &str,
    script: &str,
) -> bool {
    save_permissions(path, |file| file.record_powershell_script(project, script))
}

/// Remember one MCP server's skill in the version the user approved, without
/// touching what else the project allows (`PermissionsFile::record_skill`).
pub(crate) fn save_permission_skill(
    path: Option<&Path>,
    project: &str,
    skill: &SkillScope,
) -> bool {
    save_permissions(path, |file| file.record_skill(project, skill))
}

/// Persist `mode` — one the user picked — as this project's saved mode,
/// keeping its allowlist (`PermissionsFile::record_mode`).
pub(crate) fn save_permission_mode(
    path: Option<&Path>,
    project: &str,
    mode: PermissionMode,
) -> bool {
    save_permissions(path, |file| file.record_mode(project, mode))
}

/// The write both of those make: a read-modify-write — the file is re-read
/// first, so entries other projects wrote meanwhile survive, and `change`
/// moves across only what changed in this project's — best-effort like
/// `save_settings`: a write failure is swallowed (a read-only home must never
/// kill the TUI). Returns whether it wrote over a file that was no use
/// ([`writes_over`]). See `docs/tools/permissions.md`.
fn save_permissions(path: Option<&Path>, change: impl FnOnce(&mut PermissionsFile)) -> bool {
    let Some(path) = path else {
        return false;
    };
    writes_over(ConfigFile::Permissions, path, || {
        let mut file = load_permissions(Some(path));
        change(&mut file);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, file.to_json());
    })
}

/// Run `write`, which writes the app's own file at `path`, and tell whether
/// that put a whole file where one was no use. What the broken one held is
/// gone with it, and what the session runs on is what the file has: there is
/// nothing left to put right (`docs/screen/warnings.md`).
fn writes_over(file: ConfigFile, path: &Path, write: impl FnOnce()) -> bool {
    let broken = config_fault(file, path).is_some();
    write();
    broken && config_fault(file, path).is_none()
}

/// What is wrong with the file at `path`, as `parse` has it — nothing for one
/// that isn't there, which most sessions have none of. For the readers that
/// take a file they can't use for an empty one (`docs/screen/warnings.md`).
pub(crate) fn file_fault(
    path: &Path,
    parse: impl FnOnce(&str) -> Result<(), String>,
) -> Option<FileFault> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).err().map(FileFault::Malformed),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => Some(FileFault::Unreadable(err.to_string())),
    }
}

/// What is wrong with one of the app's own files, which its reader takes for
/// an empty one.
pub(crate) fn config_fault(file: ConfigFile, path: &Path) -> Option<FileFault> {
    file_fault(path, |text| file.problem(text).map_or(Ok(()), Err))
}

/// Load the user's `hooks.json` (`docs/extensions/hooks.md`).
///
/// Returns the parsed file and, when something was wrong with it, what — for
/// the warning (`docs/screen/warnings.md`). Deliberately **not** the `load_permissions` best-effort posture:
/// silently reading a typo'd hooks file as "no hooks" is how a user comes to
/// believe a guard is running when it is not, so a parse failure yields the
/// empty config *and* an error the boundary shows.
///
/// An absent file is not an error — most sessions have none.
pub(crate) fn load_hooks(path: Option<&Path>) -> (alter_zero::hooks::HooksFile, Option<FileFault>) {
    let empty = alter_zero::hooks::HooksFile::default;
    let Some(path) = path else {
        return (empty(), None);
    };
    match std::fs::read_to_string(path) {
        Ok(text) => match alter_zero::hooks::HooksFile::parse(&text) {
            // Every handler remembers this file, so a verdict can name it.
            Ok(file) => (file.with_source(path), None),
            Err(err) => (empty(), Some(FileFault::Malformed(err))),
        },
        // Missing is the normal case; unreadable is worth saying out loud.
        Err(err) if err.kind() == io::ErrorKind::NotFound => (empty(), None),
        Err(err) => (empty(), Some(FileFault::Unreadable(err.to_string()))),
    }
}

/// Whether the project-level `.alter-zero` config layer is discovered at all
/// (`docs/config/project-config.md`) — `ALTER_ZERO_PROJECT_CONFIG`, default on.
/// Falsy = no project hooks/MCP discovery and so nothing of a project's in
/// the startup review — and the smoke suite's hermeticity switch, since its
/// phases run with cwd inside a real checkout.
pub(crate) fn project_config_enabled() -> bool {
    env_flag("ALTER_ZERO_PROJECT_CONFIG")
}

/// `{config_home}/trust.json` — what the user trusted to run
/// (`docs/config/config-review.md`). No override var of its own (the
/// `permissions.json` posture): `ALTER_ZERO_CONFIG_DIR` moves it.
pub(crate) fn trust_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("trust.json"))
}

/// The user's `hooks.json` (`ALTER_ZERO_HOOKS_FILE`, else
/// `{config_home}/hooks.json`) as an **absolute** path — the file's key in
/// `trust.json` (`docs/config/config-review.md`). A relative override kept as
/// written would be one key for a different file in every directory, so a
/// hook trusted in one would be trusted wherever the same relative path
/// named another file.
pub(crate) fn user_hooks_path() -> Option<PathBuf> {
    alter_zero::llm::hooks::hooks_file_path(config_home().as_deref())
        .map(|path| std::path::absolute(&path).unwrap_or(path))
}

/// Load `trust.json` — the [`load_hooks`] posture, for the same reason: a
/// guard file that silently reads as something other than what the user
/// decided must say so. Missing is the normal case; malformed/unreadable
/// **fails closed** (nothing trusted) with what to warn of — and is
/// never written over (`tui::trust`'s `persist`).
pub(crate) fn load_trust_file(
    path: Option<&Path>,
) -> (alter_zero::trust::TrustFile, Option<FileFault>) {
    let closed = |fault| (alter_zero::trust::TrustFile::default(), Some(fault));
    let Some(path) = path else {
        return (alter_zero::trust::TrustFile::default(), None);
    };
    match std::fs::read_to_string(path) {
        Ok(text) => match alter_zero::trust::TrustFile::parse(&text) {
            Ok(file) => (file, None),
            Err(err) => closed(FileFault::Malformed(err)),
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            (alter_zero::trust::TrustFile::default(), None)
        }
        Err(err) => closed(FileFault::Unreadable(err.to_string())),
    }
}

/// The checkpoints root — `ALTER_ZERO_CHECKPOINTS_DIR` (the smoke test points
/// it at a temp dir, the `ALTER_ZERO_SESSIONS_DIR` pattern), else
/// `~/.alter-zero/checkpoints`. `None` disables checkpoints: no home and
/// no override, or a platform whose checkpoint path guards are not supported.
/// Each working directory gets an isolated store ([`checkpoint::store_git_dir`]).
/// See `docs/sessions/checkpoint.md`.
pub(crate) fn checkpoints_root() -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    if let Some(dir) = alter_zero::env_paths::var("ALTER_ZERO_CHECKPOINTS_DIR") {
        return Some(dir);
    }
    config_home().map(|dir| dir.join("checkpoints"))
}

/// Where `/worktree` makes its checkouts (`docs/sessions/worktree.md`):
/// `ALTER_ZERO_WORKTREES_DIR`, else `{config_home}/worktrees`. Absolute,
/// since git makes a checkout from the repository's directory and the pool
/// is compared with absolute paths. A relative override is read against the
/// directory the run started in ([`alter_zero::env_paths`]), so a switch
/// never moves it.
pub(crate) fn worktrees_root() -> Option<PathBuf> {
    alter_zero::env_paths::var("ALTER_ZERO_WORKTREES_DIR")
        .filter(|dir| !dir.as_os_str().is_empty())
        .or_else(|| config_home().map(|dir| dir.join("worktrees")))
        .map(|dir| std::path::absolute(&dir).unwrap_or(dir))
}

/// The platform temp directory (`$TMPDIR`) — `/tmp` under another name, and
/// on macOS a per-user path (`/var/folders/xx/yyy/T`) no fixed list can
/// predict. Fed to [`checkpoint::cwd_scope`] so launching *in* it is refused
/// while a `mktemp -d` project inside it still checkpoints.
pub(crate) fn tmp_dir() -> Option<PathBuf> {
    std::env::var_os("TMPDIR").map(PathBuf::from)
}

// ===== the session's temp layout (docs/tools/scratchpad.md) =====

/// This session's temp root — `{temp}/alter-zero-{uid}/{session}`, the parent
/// of both the agent's scratchpad and the background shells' `tasks` dir. The
/// uid and session id are the boundary's (`host::process_uid`/`session_id`),
/// the shape is the pure [`scratchpad::session_root`]; `TMPDIR` moves the
/// whole tree, since [`std::env::temp_dir`] honours it.
pub(crate) fn session_tmp_root(session: &str) -> PathBuf {
    scratchpad::session_root(&std::env::temp_dir(), host::process_uid(), session)
}

/// Is the scratchpad on? On by default; a falsy `ALTER_ZERO_SCRATCHPAD` turns
/// it off entirely — no directory, no `## Scratchpad` block in the system
/// prompt, and no permission exemption (`docs/tools/scratchpad.md`).
pub(crate) fn scratchpad_enabled() -> bool {
    env_flag("ALTER_ZERO_SCRATCHPAD")
}

/// The session's scratchpad directory, **created**: `ALTER_ZERO_SCRATCHPAD_DIR`
/// puts it at an exact path (the `ALTER_ZERO_SKILLS_DIR` convention), else
/// `{session_root}/scratchpad`.
///
/// `None` means the agent is told about no scratchpad at all: the feature is
/// off, or the directory could not be created. Pointing the model at a path
/// that does not exist — and refusing its writes there in the same breath —
/// is worse than saying nothing, so the whole feature hangs off this one
/// answer (`docs/tools/scratchpad.md`).
pub(crate) fn prepare_scratchpad(session_root: &Path) -> Option<PathBuf> {
    if !scratchpad_enabled() {
        return None;
    }
    let dir = alter_zero::env_paths::var("ALTER_ZERO_SCRATCHPAD_DIR")
        .unwrap_or_else(|| scratchpad::scratchpad_dir(session_root));
    std::fs::create_dir_all(&dir).ok().map(|()| dir)
}

/// Where this session's **pasted images** are saved: `{config_home}/image-cache/{session}`
/// (`clipboard::paste_store_dir`, docs/input/image-paste.md) — under the config
/// home rather than `/tmp`, so a picture pasted today is still there for a
/// `/resume` tomorrow. With no config home at all (no `HOME`, no override)
/// the same layout under the system temp dir. Created by the paste worker,
/// not here: a session that never pastes never makes the folder.
pub(crate) fn paste_store_dir(session: &str) -> PathBuf {
    match config_home() {
        Some(home) => alter_zero::clipboard::paste_store_dir(&home, session),
        None => std::env::temp_dir()
            .join("alter-zero-image-cache")
            .join(session),
    }
}

/// Where this session's **generated images** are saved:
/// `{config_home}/generated_images/{session}` (`docs/tools/imagegen.md`) — durable
/// like the paste folder, so a resumed conversation still shows its
/// pictures, and kept: an image is something the user asked for. With no
/// config home the same layout under the system temp dir. Created by the
/// first image, not here.
pub(crate) fn generated_images_dir(session: &str) -> PathBuf {
    match config_home() {
        Some(home) => home.join("generated_images").join(session),
        None => std::env::temp_dir()
            .join("alter-zero-generated-images")
            .join(session),
    }
}

/// The provider id of the stored **ChatGPT Codex sign-in**, when there is
/// one: its own token variable resolving from the environment or the `.env`
/// store — never the generic `ALTER_ZERO_API_KEY` (`docs/tools/imagegen.md`).
pub(crate) fn chatgpt_signin_id(providers: &ProvidersFile, env_file: &EnvFile) -> Option<String> {
    providers
        .signed_in_with(alter_zero::llm::AuthScheme::ChatGptCodex, |name| {
            resolve_env(env_file, name)
        })
        .map(str::to_string)
}

/// Read `ALTER_ZERO_IMAGE_CACHE_MAX_BYTES`, else
/// [`clipboard::IMAGE_CACHE_MAX_BYTES`]; `0` means no limit.
fn image_cache_cap() -> u64 {
    std::env::var("ALTER_ZERO_IMAGE_CACHE_MAX_BYTES")
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .unwrap_or(alter_zero::clipboard::IMAGE_CACHE_MAX_BYTES)
}

/// Delete the paste folders the image cache can no longer afford
/// (`clipboard::evictable_paste_dirs` — oldest first, empty ones always,
/// never the live session's `keep`), so the store a `/resume` reads from
/// stays bounded without an age rule that would drop a conversation still
/// worth resuming (`docs/input/image-paste.md`).
///
/// Best-effort and **stat-only**: it sums each folder's file sizes without
/// reading a byte, so a store of a few hundred sessions costs milliseconds
/// at startup. A root that isn't there yet is nothing to sweep.
pub(crate) fn sweep_image_cache(keep: &Path) {
    let Some(root) = keep.parent() else {
        return;
    };
    let Ok(read) = std::fs::read_dir(root) else {
        return;
    };
    let entries: Vec<(PathBuf, u64, std::time::SystemTime)> = read
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| {
            let dir = entry.path();
            let bytes = folder_bytes(&dir);
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (dir, bytes, modified)
        })
        .collect();
    for stale in alter_zero::clipboard::evictable_paste_dirs(&entries, image_cache_cap(), keep) {
        let _ = std::fs::remove_dir_all(stale);
    }
}

/// The bytes `dir`'s own files occupy — one `read_dir` and a `stat` each, no
/// recursion (a paste folder holds pictures, not a tree).
fn folder_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |read| {
        read.filter_map(Result::ok)
            .filter_map(|entry| entry.metadata().ok())
            .filter(std::fs::Metadata::is_file)
            .map(|meta| meta.len())
            .sum()
    })
}

/// The session's image-payload cache, **created**: `{session_root}/images`,
/// where the backend keeps the downscaled copy of every picture it sends so a
/// later turn re-sending an attachment reads a small file instead of decoding
/// the original again (`docs/rendering/images.md` "Memory"). `None` when it could not
/// be created — payloads are then rebuilt per turn, exactly as before the
/// cache existed. Not gated with the scratchpad: it is the backend's own
/// working space, never something the model is told about.
pub(crate) fn prepare_image_cache(session_root: &Path) -> Option<PathBuf> {
    let dir = scratchpad::images_dir(session_root);
    std::fs::create_dir_all(&dir).ok().map(|()| dir)
}

/// What one checkpoint snapshot may cost before the feature switches itself
/// off for the session — `ALTER_ZERO_CHECKPOINT_MAX_FILES` /
/// `ALTER_ZERO_CHECKPOINT_MAX_BYTES` over the defaults, each accepting a
/// plain count or a `k`/`m`/`g` suffix and each taking `0` as *no limit*.
/// See `docs/sessions/checkpoint.md`.
pub(crate) fn checkpoint_budget() -> checkpoint::SnapshotBudget {
    let limit = |name: &str, default: u64| {
        checkpoint::parse_size_limit(std::env::var(name).ok().as_deref(), default)
    };
    checkpoint::SnapshotBudget {
        max_files: limit(
            "ALTER_ZERO_CHECKPOINT_MAX_FILES",
            checkpoint::DEFAULT_MAX_FILES,
        ),
        max_bytes: limit(
            "ALTER_ZERO_CHECKPOINT_MAX_BYTES",
            checkpoint::DEFAULT_MAX_BYTES,
        ),
        max_time: checkpoint::DEFAULT_PROBE_TIME,
    }
}

/// Load the persisted `/model` selections (`config.json`); an absent,
/// unreadable, or corrupt file yields the default (all-unset) settings.
pub(crate) fn load_settings(path: Option<&Path>) -> Settings {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| Settings::parse(&text))
        .unwrap_or_default()
}

/// Write `config.json` whole, creating the config home first. Best-effort — a
/// write failure is swallowed (like the session recorder) so it can never
/// kill the TUI; a `None` path (no config home) no-ops. See `docs/llm/llm.md`.
fn write_settings(path: Option<&Path>, settings: &Settings) {
    let Some(path) = path else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, settings.to_json());
}

/// The `/model` selection a session in `project` (the cwd, as `config.json`
/// keys it) starts with — the directory's own entry, or, launched in for the
/// first time, the last selection made anywhere, **pinned** as the
/// directory's own right here (`Settings::adopt`, the file written only when
/// that changed) so a later switch elsewhere never moves it. `None` when
/// nothing was ever chosen. See `docs/config/per-directory-state.md`.
pub(crate) fn adopt_selection(path: Option<&Path>, project: &str) -> Option<ModelSelection> {
    let mut saved = load_settings(path);
    if saved.adopt(project) {
        write_settings(path, &saved);
    }
    saved.project(project).cloned()
}

/// Persist a `/model` choice made in `project` — the pair plus the model's
/// reasoning state, so the Ctrl+T cycle needs no refetch next run
/// (`docs/llm/reasoning.md`), its image-input support, so the attachment gate
/// needs no re-probe (`docs/tools/tools.md`), and its context window
/// (`docs/context/compact.md`) — as the directory's entry **and** the last selection
/// made anywhere. A read-modify-write ([`save_permissions`]' pattern): the
/// file is re-read first, so entries other directories wrote meanwhile
/// survive. Best-effort like every write here. Returns whether it wrote over
/// a file that was no use ([`writes_over`]).
pub(crate) fn save_selection(
    path: Option<&Path>,
    project: &str,
    selection: &ModelSelection,
) -> bool {
    let Some(path) = path else {
        return false;
    };
    writes_over(ConfigFile::Selection, path, || {
        let mut saved = load_settings(Some(path));
        saved.record(project, selection);
        write_settings(Some(path), &saved);
    })
}

/// Persist what Ctrl+T or the capability probe learned about the model
/// `project` already records (`Settings::record_capabilities` — the entry is
/// touched only when it names that same pair, so an env-overridden selection
/// never writes back: env always wins, never sticks). The same
/// read-modify-write as [`save_selection`].
pub(crate) fn save_capabilities(path: Option<&Path>, project: &str, selection: &ModelSelection) {
    let Some(path) = path else {
        return;
    };
    let mut saved = load_settings(Some(path));
    if saved.record_capabilities(project, selection) {
        write_settings(Some(path), &saved);
    }
}

/// The [`ThinkingSettings`] blob recording a *definitively known* reasoning
/// state — a real state, or the "no thinking" marker for a model whose record
/// said so (so startup doesn't re-probe it). Use only when the support is
/// known; an unknown (probe pending/failed) should persist `None` instead.
pub(crate) fn thinking_settings_of(
    thinking: Option<&(ReasoningSupport, ThinkingMode)>,
) -> ThinkingSettings {
    match thinking {
        Some((support, mode)) => ThinkingSettings::from_state(support, *mode),
        None => ThinkingSettings::unsupported(),
    }
}

/// Does this session ask before a `write`/`edit`/`bash` runs? On by default;
/// disabled by a falsy `ALTER_ZERO_PERMISSIONS` (`0`/`false`/`no`/`off`), which
/// starts the session with no gate so every tool runs unasked — the pre-feature
/// behaviour. See `docs/tools/permissions.md`.
pub(crate) fn permissions_enabled() -> bool {
    env_flag("ALTER_ZERO_PERMISSIONS")
}

/// The mode `ALTER_ZERO_PERMISSION_MODE` seeds this run with — outranking the
/// project's saved mode, never saved (`permission::mode_by_env` decides,
/// `docs/tools/permissions.md`).
pub(crate) fn permission_mode_seed() -> Option<PermissionMode> {
    let value = std::env::var("ALTER_ZERO_PERMISSION_MODE").ok();
    alter_zero::permission::mode_by_env(value.as_deref())
}

/// Whether the session loads the plugins it has on (`docs/extensions/plugins.md`
/// *Switches*): `ALTER_ZERO_PLUGINS`, on unless set falsy. `/plugins` opens
/// either way and says so.
pub(crate) fn plugins_enabled() -> bool {
    env_flag("ALTER_ZERO_PLUGINS")
}

/// Where plugins are kept (`docs/extensions/plugins.md` *On disk*): the tree
/// `ALTER_ZERO_PLUGINS_DIR` names — `plugins.json` beside it — else the
/// config home's `plugins/` and `plugins.json`; `None` without either, when
/// there is nowhere to install anything. Git's detach tier gets this binary.
pub(crate) fn plugin_store() -> Option<alter_zero::plugins::PluginStore> {
    let layout = match alter_zero::env_paths::var("ALTER_ZERO_PLUGINS_DIR")
        .filter(|dir| !dir.as_os_str().is_empty())
    {
        Some(dir) => {
            alter_zero::plugins::PluginLayout::at(&std::path::absolute(&dir).unwrap_or(dir))
        }
        None => alter_zero::plugins::PluginLayout::under(&config_home()?),
    };
    Some(alter_zero::plugins::PluginStore::new(
        layout,
        std::env::current_exe().ok(),
    ))
}

/// A feature toggle read from the environment: **on** unless `name` is set to
/// one of `0`/`false`/`no`/`off` (case- and whitespace-insensitive). The one
/// grammar every `ALTER_ZERO_*` on/off flag uses.
fn env_flag(name: &str) -> bool {
    match std::env::var(name) {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ),
        Err(_) => true,
    }
}

/// The variable that seeds the `/settings` **Animate mascot** row for a run
/// (`docs/screen/mascot-animation.md`).
const MASCOT_ANIMATION_ENV: &str = "ALTER_ZERO_MASCOT_ANIMATION";

/// The variable that seeds the `/settings` **Thread title** row for a run
/// (`docs/screen/thread-title.md`).
const THREAD_TITLE_ENV: &str = "ALTER_ZERO_THREAD_TITLE";

/// The variable that seeds the `/settings` **Prompt suggestions** row for a
/// run (`docs/input/prompt-suggestion.md`).
const PROMPT_SUGGESTION_ENV: &str = "ALTER_ZERO_PROMPT_SUGGESTION";

/// An **explicitly set** `ALTER_ZERO_*` on/off flag, or `None` when the
/// variable is absent. The `/settings` seed needs the distinction [`env_flag`]
/// erases: an unset variable must leave the saved value alone, where a set one
/// overrides it for this run. See `docs/config/settings.md`.
fn env_flag_set(name: &str) -> Option<bool> {
    std::env::var(name).ok().map(|v| {
        !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        )
    })
}

/// A wait in whole seconds, as an `ALTER_ZERO_*` variable gives one — `0`
/// meaning never, as the `/settings` rows it seeds have it — or `None` when
/// the variable is absent or no number.
fn env_secs(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse().ok()
}

// ===== the `/settings` menu's persisted knobs (docs/config/settings.md) =====

/// The `/settings` file path (`{config_home}/settings.json`) — its own file
/// beside `config.json` (the `/model` selections) and `permissions.json` (the
/// per-project rules), so one feature's write can never clobber another's;
/// like both of those it is keyed by working directory inside
/// (`docs/config/per-directory-state.md`). `None` when there's no config home;
/// persistence is then disabled.
pub(crate) fn settings_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("settings.json"))
}

/// The per-project skill on/off file — `{config_home}/skills.json`
/// (`docs/extensions/skills.md`). `None` (no config home) disables persistence: the
/// session's toggles still work, they just don't survive a restart.
pub(crate) fn skills_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("skills.json"))
}

/// The secrets file — `{config_home}/secrets.json`, per **user** like the
/// `.env` key store (a credential belongs to the person, not the directory)
/// and written owner-only (`docs/slash-commands/secrets.md`). `None` (no config home)
/// disables persistence: the page still works for the session.
pub(crate) fn secrets_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join(alter_zero::secrets::SECRETS_FILE_NAME))
}

/// The banner-mascot file — `{config_home}/mascot.json`, its own file beside
/// the rest (one file per feature that owns it, `docs/screen/mascot.md`), keyed by
/// working directory inside (`docs/config/per-directory-state.md`). `None` (no
/// config home) disables persistence: the `/mascot` switch still works, it
/// just doesn't survive a restart.
pub(crate) fn mascot_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("mascot.json"))
}

/// The spinner-style file — `{config_home}/spinner.json`, its own file like
/// `mascot.json` (one file per feature that owns it, `docs/screen/spinner.md`) and
/// keyed by working directory the same way. `None` (no config home) disables
/// persistence: the `/spinner` switch still works, it just doesn't survive a
/// restart.
pub(crate) fn spinner_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("spinner.json"))
}

/// The `/resume` picker's file — `{config_home}/resume.json`, its own file
/// like `spinner.json` and keyed by working directory the same way: the
/// density Ctrl+O last switched the list to (`docs/sessions/resume.md`).
/// `None` (no config home) disables persistence: Ctrl+O still switches, it
/// just doesn't survive the picker closing.
pub(crate) fn resume_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("resume.json"))
}

/// Read one look's file whole — every directory's entry over the last choice
/// (`app::LookFile`). Best-effort like [`load_permissions`]: an absent,
/// unreadable or corrupt file reads as nothing chosen, and the session keeps
/// the catalog's default rather than failing startup.
fn load_look_file<T: Look>(path: Option<&Path>) -> LookFile<T> {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| LookFile::parse(&text))
        .unwrap_or_default()
}

/// Write a look's file whole, creating the config home first. Best-effort
/// like [`save_settings`] — a read-only home must never kill the TUI.
fn write_look_file<T: Look>(path: &Path, file: &LookFile<T>) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, file.to_json());
}

/// The look (a mascot, a spinner style) a session in `project` (the cwd, as
/// the file keys it) starts with — the directory's own entry, or, launched
/// in for the first time, the last choice made anywhere, **pinned** as the
/// directory's own right here (`LookFile::adopt`, the file written only when
/// that changed) so a later choice elsewhere never moves it — the
/// [`adopt_selection`] rule. `None` when nothing was ever chosen: the
/// catalog's default. See `docs/config/per-directory-state.md`.
pub(crate) fn adopt_look<T: Look>(path: Option<&Path>, project: &str) -> Option<T> {
    let mut file = load_look_file::<T>(path);
    if file.adopt(project)
        && let Some(path) = path
    {
        write_look_file(path, &file);
    }
    file.choice_for(project)
}

/// Persist a look chosen in `project` as the directory's entry **and** the
/// last choice made anywhere. A read-modify-write ([`save_selection`]'s
/// pattern): the file is re-read first, so entries other directories wrote
/// meanwhile survive. Best-effort like every write here, and a `None` path
/// (no config home) no-ops.
pub(crate) fn save_look<T: Look>(path: Option<&Path>, project: &str, look: T) {
    let Some(path) = path else {
        return;
    };
    let mut file = load_look_file::<T>(Some(path));
    file.record(project, look);
    write_look_file(path, &file);
}

/// The colour-theme file — `{config_home}/theme.json`, its own file like
/// `mascot.json` and `spinner.json` (one file per feature that owns it,
/// `docs/rendering/theme.md`). `None` (no config home) disables persistence: the
/// `/theme` switch still works, it just doesn't survive a restart.
pub(crate) fn theme_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("theme.json"))
}

/// The telemetry file — `{config_home}/telemetry.json`, its own file like
/// `theme.json` (one file per feature that owns it, `docs/distribution/telemetry.md`):
/// the install id, the on/off switch, the last delivered day and whether
/// the one-time notice has been shown. `None` (no config home) disables the
/// feature outright — nowhere to keep an id means no ping, since a fresh
/// random id per launch would count one person as many.
pub(crate) fn telemetry_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join(alter_zero::telemetry::TELEMETRY_FILE_NAME))
}

/// Read `telemetry.json`. Best-effort like [`load_theme`] — an absent,
/// unreadable or corrupt file reads as the defaults (on, no id yet), so a
/// bad file costs at most a fresh install id and a repeated notice.
pub(crate) fn load_telemetry_file(path: Option<&Path>) -> alter_zero::telemetry::TelemetryFile {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| alter_zero::telemetry::TelemetryFile::parse(&text))
        .unwrap_or_default()
}

/// Change `telemetry.json` through `edit`, as a **read-modify-write** over
/// the file itself — re-read, edited, written back only when the edit
/// changed something — and return the file as it now stands. Every writer
/// goes through here (the id mint, the notice mark, the delivered day, the
/// `/settings` toggle), and all of them run on the loop thread, so two
/// writers can never interleave and one field's write can never clobber
/// another's. Best-effort like [`save_theme`]: a failed write is swallowed
/// (a read-only home must never kill the TUI) and a `None` path (no config
/// home) edits nothing — the feature is off there anyway
/// (`docs/distribution/telemetry.md`).
pub(crate) fn update_telemetry_file(
    path: Option<&Path>,
    edit: impl FnOnce(&mut alter_zero::telemetry::TelemetryFile),
) -> alter_zero::telemetry::TelemetryFile {
    let before = load_telemetry_file(path);
    let mut file = before.clone();
    edit(&mut file);
    if let Some(path) = path
        && file != before
    {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, file.to_json());
    }
    file
}

/// Where OpenAI's sign-in flows go: `ALTER_ZERO_OPENAI_ISSUER` when set and
/// non-empty (the smoke suite's local stand-in for the auth server, or a
/// fork's own), else `None` — the module's built-in default stands
/// (`docs/providers/chatgpt.md`).
pub(crate) fn openai_issuer() -> Option<String> {
    std::env::var(alter_zero::llm::chatgpt::ISSUER_ENV)
        .ok()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty())
}

/// Where Cline's sign-in talks to WorkOS: `ALTER_ZERO_CLINE_AUTH_BASE` when
/// set and non-empty (Phase 137's local stub, or a fork's own), else `None` —
/// `https://api.workos.com` stands (`docs/providers/cline.md`).
pub(crate) fn cline_auth_base() -> Option<String> {
    nonempty_env(alter_zero::llm::cline::AUTH_BASE_ENV)
}

/// Where Cline's register/refresh calls go: `ALTER_ZERO_CLINE_API_BASE` when
/// set and non-empty (Phase 137's stub again), else `None` —
/// `https://api.cline.bot` stands.
pub(crate) fn cline_api_base() -> Option<String> {
    nonempty_env(alter_zero::llm::cline::API_BASE_ENV)
}

/// Where the xAI sign-in and its token mint go: `ALTER_ZERO_XAI_ISSUER` when
/// set and non-empty (Phase 174's local stub, or a fork's own), else `None` —
/// `https://auth.x.ai` stands (`docs/providers/xai.md`).
pub(crate) fn xai_issuer() -> Option<String> {
    nonempty_env(alter_zero::llm::xai::ISSUER_ENV)
}

/// Where the Google Antigravity sign-in's token and userinfo calls go:
/// `ALTER_ZERO_GOOGLE_OAUTH_BASE` when set and non-empty (the smoke suite's
/// stub), else `None` — Google's own hosts stand (`docs/providers/antigravity.md`).
pub(crate) fn google_oauth_base() -> Option<String> {
    nonempty_env(alter_zero::llm::antigravity::OAUTH_BASE_ENV)
}

/// The `User-Agent` replacing the agy CLI's on Cloud Code requests:
/// `ALTER_ZERO_ANTIGRAVITY_USER_AGENT`, for when Google moves its gate.
pub(crate) fn antigravity_user_agent() -> Option<String> {
    nonempty_env(alter_zero::llm::antigravity::USER_AGENT_ENV)
}

/// The Cloud Code project to bill instead of the account's own:
/// `ANTIGRAVITY_PROJECT_ID`.
pub(crate) fn antigravity_project() -> Option<String> {
    nonempty_env(alter_zero::llm::antigravity::PROJECT_ENV)
}

/// Where GitHub's REST API calls go — the Copilot token exchange and the
/// `/usage` quota read: `ALTER_ZERO_GITHUB_API_BASE` when set and non-empty
/// (Phase 145's stub, or a fork's own), else `None` —
/// `https://api.github.com` stands (`docs/slash-commands/usage.md`).
pub(crate) fn github_api_base() -> Option<String> {
    nonempty_env(alter_zero::llm::copilot::GITHUB_API_ENV)
}

/// A trimmed, non-empty environment value, or `None` — the shape every
/// override reader in this module keeps.
fn nonempty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Where the daily ping goes: `ALTER_ZERO_TELEMETRY_URL` when set and
/// non-empty (a fork's own collector, the smoke suite's local stub), else
/// the built-in collector (`telemetry::DEFAULT_ENDPOINT`).
pub(crate) fn telemetry_endpoint() -> String {
    std::env::var(alter_zero::telemetry::ENDPOINT_ENV)
        .ok()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| alter_zero::telemetry::DEFAULT_ENDPOINT.to_string())
}

/// Whether the environment **forbids** telemetry this run — a falsy
/// `ALTER_ZERO_TELEMETRY`, or a set `DO_NOT_TRACK`.
///
/// This is what makes the opt-out *hard* rather than a mere seed
/// (`docs/distribution/telemetry.md`): the `/settings` row reports itself unavailable, so
/// it cannot be cycled back on, and `telemetry_active()` stays false however
/// the row is set. Every other `ALTER_ZERO_*` override only seeds its row —
/// but the others are preferences, and this one is a statement that nothing
/// should be sent. The asymmetry is deliberate and one-directional: an
/// environment that forces telemetry *on* leaves the row cyclable, because
/// turning it **off** must always be possible.
pub(crate) fn telemetry_forbidden_by_env() -> bool {
    telemetry_env_override() == Some(false)
}

/// What the environment says about telemetry for this run —
/// `ALTER_ZERO_TELEMETRY` in the app's on/off grammar, outranked by a set
/// `DO_NOT_TRACK` — or `None` to defer to `telemetry.json`
/// (`telemetry::enabled_by_env`, `docs/distribution/telemetry.md`).
fn telemetry_env_override() -> Option<bool> {
    let telemetry = std::env::var(alter_zero::telemetry::TELEMETRY_ENV).ok();
    let dnt = std::env::var(alter_zero::telemetry::DNT_ENV).ok();
    alter_zero::telemetry::enabled_by_env(telemetry.as_deref(), dnt.as_deref())
}

/// The update-check file — `{config_home}/update.json`, its own per-user
/// file like `telemetry.json` (`docs/distribution/update.md`).
pub(crate) fn update_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join(alter_zero::update::UPDATE_FILE_NAME))
}

/// Read `update.json`. Best-effort like [`load_telemetry_file`]: an absent,
/// unreadable or corrupt file reads as the defaults (on, nothing known yet).
pub(crate) fn load_update_file(path: Option<&Path>) -> alter_zero::update::UpdateFile {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| alter_zero::update::UpdateFile::parse(&text))
        .unwrap_or_default()
}

/// Change `update.json` through `edit`, as a **read-modify-write** over the
/// file itself — [`update_telemetry_file`]'s twin: every writer (the check's
/// day, the version it found, the notice's day, the `/settings` toggle) goes
/// through here on the loop thread, a failed write is swallowed, and a
/// `None` path edits nothing.
pub(crate) fn update_update_file(
    path: Option<&Path>,
    edit: impl FnOnce(&mut alter_zero::update::UpdateFile),
) -> alter_zero::update::UpdateFile {
    let before = load_update_file(path);
    let mut file = before.clone();
    edit(&mut file);
    if let Some(path) = path
        && file != before
    {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, file.to_json());
    }
    file
}

/// The repository whose releases the check reads: `ALTER_ZERO_UPDATE_URL`
/// when set and non-empty (a fork, the smoke suite's stand-in server), else
/// the manifest's own (`update::DEFAULT_REPO_URL`).
pub(crate) fn update_repo_url() -> String {
    std::env::var(alter_zero::update::REPO_URL_ENV)
        .ok()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| alter_zero::update::DEFAULT_REPO_URL.to_string())
}

/// Whether the environment **forbids** the update check this run — a falsy
/// `ALTER_ZERO_UPDATE_CHECK`. The telemetry rule (`telemetry_forbidden_by_env`):
/// the `/settings` row reports itself unavailable, so a "send nothing"
/// stated in the environment cannot be cycled around from inside the app.
pub(crate) fn update_check_forbidden_by_env() -> bool {
    let value = std::env::var(alter_zero::update::UPDATE_ENV).ok();
    alter_zero::update::enabled_by_env(value.as_deref()) == Some(false)
}

/// The spinner-tips file — `{config_home}/tips.json`, its own per-user file
/// like `update.json`: the **Show tips** switch and where the walk through
/// the catalog left off (`docs/screen/tips.md`).
pub(crate) fn tips_json_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join(alter_zero::tips::TIPS_FILE_NAME))
}

/// Read `tips.json`. Best-effort like [`load_update_file`]: an absent,
/// unreadable or corrupt file reads as the defaults (on, from the first tip).
pub(crate) fn load_tips_file(path: Option<&Path>) -> alter_zero::tips::TipsFile {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| alter_zero::tips::TipsFile::parse(&text))
        .unwrap_or_default()
}

/// Change `tips.json` through `edit`, as a **read-modify-write** over the
/// file itself — [`update_update_file`]'s twin — so the loop's cursor write
/// never clobbers a switch another session just flipped, and the other way
/// round. A failed write is swallowed (a read-only home must never kill the
/// TUI), an unchanged file is not rewritten, and a `None` path edits nothing.
pub(crate) fn update_tips_file(
    path: Option<&Path>,
    edit: impl FnOnce(&mut alter_zero::tips::TipsFile),
) -> alter_zero::tips::TipsFile {
    let before = load_tips_file(path);
    let mut file = before.clone();
    edit(&mut file);
    if let Some(path) = path
        && file != before
    {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, file.to_json());
    }
    file
}

/// Read the saved theme. Best-effort like [`load_spinner`] — an absent,
/// unreadable, or corrupt file reads as `None` and the session keeps the
/// default theme rather than failing startup.
pub(crate) fn load_theme(path: Option<&Path>) -> Option<alter_zero::app::Theme> {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .as_deref()
        .and_then(alter_zero::app::parse_theme_file)
}

/// Persist the chosen theme. Best-effort like [`save_spinner`] — a
/// read-only home must never kill the TUI — and a `None` path no-ops.
pub(crate) fn save_theme(path: Option<&Path>, theme: alter_zero::app::Theme) {
    let Some(path) = path else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, alter_zero::app::theme_file_json(theme));
}

/// Read the skill on/off file. Best-effort like [`load_permissions`] — a
/// corrupt file reads as "nothing disabled" rather than costing the session
/// its skills.
pub(crate) fn load_skills_file(path: Option<&Path>) -> alter_zero::skills::SkillsFile {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| alter_zero::skills::SkillsFile::parse(&text))
        .unwrap_or_default()
}

/// Persist this project's turned-off skills. A read-modify-write — the file is
/// re-read first, so entries other projects wrote meanwhile survive — and
/// best-effort like [`save_permissions`]: a write failure is swallowed, since
/// a read-only home must never kill the TUI.
pub(crate) fn save_skills_file(
    path: Option<&Path>,
    project: &str,
    disabled: &std::collections::BTreeSet<String>,
) {
    let Some(path) = path else {
        return;
    };
    let mut file = load_skills_file(Some(path));
    file.record(project, disabled);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, file.to_json());
}

/// The `settings.json` file **as it holds them** — every directory's entry
/// over the seed, no environment merged in (`settings::SettingsFile`,
/// `docs/config/per-directory-state.md`). The caller picks the cwd's entry
/// (`SettingsFile::settings_for`) and merges the overrides over that
/// ([`apply_setting_overrides`]). An absent, unreadable or corrupt file yields
/// the defaults (`load_settings`'s posture — never block startup).
pub(crate) fn load_settings_file(path: Option<&Path>) -> SettingsFile {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| SettingsFile::parse(&text))
        .unwrap_or_default()
}

/// The saved knobs with the `ALTER_ZERO_*` overrides applied on top — the
/// app's standing precedence rule: **the environment wins**, per setting, and
/// only when it is actually set. This is what the session *runs* with;
/// [`load_saved_settings`]'s blob is what it *writes back* to.
pub(crate) fn apply_setting_overrides(mut settings: SessionSettings) -> SessionSettings {
    // `ALTER_ZERO_SHOW_THINKING` names the *shown* side; the row is its
    // inverse (docs/rendering/thinking-stream.md).
    if let Some(show) = env_flag_set("ALTER_ZERO_SHOW_THINKING") {
        settings.hide_thinking = !show;
    }
    if let Some(on) = env_flag_set("ALTER_ZERO_TOOLS") {
        settings.tools = on;
    }
    // The **Verbose output** row: every tool call its own cell for the run
    // (docs/tools/tool-groups.md) — the smoke suite exports it so its phases keep
    // the per-call cells they assert on.
    if let Some(on) = env_flag_set("ALTER_ZERO_VERBOSE") {
        settings.verbose = on;
    }
    // `ALTER_ZERO_HOOKS` seeds the **Hooks** row the way `ALTER_ZERO_TOOLS`
    // seeds Tools — an override for this run, never saved (docs/extensions/hooks.md).
    // It used to be ANDed over the row instead, which could only ever turn
    // hooks *off*; with the row off by default it has to turn them on too.
    if let Some(on) = env_flag_set("ALTER_ZERO_HOOKS") {
        settings.hooks = on;
    }
    // Checkpoints keep their own (identical) pure predicate, so the one
    // grammar stays in the module that owns the feature.
    if let Ok(value) = std::env::var("ALTER_ZERO_CHECKPOINTS") {
        settings.checkpoints = alter_zero::checkpoint::enabled_by_env(Some(&value));
    }
    // The project-doc knob's env form is a byte budget, whose documented off
    // switch is `0` (docs/context/project-doc.md).
    if let Some(budget) = std::env::var("ALTER_ZERO_PROJECT_DOC_MAX_BYTES")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        settings.project_docs = budget > 0;
    }
    if let Some(on) = env_flag_set("ALTER_ZERO_SKILLS") {
        settings.skills = on;
    }
    // `ALTER_ZERO_MCP` seeds the **MCP** row the way `ALTER_ZERO_HOOKS`
    // seeds Hooks — an override for this run, never saved (docs/extensions/mcp.md). A
    // falsy value used to remove the manager outright; now the session
    // starts with MCP off, which `/settings` can turn back on.
    if let Some(on) = env_flag_set("ALTER_ZERO_MCP") {
        settings.mcp = on;
    }
    // `ALTER_ZERO_IMAGEGEN` seeds the **Image generation** row for the run,
    // never saved — its falsy value used to withdraw the tool outright; now
    // `/settings` can turn it back on (docs/tools/imagegen.md).
    if let Some(on) = env_flag_set(alter_zero::llm::imagegen::IMAGEGEN_ENV) {
        settings.imagegen = on;
    }
    // `ALTER_ZERO_TOOL_SEARCH` seeds the **Tool search** row for the run,
    // never saved: `auto`, or a switch's on and off words
    // (docs/tools/tool-search.md).
    if let Ok(value) = std::env::var(alter_zero::llm::tool_search::TOOL_SEARCH_ENV) {
        settings.tool_search = alter_zero::llm::tool_search::ToolSearchMode::from_env_value(&value);
    }
    if let Some(t) = temperature() {
        settings.temperature = Some(t);
    }
    // The Ask timeout row: `ALTER_ZERO_ASK_TIMEOUT_SECS` seeds it for the
    // run, `0` meaning never — a wait the menu doesn't list still reads whole
    // (`1m 30s`), which is how the smoke suite sits one out (docs/tools/ask.md).
    if let Some(secs) = env_secs("ALTER_ZERO_ASK_TIMEOUT_SECS") {
        settings.ask_timeout_secs = secs;
    }
    // …and the Auto recap row's wait, by `ALTER_ZERO_AUTO_RECAP_SECS` in the
    // same way: the recap phase sits a second out, and every other one has it
    // at never (docs/slash-commands/recap.md).
    if let Some(secs) = env_secs("ALTER_ZERO_AUTO_RECAP_SECS") {
        settings.auto_recap_secs = secs;
    }
    // The Telemetry row: `ALTER_ZERO_TELEMETRY` (and the cross-tool
    // `DO_NOT_TRACK`, which outranks it) seed it for the run over the value
    // `telemetry.json` supplied — an override, never saved
    // (`docs/distribution/telemetry.md`).
    if let Some(on) = telemetry_env_override() {
        settings.telemetry = on;
    }
    // The Show tips row: `ALTER_ZERO_TIPS` seeds it for the run over the
    // value `tips.json` supplied, the `ALTER_ZERO_TOOLS` grammar — not a
    // privacy switch, so it never withdraws the row (`docs/screen/tips.md`).
    if let Some(on) = env_flag_set(alter_zero::tips::TIPS_ENV) {
        settings.tips = on;
    }
    // The Animate mascot row: `ALTER_ZERO_MASCOT_ANIMATION` seeds it for the
    // run, never saved — the smoke suite exports it falsy so the banner its
    // phases read holds still (docs/screen/mascot-animation.md).
    if let Some(on) = env_flag_set(MASCOT_ANIMATION_ENV) {
        settings.animate_mascot = on;
    }
    // The Thread title row: `ALTER_ZERO_THREAD_TITLE` seeds it for the run,
    // never saved — the smoke suite exports it falsy so no title lands on
    // the composer rule its phases read (docs/screen/thread-title.md).
    if let Some(on) = env_flag_set(THREAD_TITLE_ENV) {
        settings.thread_title = on;
    }
    // …and the Prompt suggestions row, by `ALTER_ZERO_PROMPT_SUGGESTION` in
    // the same way, so the empty box those phases read is empty
    // (docs/input/prompt-suggestion.md).
    if let Some(on) = env_flag_set(PROMPT_SUGGESTION_ENV) {
        settings.prompt_suggestions = on;
    }
    // The Terminal title mode is independent of whether the model names
    // the thread. An unrecognised value leaves the directory's choice alone.
    if let Ok(value) = std::env::var(terminal_title::TERMINAL_TITLE_ENV)
        && let Some(mode) = terminal_title::Mode::from_env(&value)
    {
        settings.terminal_title = mode;
    }
    settings
}

/// Persist one cycled `/settings` knob for `project` (the cwd, as the file
/// keys it): a read-modify-write over the file itself — re-read, the
/// directory's entry (else the seed) taking only `key`'s value from the
/// `live` blob (`SettingsFile::record_value`), written back — so an
/// `ALTER_ZERO_*` override merged in at startup never sticks and entries
/// other directories wrote meanwhile survive. Best-effort like
/// [`save_permissions`]: a write failure is swallowed (a read-only home must
/// never kill the TUI) and a `None` path (no config home) no-ops. Returns
/// whether it wrote over a file that was no use ([`writes_over`]). See
/// `docs/config/settings.md`, `docs/config/per-directory-state.md`.
pub(crate) fn save_setting(
    path: Option<&Path>,
    project: &str,
    key: SettingKey,
    live: &SessionSettings,
) -> bool {
    let Some(path) = path else {
        return false;
    };
    writes_over(ConfigFile::Settings, path, || {
        let mut file = load_settings_file(Some(path));
        file.record_value(project, key, live);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, file.to_json());
    })
}

/// The dummy's pre-stream pause, so the status indicator is visibly working
/// before the first chunk: [`stream::STARTUP_DELAY`] unless
/// `ALTER_ZERO_STARTUP_DELAY_MS` overrides it (the smoke test runs with a short
/// delay; one phase uses a longer one). A real backend's own first-token
/// latency replaces it.
pub(crate) fn startup_delay() -> Duration {
    std::env::var("ALTER_ZERO_STARTUP_DELAY_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .map_or(stream::STARTUP_DELAY, Duration::from_millis)
}

/// The dummy's pause after every streamed piece of reply text:
/// [`stream::CHUNK_DELAY`] unless `ALTER_ZERO_CHUNK_DELAY_MS` overrides it —
/// the startup delay's twin, and how the offline backend mimics a model
/// streaming a few tokens a second (`docs/architecture/slow-stream.md`; the smoke suite's
/// slow-stream phase drives the inline pipeline at that pace). `0` takes the
/// demo's other pauses out too, for a run nobody watches.
pub(crate) fn chunk_delay() -> Duration {
    std::env::var("ALTER_ZERO_CHUNK_DELAY_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .map_or(stream::CHUNK_DELAY, Duration::from_millis)
}

/// The sampling temperature every request carries (`ALTER_ZERO_TEMPERATURE`),
/// or `None` to leave it to the provider's default.
pub(crate) fn temperature() -> Option<f32> {
    std::env::var("ALTER_ZERO_TEMPERATURE")
        .ok()
        .and_then(|t| t.trim().parse::<f32>().ok())
}

/// `ALTER_ZERO_STALL_MS` selects a test-only backend that ignores the cancel
/// for N ms — modelling a real network backend wedged in a blocking read
/// during the pre-first-token pause — so `scripts/smoke.sh` can prove an Esc
/// interrupt stays responsive even then. Never used in normal operation (it
/// preempts the real/dummy backend only when the env var is set). See
/// `docs/input/interrupt.md`.
pub(crate) fn stall_ms() -> Option<u64> {
    std::env::var("ALTER_ZERO_STALL_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
}

/// `ALTER_ZERO_CONTEXT_WINDOW`: the model's context window, overriding
/// whatever the provider reports (and the only way to get a footer gauge on
/// the dummy). Zero — a window that would divide by nothing — is ignored. See
/// `docs/context/compact.md`.
pub(crate) fn context_window_override() -> Option<u64> {
    std::env::var("ALTER_ZERO_CONTEXT_WINDOW")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|&w| w > 0)
}

/// The real backend's system prompt: the "Alter Zero" persona
/// (`prompts/alter_zero.md`) unless `--system-prompt[-file]` or, below it,
/// `ALTER_ZERO_SYSTEM_PROMPT` replaces it (an empty variable sends no system
/// prompt at all — `with_system_prompt` drops blanks), with
/// `--append-system-prompt[-file]`'s text after it — the pure
/// `backend::compose_persona`, `docs/context/system-prompt.md`. Either way we fold
/// in the runtime environment — date, os, user,
/// cwd — so the agent has context awareness (`docs/context/environment.md`), and —
/// when the session has one — the `## Scratchpad` block pointing every
/// temporary file at the session's own directory (`docs/tools/scratchpad.md`), for
/// an assembled persona → environment → scratchpad. The values are
/// gathered here at the boundary (the `set_clock` pattern), the assembly is
/// the pure `backend::augment_with_environment`/`augment_with_scratchpad`.
/// Resolved once at startup, so
/// every backend the loop rebuilds (a `/model` switch, a Ctrl+T thinking
/// change, the capability probe) inherits it by clone.
pub(crate) fn system_prompt(
    cwd: &Path,
    scratchpad: Option<&Path>,
    flags: &super::startup::SystemPromptFlags,
) -> Option<String> {
    // The flag outranks the variable.
    let replacement = flags
        .replace
        .clone()
        .or_else(|| std::env::var("ALTER_ZERO_SYSTEM_PROMPT").ok());
    let base = llm::backend::compose_persona(replacement.as_deref(), flags.append.as_deref());
    let base = llm::backend::augment_with_environment(
        &base,
        &local_date(),
        &os_context(),
        &user_context(),
        &cwd.display().to_string(),
    );
    Some(match scratchpad {
        Some(dir) => llm::backend::augment_with_scratchpad(&base, &dir.display().to_string()),
        None => base,
    })
}

/// The **runtime half** of [`system_prompt`] alone: the environment block and
/// — when the session has one — the scratchpad block, without the persona.
///
/// What a subagent definition whose body *replaces* the persona still carries
/// (`docs/agents/subagents.md`): the date, the os, the user, the cwd and where
/// temporary files go are facts about this session, and an agent that doesn't
/// know them writes into `/tmp` and guesses the year. Built from the same two pure
/// renderers `system_prompt` composes with, from the same boundary reads, so
/// the two can never describe different environments.
pub(crate) fn prompt_context(cwd: &Path, scratchpad: Option<&Path>) -> Option<String> {
    let environment = llm::backend::render_environment(
        &local_date(),
        &os_context(),
        &user_context(),
        &cwd.display().to_string(),
    );
    Some(match scratchpad {
        Some(dir) => format!(
            "{environment}\n\n{}",
            llm::backend::render_scratchpad(&dir.display().to_string())
        ),
        None => environment,
    })
}

/// The **user** MCP config file: `ALTER_ZERO_MCP_FILE` (what makes a smoke
/// run hermetic — the project `.mcp.json` is still discovered), else
/// `{config_home}/mcp.json`.
pub(crate) fn mcp_user_file_path() -> Option<PathBuf> {
    if let Some(path) = alter_zero::env_paths::var("ALTER_ZERO_MCP_FILE") {
        return Some(path);
    }
    config_home().map(|dir| dir.join("mcp.json"))
}

/// The OAuth token store (`docs/extensions/mcp.md`).
pub(crate) fn mcp_auth_path() -> Option<PathBuf> {
    config_home().map(|dir| dir.join("mcp-auth.json"))
}

/// Sweep away the **retired** era cache (`{config_home}/mcp-era.json`).
/// Nothing reads it any more — the era and the protocol revision are
/// re-derived from the server at every connect (`docs/extensions/mcp.md`) — and a file
/// left behind implies a feature that no longer exists, with a stale
/// revision written in it. Best-effort: our own cache, our own to drop.
pub(crate) fn remove_retired_mcp_era_cache() {
    if let Some(path) = config_home().map(|dir| dir.join("mcp-era.json")) {
        let _ = std::fs::remove_file(path);
    }
}

/// One MCP timeout knob in milliseconds, defaulting when unset/unparseable.
fn mcp_timeout_ms(name: &str, default: std::time::Duration) -> std::time::Duration {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|ms| *ms > 0)
        .map_or(default, std::time::Duration::from_millis)
}

/// The per-server connect budget (`ALTER_ZERO_MCP_STARTUP_TIMEOUT_MS`).
pub(crate) fn mcp_startup_timeout() -> std::time::Duration {
    mcp_timeout_ms(
        "ALTER_ZERO_MCP_STARTUP_TIMEOUT_MS",
        alter_zero::llm::mcp::DEFAULT_STARTUP_TIMEOUT,
    )
}

/// The per-call budget (`ALTER_ZERO_MCP_TOOL_TIMEOUT_MS`).
pub(crate) fn mcp_tool_timeout() -> std::time::Duration {
    mcp_timeout_ms(
        "ALTER_ZERO_MCP_TOOL_TIMEOUT_MS",
        alter_zero::llm::mcp::DEFAULT_TOOL_TIMEOUT,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        forget_model_listings, is_configured, load_model_listing, providers_reading,
        resolve_api_key, store_model_listing,
    };
    use alter_zero::llm::model_cache::CachedListing;
    use alter_zero::llm::{EnvFile, ModelEntry, ProvidersFile};

    #[test]
    fn the_shared_key_never_goes_to_a_server_that_needs_none() {
        // `ALTER_ZERO_API_KEY` is somebody's cloud key. Counted as a local
        // server's, it configured one nobody had set up, and opening /model
        // sent it to whatever was listening on that server's default port.
        let shipped = ProvidersFile::builtin();
        let shared = EnvFile::parse("ALTER_ZERO_API_KEY=sk-cloud\n");
        let key = |store: &EnvFile, id: &str| resolve_api_key(&shipped, store, id);
        assert_eq!(key(&shared, "openrouter").as_deref(), Some("sk-cloud"));
        for id in ["llamacpp", "lmstudio", "ollama"] {
            assert_eq!(key(&shared, id), None, "{id}");
            assert!(!is_configured(&shipped, &shared, id), "{id}");
        }
        // A local server's own key is its own.
        let own = EnvFile::parse("ALTER_ZERO_API_KEY=sk-cloud\nLLAMACPP_API_KEY=sk-llama\n");
        assert_eq!(key(&own, "llamacpp").as_deref(), Some("sk-llama"));
        assert!(is_configured(&shipped, &own, "llamacpp"));
    }

    #[test]
    fn a_saved_variable_names_every_provider_it_configures() {
        // A `/login` save drops the kept lists of the providers the saved
        // variable configures (docs/llm/model-cache.md) — by key, or by address.
        let shipped = ProvidersFile::builtin();
        assert_eq!(
            providers_reading(&shipped, "OPENROUTER_API_KEY"),
            ["openrouter"]
        );
        assert_eq!(providers_reading(&shipped, "OLLAMA_HOST"), ["ollama"]);
        assert_eq!(providers_reading(&shipped, "LMSTUDIO_HOST"), ["lmstudio"]);
        // The two Ollama providers read two variables: a pasted cloud key
        // says nothing about the local server's list.
        assert_eq!(
            providers_reading(&shipped, "OLLAMA_API_KEY"),
            ["ollama_cloud"]
        );
        assert!(providers_reading(&shipped, "NOT_A_PROVIDER_KEY").is_empty());
    }

    fn listing(id: &str, at: i64) -> CachedListing {
        CachedListing {
            fetched_at: at,
            app_version: "1.0.0".into(),
            source: "sha256:s".into(),
            models: vec![ModelEntry {
                id: id.into(),
                provider: "openrouter".into(),
                display_name: id.into(),
                reasoning: None,
                vision: None,
                context: Some(128_000),
                service_tiers: Vec::new(),
            }],
        }
    }

    #[test]
    fn a_kept_listing_reads_back_and_is_replaced_whole() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let cache = dir.path().join("model-cache");
        assert_eq!(
            load_model_listing(&cache, "openrouter"),
            None,
            "nothing kept yet"
        );
        store_model_listing(&cache, "openrouter", &listing("a/x", 1));
        assert_eq!(
            load_model_listing(&cache, "openrouter"),
            Some(listing("a/x", 1))
        );
        store_model_listing(&cache, "openrouter", &listing("b/y", 2));
        assert_eq!(
            load_model_listing(&cache, "openrouter"),
            Some(listing("b/y", 2))
        );
        // The write went beside the file and was renamed over it: nothing
        // but the one file is left in the directory.
        let names: Vec<String> = std::fs::read_dir(&cache)
            .expect("the cache directory")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, ["openrouter.json"]);
    }

    #[test]
    fn a_corrupt_listing_is_no_listing() {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("openrouter.json"), "{\"version\":1,").expect("a file");
        assert_eq!(load_model_listing(dir.path(), "openrouter"), None);
    }

    #[test]
    fn a_forgotten_listing_is_gone_and_the_others_stay() {
        let dir = tempfile::tempdir().expect("a temp dir");
        store_model_listing(dir.path(), "openrouter", &listing("a/x", 1));
        store_model_listing(dir.path(), "ollama", &listing("llama", 1));
        forget_model_listings(
            dir.path(),
            &["openrouter".to_string(), "never_kept".to_string()],
        );
        assert_eq!(load_model_listing(dir.path(), "openrouter"), None);
        assert!(load_model_listing(dir.path(), "ollama").is_some());
    }
}
