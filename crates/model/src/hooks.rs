//! The `hooks.json` passed to Claude Code with `--settings`.

use std::path::Path;

const TEMPLATE: &str = include_str!("../../../docs/reference/hooks.template.json");

/// The hooks file text, with every hook pointing at `hook_bin`.
pub fn hooks_json(hook_bin: &Path) -> String {
    // A JSON string literal, quotes included, so any path is safe.
    let quoted = serde_json::to_string(&hook_bin.to_string_lossy()).unwrap_or_default();
    TEMPLATE.replace("\"@HOOK@\"", &quoted)
}

/// The arguments that add our hooks to a Claude command.
pub fn settings_args(hooks_file: &Path) -> [String; 2] {
    ["--settings".to_string(), hooks_file.to_string_lossy().into_owned()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_hook_points_at_the_binary() {
        let text = hooks_json(Path::new("/opt/codes hq/\"hook\""));
        let v: Value = serde_json::from_str(&text).expect("valid JSON");
        let hooks = v["hooks"].as_object().unwrap();
        for event in [
            "SessionStart", "UserPromptSubmit", "PermissionRequest", "PostToolUse",
            "PostToolUseFailure", "Notification", "Stop", "StopFailure", "SessionEnd",
        ] {
            let cmd = &hooks[event][0]["hooks"][0];
            assert_eq!(cmd["command"], "/opt/codes hq/\"hook\"", "{event}");
            assert_eq!(cmd["args"], serde_json::json!([]), "{event}: exec form, no shell");
        }
        assert!(!text.contains("@HOOK@"));
    }
}
