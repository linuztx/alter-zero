//! Meta's Model API. The live list decides availability, and the catalog
//! fills gaps in the bare model records. See `docs/providers/meta.md`.

use super::ModelEntry;
use super::reasoning::{LevelDescriptions, ReasoningEffort, ReasoningSupport};

/// Facts absent from both /models and /models/{id}. Keep the version table
/// together so the picker and the Responses request agree on the model.
struct Muse {
    name: &'static str,
    max_output: u64,
    supports_max: bool,
}

fn muse(id: &str) -> Option<Muse> {
    let (name, max_output, supports_max) = match id {
        "muse-ember-1.0" => ("Muse Ember 1.0", 524_288, true),
        "muse-ember-1.1" => ("Muse Ember 1.1", 524_288, true),
        "muse-spark-1.1" => ("Muse Spark 1.1", 131_072, false),
        "muse-spark-1.2" => ("Muse Spark 1.2", 131_072, false),
        "muse-spark-1.2-contributor" => ("Muse Spark 1.2 Contributor", 131_072, false),
        "muse-spark-1.3" => ("Muse Spark 1.3", 131_072, true),
        "muse-spark-1.3-contributor" => ("Muse Spark 1.3 Contributor", 131_072, true),
        "muse-wonder-1.0" => ("Muse Wonder 1.0", 131_072, true),
        _ => return None,
    };
    Some(Muse {
        name,
        max_output,
        supports_max,
    })
}

pub(super) fn max_output(id: &str) -> Option<u64> {
    muse(id).map(|model| model.max_output)
}

/// Meta mixes its media and segmentation models into the same listing.
/// Keep new chat versions selectable without guessing their limits.
pub(super) fn chat_entry(mut entry: ModelEntry) -> Option<ModelEntry> {
    use ReasoningEffort::{High, Low, Max, Medium, Minimal, XHigh};

    let Some(model) = muse(&entry.id) else {
        return ["muse-ember-", "muse-spark-", "muse-wonder-"]
            .iter()
            .any(|family| entry.id.starts_with(family))
            .then_some(entry);
    };
    if entry.display_name == entry.id {
        entry.display_name = model.name.to_string();
    }
    entry.context.get_or_insert(1_048_576);
    entry.vision.get_or_insert(true);
    entry.reasoning.get_or_insert_with(|| {
        let mut efforts = vec![Minimal, Low, Medium, High, XHigh];
        if model.supports_max {
            efforts.push(Max);
        }
        ReasoningSupport {
            efforts,
            can_disable: false,
            default_effort: None,
            descriptions: Some(LevelDescriptions::NONE),
        }
    });
    Some(entry)
}
