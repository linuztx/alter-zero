//! Where plugins are kept (`docs/extensions/plugins.md` *On disk*): the registry file
//! and the tree of checkouts, installed copies and data directories beside
//! it. Pure paths — nothing here touches the disk.

use std::path::{Path, PathBuf};

use super::id::PluginId;

/// The registry's file name.
pub const REGISTRY_FILE: &str = "plugins.json";

/// The tree's directory name under the config home.
pub const TREE_DIR: &str = "plugins";

/// Older installation identities were unprefixed and did not name a
/// directory. Only a generated, single-component copy ID may enter a path.
pub(super) const COPY_PREFIX: &str = "copy-";

pub(super) fn is_copy_id(value: &str) -> bool {
    value.strip_prefix(COPY_PREFIX).is_some_and(|suffix| {
        suffix.len() == 32
            && suffix
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

/// A previous release can preserve the path but not the ID. Check the
/// whole suffix against the registry key. This alone does not establish
/// ownership: without an ID the store must also match the entire path.
pub(super) fn copy_id_from_root<'a>(key: &str, root: &'a str) -> Option<&'a str> {
    let mut parts = root.rsplit(std::path::is_separator);
    let name = parts.next()?;
    let (marketplace, copy) = parts.next()?.split_once('@')?;
    if parts.next()? != "installed" || !Path::new(root).is_absolute() || !is_copy_id(copy) {
        return None;
    }
    let id = PluginId::parse(key).ok()?;
    (id.name == name && id.marketplace == marketplace).then_some(copy)
}

/// The paths one plugins root resolves to.
///
/// Every managed install has a distinct path for its hooks, servers and
/// skills. Keep the plugin name last for manifests that omit it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginLayout {
    registry: PathBuf,
    tree: PathBuf,
}

impl PluginLayout {
    /// The layout under the config home: `plugins.json` beside the
    /// `plugins/` tree.
    #[must_use]
    pub fn under(config_home: &Path) -> Self {
        Self {
            registry: config_home.join(REGISTRY_FILE),
            tree: config_home.join(TREE_DIR),
        }
    }

    /// The layout at a directory of its own (`ALTER_ZERO_PLUGINS_DIR`): the
    /// registry inside the tree, so one path moves everything.
    #[must_use]
    pub fn at(dir: &Path) -> Self {
        Self {
            registry: dir.join(REGISTRY_FILE),
            tree: dir.to_path_buf(),
        }
    }

    /// `plugins.json`.
    #[must_use]
    pub fn registry_file(&self) -> PathBuf {
        self.registry.clone()
    }

    /// The directory the checkouts, copies and data live under.
    #[must_use]
    pub fn tree(&self) -> &Path {
        &self.tree
    }

    /// Where a git marketplace named `name` is checked out.
    #[must_use]
    pub fn marketplace_dir(&self, name: &str) -> PathBuf {
        self.tree.join("marketplaces").join(name)
    }

    /// The parent of every installed copy.
    #[must_use]
    pub fn installed_root(&self) -> PathBuf {
        self.tree.join("installed")
    }

    /// The legacy location for an install without a copy ID.
    #[must_use]
    pub fn installed_dir(&self, id: &PluginId) -> PathBuf {
        self.installed_root().join(&id.marketplace).join(&id.name)
    }

    /// `@` is not a valid marketplace name character, so a new root can
    /// never be a path still held by a chat using the legacy layout.
    pub(super) fn managed_dir(&self, id: &PluginId, install_id: Option<&str>) -> PathBuf {
        match install_id.filter(|value| is_copy_id(value)) {
            Some(copy) => self
                .installed_root()
                .join(format!("{}@{copy}", id.marketplace))
                .join(&id.name),
            None => self.installed_dir(id),
        }
    }

    /// The data directory of `id` — its `PLUGIN_DATA`, kept across updates.
    #[must_use]
    pub fn data_dir(&self, id: &PluginId) -> PathBuf {
        self.tree.join("data").join(&id.marketplace).join(&id.name)
    }

    /// Where clones and copies are made before they are moved into place —
    /// inside the tree, so the move is a rename on one filesystem.
    #[must_use]
    pub fn staging_dir(&self) -> PathBuf {
        self.tree.join("staging")
    }

    /// The installed plugin `path` belongs to — a hooks file's, a skill's —
    /// or `None` for a path outside every installed copy.
    #[must_use]
    pub fn plugin_of(&self, path: &Path) -> Option<PluginId> {
        let rest = path.strip_prefix(self.installed_root()).ok()?;
        let mut parts = rest.components();
        let marketplace = parts.next()?.as_os_str().to_str()?;
        let marketplace = match marketplace.split_once('@') {
            Some((name, copy)) if is_copy_id(copy) => name,
            _ => marketplace,
        };
        let name = parts.next()?.as_os_str().to_str()?;
        PluginId::new(name, marketplace).ok()
    }
}
