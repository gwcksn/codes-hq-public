//! OpenCode (E6, D38): our plugin and how an OpenCode agent is started.
//! Verified facts are in docs/reference/README.md "Verified for OpenCode".

use crate::files::write_atomic;
use std::path::Path;

/// The plugin, a folder with these two files (OpenCode 2.5 refuses a
/// single file).
pub const PLUGIN_JS: &str = include_str!("../opencode/index.js");
const PACKAGE_JSON: &str = r#"{"name":"codes-hq-opencode","private":true,"type":"module","main":"index.js"}
"#;

/// OpenCode reads extra config from this, on top of the user's own.
pub const CONFIG_VAR: &str = "OPENCODE_CONFIG_CONTENT";

/// OpenCode sets these for the commands its agent runs and the shells it
/// opens. With one of them set the plugin stays silent: that OpenCode was
/// started by the agent, it isn't the agent.
pub const NESTED_VARS: [&str; 2] = ["OPENCODE_SESSION_ID", "OPENCODE_TERMINAL"];

/// The plugin's code, calling `hook_bin`.
pub fn plugin_js(hook_bin: &Path) -> String {
    // A JS string literal, quotes included (JSON's are valid JS), so any path is safe.
    let quoted = serde_json::to_string(&hook_bin.to_string_lossy()).unwrap_or_default();
    PLUGIN_JS.replace("\"@HOOK@\"", &quoted)
}

/// Writes the plugin folder. Done at every start, like `hooks.json`, so it
/// always calls this build's hook.
pub fn write_plugin(dir: &Path, hook_bin: &Path) -> std::io::Result<()> {
    write_atomic(&dir.join("package.json"), PACKAGE_JSON.as_bytes())?;
    write_atomic(&dir.join("index.js"), plugin_js(hook_bin).as_bytes())
}

/// The extra config that loads the plugin: `{"plugin":["file:///…"]}`.
pub fn config_content(plugin_dir: &Path) -> String {
    let url = format!("file://{}", plugin_dir.to_string_lossy().replace('%', "%25").replace(' ', "%20"));
    serde_json::json!({ "plugin": [url] }).to_string()
}

/// Arguments after the account's command: a private server in the
/// terminal's own process, so the plugin sees this agent's environment.
pub fn start_args() -> [String; 1] {
    ["--standalone".to_string()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::temp_dir;
    use serde_json::Value;

    #[test]
    fn config_points_at_the_folder() {
        let v: Value = serde_json::from_str(&config_content(Path::new("/h/my state/opencode-plugin"))).unwrap();
        assert_eq!(v["plugin"][0], "file:///h/my%20state/opencode-plugin");
    }

    #[test]
    fn plugin_is_a_module_folder() {
        let dir = temp_dir("opencode-plugin");
        write_plugin(&dir, Path::new("/opt/codes hq/\"hook\"")).unwrap();
        let pkg: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("package.json")).unwrap()).unwrap();
        assert_eq!((pkg["type"].as_str(), pkg["main"].as_str()), (Some("module"), Some("index.js")));
        let js = std::fs::read_to_string(dir.join("index.js")).unwrap();
        assert!(js.contains("export default { id: \"codes-hq\", setup }"));
        assert!(js.contains(r#"const HOOK = "/opt/codes hq/\"hook\"";"#));
        assert!(!js.contains("\"@HOOK@\""));
        for var in NESTED_VARS {
            assert!(js.contains(&format!("process.env.{var}")), "{var}");
        }
    }
}
