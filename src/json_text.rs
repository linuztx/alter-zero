//! JSON kept as its text, shared rather than copied
//! (`docs/performance/memory.md`).

use std::fmt;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

/// JSON kept as the text it is written as, which every copy shares.
///
/// A [`Value`] is some nine times the size of its text: every object is a
/// hash table, every key and every string an allocation of its own. What is
/// kept for as long as the session is open, the schema of each tool an MCP
/// server offers, is kept as this, and is a [`Value`] only while it is read.
#[derive(Clone, PartialEq, Eq)]
pub struct JsonText(Arc<str>);

impl JsonText {
    /// The JSON as it was written: by this app, without white space, and by
    /// anyone else ([`From<&RawValue>`](RawValue)) as they liked.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Read it as `T`.
    ///
    /// # Errors
    ///
    /// It spells no `T`. Nor does every text spell even a [`Value`]: passed
    /// over as JSON, it can still nest deeper than one is read, or hold half
    /// of a surrogate pair.
    pub fn read<'a, T: Deserialize<'a>>(&'a self) -> serde_json::Result<T> {
        serde_json::from_str(&self.0)
    }

    /// The value it spells, for the caller to look at and let go of; `null`
    /// for a text that can't be read. One made from a [`Value`] can be, up to
    /// the 127 levels JSON is read to.
    #[must_use]
    pub fn value(&self) -> Value {
        self.read().unwrap_or_default()
    }
}

impl From<&RawValue> for JsonText {
    fn from(raw: &RawValue) -> Self {
        Self(raw.get().into())
    }
}

impl From<&Value> for JsonText {
    fn from(value: &Value) -> Self {
        Self(value.to_string().into())
    }
}

impl From<Value> for JsonText {
    fn from(value: Value) -> Self {
        Self::from(&value)
    }
}

impl fmt::Debug for JsonText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {"b": {"minimum": 1}, "a": {"enum": ["é\n", "\"", null, 1.5]}},
            "required": ["b"]
        })
    }

    #[test]
    fn json_is_kept_as_its_text_and_reads_back_the_same() {
        let text = JsonText::from(schema());
        assert_eq!(
            text.as_str(),
            r#"{"type":"object","properties":{"b":{"minimum":1},"a":{"enum":["é\n","\"",null,1.5]}},"required":["b"]}"#,
            "the keys in their own order"
        );
        assert_eq!(text.value(), schema());
        assert_eq!(text, JsonText::from(&schema()));
        assert_ne!(text, JsonText::from(json!({})));
        assert_eq!(format!("{text:?}"), text.as_str());
    }

    /// What someone else wrote is kept as they wrote it, and may turn out
    /// not to be readable.
    #[test]
    fn a_text_from_elsewhere_is_kept_as_it_came() {
        let kept = |raw: &str| {
            let raw: &RawValue = serde_json::from_str(raw).expect("JSON");
            JsonText::from(raw)
        };
        let spaced = kept(" { \"a\" : [ 1 ] } ");
        assert_eq!(spaced.as_str(), "{ \"a\" : [ 1 ] }");
        assert_eq!(spaced.value(), json!({"a": [1]}));
        let cut = kept(r#""half \ud83d""#);
        assert!(cut.read::<Value>().is_err());
        assert_eq!(cut.value(), Value::Null);
    }

    #[test]
    fn a_copy_shares_the_text() {
        let text = JsonText::from(schema());
        assert!(std::ptr::eq(text.as_str(), text.clone().as_str()));
    }
}
