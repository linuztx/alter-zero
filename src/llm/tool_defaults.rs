//! Built-in defaults from the trusted tools.toml (docs/tools/tools.md).
//! The lead and its agents share one snapshot for schemas and execution.

use super::tools;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct ToolDefaults {
    pub bash: Shell,
    pub bashwait: Wait,
    pub powershell: Shell,
    pub powershellwait: Wait,
    pub read: Read,
    pub agent: Agent,
    pub agentoutput: Wait,
    pub imagegen: ImageDefaults,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Shell {
    pub timeout_seconds: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Wait {
    pub wait_seconds: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Read {
    pub max_lines: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Agent {
    pub run_in_background: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub(super) struct ImageDefaults {
    pub quality: ImageQuality,
    pub size: ImageSize,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum ImageQuality {
    #[default]
    Auto,
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(super) enum ImageSize {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "1024x1024")]
    Square,
    #[serde(rename = "1024x1536")]
    Portrait,
    #[serde(rename = "1536x1024")]
    Landscape,
}

impl Default for ToolDefaults {
    fn default() -> Self {
        // Keep the library's no-config path free of file I/O and parsing.
        // A test pins the embedded file to the same executor defaults.
        let seconds = tools::BASH_DEFAULT_TIMEOUT_MS / 1000;
        let shell = Shell {
            timeout_seconds: seconds,
        };
        let wait = Wait {
            wait_seconds: seconds,
        };
        Self {
            bash: shell,
            bashwait: wait,
            powershell: shell,
            powershellwait: wait,
            read: Read {
                max_lines: tools::READ_DEFAULT_LIMIT,
            },
            agent: Agent {
                run_in_background: true,
            },
            agentoutput: Wait { wait_seconds: 0 },
            imagegen: ImageDefaults::default(),
        }
    }
}

impl ToolDefaults {
    /// A changed wait in seconds, shared by dispatch and the live clock.
    pub(super) fn wait_override(&self, name: &str) -> Option<u64> {
        let base = Self::default();
        match name {
            "bash" if self.bash != base.bash => Some(self.bash.timeout_seconds),
            tools::POWERSHELL_TOOL if self.powershell != base.powershell => {
                Some(self.powershell.timeout_seconds)
            }
            tools::BASH_WAIT_TOOL if self.bashwait != base.bashwait => {
                Some(self.bashwait.wait_seconds)
            }
            tools::POWERSHELL_WAIT_TOOL if self.powershellwait != base.powershellwait => {
                Some(self.powershellwait.wait_seconds)
            }
            tools::AGENT_OUTPUT_TOOL if self.agentoutput != base.agentoutput => {
                Some(self.agentoutput.wait_seconds)
            }
            _ => None,
        }
    }

    /// Return a separate effective call only when an override fills an
    /// omitted argument. Keep the model's original bytes for wire replay.
    pub(super) fn apply(&self, call: &tools::ToolCallRequest) -> Option<tools::ToolCallRequest> {
        let base = Self::default();
        match call.name.as_str() {
            "read" if self.read != base.read => fill(call, "limit", self.read.max_lines),
            tools::AGENT_TOOL_NAME if self.agent != base.agent => {
                fill(call, "run_in_background", self.agent.run_in_background)
            }
            name => fill(call, "wait", self.wait_override(name)?),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let max = tools::BASH_MAX_TIMEOUT_MS / 1000;
        for (name, shell) in [("bash", self.bash), ("powershell", self.powershell)] {
            if !(1..=max).contains(&shell.timeout_seconds) {
                return Err(format!(
                    "{name}.timeout_seconds must be between 1 and {max}"
                ));
            }
        }
        for (name, wait, cap) in [
            ("bashwait", self.bashwait, max),
            ("powershellwait", self.powershellwait, max),
            ("agentoutput", self.agentoutput, tools::AGENT_WAIT_MAX_SECS),
        ] {
            if wait.wait_seconds > cap {
                return Err(format!("{name}.wait_seconds must be between 0 and {cap}"));
            }
        }
        if self.read.max_lines == 0 {
            return Err("read.max_lines must be positive".into());
        }
        Ok(())
    }
}

// Borrow the values so a long shell command or agent prompt isn't decoded.
// The optional fields use the tool parsers’ convention that null means absent.
fn fill(
    call: &tools::ToolCallRequest,
    key: &str,
    value: impl Serialize,
) -> Option<tools::ToolCallRequest> {
    use serde_json::value::RawValue;
    use std::collections::BTreeMap;
    let mut fields: BTreeMap<String, &RawValue> = serde_json::from_str(&call.arguments).ok()?;
    let supplied = |field: &str| fields.get(field).is_some_and(|v| v.get() != "null");
    if supplied(key)
        || (key == "wait"
            && call.name != tools::AGENT_OUTPUT_TOOL
            && (supplied("timeout") || supplied("timeout_ms")))
    {
        return None;
    }
    let default = serde_json::value::to_raw_value(&value).ok()?;
    fields.insert(key.to_string(), &default);
    Some(tools::ToolCallRequest {
        id: call.id.clone(),
        name: call.name.clone(),
        arguments: serde_json::to_string(&fields).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn changed_defaults_fill_only_missing_arguments() {
        let mut defaults = ToolDefaults::default();
        defaults.bash.timeout_seconds = 3;
        defaults.powershell.timeout_seconds = 6;
        defaults.bashwait.wait_seconds = 0;
        defaults.powershellwait.wait_seconds = 7;
        defaults.read.max_lines = 8;
        defaults.agent.run_in_background = false;
        defaults.agentoutput.wait_seconds = 1;
        for (name, args, key, expected) in [
            ("bash", json!({"command":"echo ok"}), "wait", json!(3)),
            (
                "powershell",
                json!({"command":"Get-Date"}),
                "wait",
                json!(6),
            ),
            ("bashwait", json!({"id":"a"}), "wait", json!(0)),
            ("powershellwait", json!({"id":"a"}), "wait", json!(7)),
            ("read", json!({"path":"doc","offset":2}), "limit", json!(8)),
            (
                "agent",
                json!({"description":"d","prompt":"task"}),
                "run_in_background",
                json!(false),
            ),
            ("agentoutput", json!({"id":"a"}), "wait", json!(1)),
        ] {
            let mut call = tools::ToolCallRequest {
                name: name.into(),
                id: "1".into(),
                arguments: args.to_string(),
            };
            assert!(ToolDefaults::default().apply(&call).is_none());
            let effective = defaults.apply(&call).expect(name);
            let mut updated = args.clone();
            updated[key] = expected;
            assert_eq!(
                serde_json::from_str::<Value>(&effective.arguments).unwrap(),
                updated
            );
            assert_eq!(call.arguments, args.to_string(), "preserve replay");
            // JSON null deserializes like an omitted Option in the tool parsers.
            let mut omitted = args.clone();
            omitted[key] = Value::Null;
            call.arguments = omitted.to_string();
            let filled = defaults.apply(&call).expect("null is an omitted value");
            assert_eq!(
                serde_json::from_str::<Value>(&filled.arguments).unwrap(),
                updated
            );
            updated[key] = if key == "run_in_background" {
                json!(true)
            } else {
                json!(0)
            };
            call.arguments = updated.to_string();
            assert!(
                defaults.apply(&call).is_none(),
                "respect explicit {name}.{key}"
            );
        }
        for (name, raw) in [
            ("bash", r#"{"command":"x","timeout_ms":50}"#),
            ("bashwait", r#"{"id":"x","timeout":50}"#),
            ("bash", r#"{"command":"a","wait":"1"}"#),
            ("read", r#"{"file_path":"x","limit":2}"#),
            ("read", r#"{"file_path":"unfinished"#),
            ("read", "[]"),
            ("bash_session", "{}"),
            ("mcp__server__read", "{}"),
        ] {
            let call = tools::ToolCallRequest {
                name: name.into(),
                id: "1".into(),
                arguments: raw.into(),
            };
            assert!(defaults.apply(&call).is_none(), "{name} {raw}");
        }
    }
}
