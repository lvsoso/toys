//! Non-secret settings and the macOS Keychain credential boundary.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

pub use crate::language::{Language, Locale};

pub const DEEPSEEK_BASE_URL: &str = "https://api.deepseek.com";
pub const GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai/";
pub const DEEPSEEK_MODELS: &[&str] = &["deepseek-flash", "deepseek-v4-pro"];
pub const GEMINI_MODELS: &[&str] = &["gemini-3.5-flash-lite", "gemini-4-hydrogen"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    #[default]
    Codex,
    Provider,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPosition {
    pub x: i32,
    pub top: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Language,
    pub hotkey: String,
    pub remember_position: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_position: Option<WindowPosition>,
    pub connection: ConnectionKind,
    pub base_url: String,
    pub model: String,
    pub codex_path: String,
    pub codex_model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::System,
            hotkey: "Alt+Space".into(),
            remember_position: true,
            window_position: None,
            connection: ConnectionKind::Codex,
            base_url: DEEPSEEK_BASE_URL.into(),
            model: DEEPSEEK_MODELS[0].into(),
            codex_path: default_codex_path(),
            codex_model: String::new(),
        }
    }
}

impl Settings {
    /// Offer presets only for recognized endpoints, while retaining custom model names.
    pub fn model_choices(&self) -> Vec<String> {
        let current = match self.connection {
            ConnectionKind::Codex => &self.codex_model,
            ConnectionKind::Provider => &self.model,
        };
        let presets = match self.connection {
            ConnectionKind::Codex => &[""][..],
            ConnectionKind::Provider => match self.endpoint().ok().as_ref().map(|url| url.as_str())
            {
                Some(
                    "https://api.deepseek.com/chat/completions"
                    | "https://api.deepseek.com/v1/chat/completions",
                ) => DEEPSEEK_MODELS,
                Some(
                    "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
                ) => GEMINI_MODELS,
                _ => &[],
            },
        };
        let mut models = vec![current.clone()];
        for model in presets {
            if !models.iter().any(|existing| existing == model) {
                models.push((*model).into());
            }
        }
        models
    }

    /// Validate the selected connection before saving or sending any content.
    pub fn validate(&self) -> Result<(), String> {
        match self.connection {
            ConnectionKind::Codex if self.codex_path.trim().is_empty() => {
                Err("请填写 Codex 可执行文件路径。".into())
            }
            ConnectionKind::Codex => Ok(()),
            ConnectionKind::Provider => {
                self.endpoint()?;
                if self.model.trim().is_empty() {
                    return Err("请填写 Provider 模型名称。".into());
                }
                Ok(())
            }
        }
    }

    /// Append the fixed protocol path; reject embedded credentials and unsafe transport.
    pub fn endpoint(&self) -> Result<reqwest::Url, String> {
        let mut url = reqwest::Url::parse(self.base_url.trim())
            .map_err(|_| "API 地址无效，请填写包含 https:// 的基础地址。")?;
        let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if url.host_str().is_none()
            || !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(
                "API 地址须使用 HTTPS（本机服务可用 HTTP），且不能包含凭据、查询参数或片段。"
                    .into(),
            );
        }
        let path = format!("{}/chat/completions", url.path().trim_end_matches('/'));
        url.set_path(&path);
        Ok(url)
    }

    /// Identify the destination, without model or secret data, to guard session switching.
    pub fn same_destination(&self, other: &Self) -> bool {
        self.connection == other.connection
            && match self.connection {
                ConnectionKind::Codex => self.codex_path == other.codex_path,
                ConnectionKind::Provider => self.endpoint().ok() == other.endpoint().ok(),
            }
    }

    /// Label the active backend without exposing credentials or a complete URL.
    pub fn label(&self) -> String {
        match self.connection {
            ConnectionKind::Codex if self.codex_model.is_empty() => "本地 Codex".into(),
            ConnectionKind::Codex => format!("Codex · {}", self.codex_model),
            ConnectionKind::Provider => format!("Provider · {}", self.model),
        }
    }
}

/// Locate common CLI installations, including npm's native executable for Finder launch.
fn default_codex_path() -> String {
    let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path)
                .map(|p| p.join("codex"))
                .collect()
        })
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".npm-global/bin/codex"));
    }
    candidates.extend(["/opt/homebrew/bin/codex", "/usr/local/bin/codex"].map(PathBuf::from));
    for path in candidates {
        if let Ok(resolved) = fs::canonicalize(&path) {
            // npm's JS launcher requires node in PATH, which Finder may not provide.
            if resolved.file_name().is_some_and(|name| name == "codex.js") {
                let arch = if cfg!(target_arch = "aarch64") {
                    "arm64"
                } else {
                    "x64"
                };
                let triple = if cfg!(target_arch = "aarch64") {
                    "aarch64"
                } else {
                    "x86_64"
                };
                if let Some(root) = resolved.parent().and_then(|p| p.parent()) {
                    let native = root.join(format!(
                        "node_modules/@openai/codex-darwin-{arch}/vendor/{triple}-apple-darwin/bin/codex"
                    ));
                    if native.is_file() {
                        return native.to_string_lossy().into_owned();
                    }
                }
            }
            return path.to_string_lossy().into_owned();
        }
    }
    "codex".into()
}

/// Keep the existing application identity so the hotkey setting survives P1.
pub fn directory() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("无法确定用户目录。")?;
    Ok(PathBuf::from(home).join("Library/Application Support/local.desktop-assistant.p0"))
}

/// Read non-secret preferences; old P0 files receive defaults for new fields.
pub fn load() -> Result<Option<Settings>, String> {
    load_from(&directory()?)
}

fn load_from(directory: &Path) -> Result<Option<Settings>, String> {
    match fs::read(directory.join("settings.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| "设置格式错误，请重新保存设置。".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取设置。".into()),
    }
}

/// Atomically replace preferences; credentials are never serialized here.
pub fn save(settings: &Settings) -> Result<(), String> {
    save_to(&directory()?, settings)
}

fn save_to(directory: &Path, settings: &Settings) -> Result<(), String> {
    fs::create_dir_all(directory).map_err(|_| "无法创建设置目录。")?;
    let bytes = serde_json::to_vec_pretty(settings).map_err(|_| "无法编码设置。")?;
    fs::write(directory.join("settings.json.tmp"), bytes).map_err(|_| "无法保存设置。")?;
    fs::rename(
        directory.join("settings.json.tmp"),
        directory.join("settings.json"),
    )
    .map_err(|_| "无法替换设置。".into())
}

/// A window move may change only the position in readable preferences.
pub fn save_window_position(
    directory: &Path,
    position: Option<WindowPosition>,
) -> Result<(), String> {
    let mut settings = load_from(directory)?.unwrap_or_default();
    if settings.remember_position && settings.window_position != position {
        settings.window_position = position;
        save_to(directory, &settings)?;
    }
    Ok(())
}

/// Store a user-entered key under its exact destination, never in process arguments.
#[cfg(target_os = "macos")]
pub fn save_key(settings: &Settings, key: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password(
        "local.desktop-assistant.p0.provider",
        settings.endpoint()?.as_str(),
        key.as_bytes(),
    )
    .map_err(|_| "无法保存 API key 到系统钥匙串。".into())
}

/// Return an optional credential. Access denied differs from an absent credential.
#[cfg(target_os = "macos")]
pub fn load_key(settings: &Settings) -> Result<Option<String>, String> {
    match security_framework::passwords::get_generic_password(
        "local.desktop-assistant.p0.provider",
        settings.endpoint()?.as_str(),
    ) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "钥匙串中的 API key 格式错误，请重新保存。".into()),
        Err(error) if error.code() == -25300 => Ok(None),
        Err(_) => Err("无法读取 API key，请检查系统钥匙串访问权限。".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p0_settings_upgrade_without_serializing_credentials() {
        let settings: Settings = serde_json::from_str(r#"{"hotkey":"Control+Space"}"#).unwrap();
        assert_eq!(settings.hotkey, "Control+Space");
        assert!(settings.remember_position);
        assert_eq!(settings.window_position, None);
        assert_eq!(settings.connection, ConnectionKind::Codex);
        let json = serde_json::to_value(&settings).unwrap();
        assert!(json.get("api_key").is_none());
        assert!(json.get("window_position").is_none());

        let with_pos = Settings {
            remember_position: false,
            window_position: Some(WindowPosition { x: 320, top: 840 }),
            ..settings
        };
        let encoded = serde_json::to_string(&with_pos).unwrap();
        assert_eq!(
            serde_json::from_str::<Settings>(&encoded).unwrap(),
            with_pos
        );
    }

    #[test]
    fn position_save_preserves_unreadable_files_and_newer_preferences() {
        let directory = std::env::temp_dir().join(format!(
            "desktop-assistant-position-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.json");
        let position = Some(WindowPosition { x: -320, top: 840 });

        fs::write(&path, b"{unfinished").unwrap();
        assert!(save_window_position(&directory, position).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{unfinished");

        let mut latest = Settings {
            model: "newly-selected-model".into(),
            ..Settings::default()
        };
        save_to(&directory, &latest).unwrap();
        save_window_position(&directory, position).unwrap();
        latest.window_position = position;
        assert_eq!(load_from(&directory).unwrap(), Some(latest.clone()));

        latest.remember_position = false;
        latest.window_position = None;
        save_to(&directory, &latest).unwrap();
        save_window_position(&directory, position).unwrap();
        assert_eq!(load_from(&directory).unwrap(), Some(latest));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn gemini_endpoint_and_models_stay_separate_from_other_providers() {
        let mut settings = Settings {
            connection: ConnectionKind::Provider,
            base_url: GEMINI_BASE_URL.into(),
            model: GEMINI_MODELS[0].into(),
            ..Settings::default()
        };
        assert_eq!(
            settings.endpoint().unwrap().as_str(),
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
        );
        assert_eq!(settings.model_choices(), GEMINI_MODELS);
        let gemini = settings.clone();
        settings.model = "custom-model".into();
        assert!(settings.same_destination(&gemini));
        assert_eq!(
            settings.model_choices(),
            ["custom-model", GEMINI_MODELS[0], GEMINI_MODELS[1]]
        );
        settings.base_url = DEEPSEEK_BASE_URL.into();
        assert!(!settings.same_destination(&gemini));
        assert_eq!(
            settings.model_choices(),
            ["custom-model", DEEPSEEK_MODELS[0], DEEPSEEK_MODELS[1]]
        );
        settings.base_url = "https://example.com/v1".into();
        assert_eq!(settings.model_choices(), ["custom-model"]);
        settings.connection = ConnectionKind::Codex;
        settings.codex_model = "local-custom-model".into();
        assert_eq!(settings.model_choices(), ["local-custom-model", ""]);
    }

    #[test]
    fn endpoints_preserve_prefix_and_reject_embedded_secrets_or_remote_http() {
        let mut settings = Settings {
            base_url: "https://example.com/custom/v1/".into(),
            ..Settings::default()
        };
        assert_eq!(
            settings.endpoint().unwrap().as_str(),
            "https://example.com/custom/v1/chat/completions"
        );
        for bad in [
            "http://example.com/v1",
            "https://user:secret@example.com",
            "https://example.com?key=secret",
            "file:///tmp/model",
        ] {
            settings.base_url = bad.into();
            assert!(settings.endpoint().is_err());
        }
        settings.base_url = "http://127.0.0.1:8000/v1".into();
        assert!(settings.endpoint().is_ok());
    }
}
