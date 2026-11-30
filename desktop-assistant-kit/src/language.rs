//! Interface languages. Conversation text and model IDs are displayed verbatim.

use serde::{Deserialize, Serialize};

/// Stored preference. Old settings inherit the operating system's language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    Chinese,
    #[serde(rename = "en")]
    English,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    Chinese,
    English,
}

impl Locale {
    /// Resolve a system language tag against the two supported interface languages.
    pub fn from_tag(tag: &str) -> Self {
        if tag
            .split(['-', '_'])
            .next()
            .is_some_and(|lang| lang.eq_ignore_ascii_case("zh"))
        {
            Self::Chinese
        } else {
            Self::English
        }
    }

    pub fn text<'a>(self, chinese: &'a str, english: &'a str) -> &'a str {
        match self {
            Self::Chinese => chinese,
            Self::English => english,
        }
    }

    /// Localize application notices at display time, including failures retained in a session.
    pub fn message(self, message: &str) -> String {
        if self == Self::Chinese {
            return message.to_owned();
        }
        let english = match message {
            "图片超过 20 MiB，请缩小后重试。" => {
                "Image exceeds 20 MiB. Resize it and try again."
            }
            "无法识别图片格式。" | "不支持此图片格式。" | "图片损坏或格式不支持。" => {
                "The image is damaged or its format is unsupported."
            }
            "图片超过 2400 万像素，请缩小后重试。" => {
                "Image exceeds 24 megapixels. Resize it and try again."
            }
            "图片解码需要过多内存。" => "This image needs too much memory to decode.",
            "无法读取图片方向。" | "图片解码失败，请重新复制。" => {
                "Could not read the image. Copy it again."
            }
            "图片仍在处理，请稍候。" => "The image is still processing.",
            "每条消息最多 4 张图片。" => "You can attach up to four images per message.",
            "暂不读取文件路径；请打开图片后复制图片，或粘贴系统截图。" => {
                "Open the image and copy it, or paste a screenshot."
            }
            "剪贴板中没有图片。请先复制图片或截图。" => {
                "No image on the clipboard. Copy an image or screenshot first."
            }
            "P1 暂仅支持文字问答。图片已保留，请移除附件后发送；图片请求将在 P2 接入。" => {
                "Only text requests are supported. Remove the attached images to send."
            }
            "请填写 Codex 可执行文件路径。" => "Enter the path to the Codex executable.",
            "请填写 Provider 模型名称。" => "Enter a model name for this provider.",
            "API 地址无效，请填写包含 https:// 的基础地址。" => {
                "Enter a valid API base URL including https://."
            }
            "API 地址须使用 HTTPS（本机服务可用 HTTP），且不能包含凭据、查询参数或片段。" => {
                "Use HTTPS (HTTP is allowed for localhost). Remove credentials, query parameters and fragments from the URL."
            }
            "无法确定用户目录。" => "Could not locate the home directory.",
            "设置格式错误，请重新保存设置。" => {
                "The settings file is invalid. Save your settings again."
            }
            "无法读取设置。" => "Could not read settings.",
            "无法创建设置目录。" => "Could not create the settings folder.",
            "无法编码设置。" | "无法保存设置。" | "无法替换设置。" => {
                "Could not save settings."
            }
            "无法保存 API key 到系统钥匙串。" => {
                "Could not save the API key to Keychain."
            }
            "钥匙串中的 API key 格式错误，请重新保存。" => {
                "The API key in Keychain is invalid. Save it again."
            }
            "无法读取 API key，请检查系统钥匙串访问权限。" | "无法读取系统钥匙串中的 API key。" => {
                "Could not read the API key. Check Keychain access."
            }
            "全局快捷键未启用，可从菜单栏打开助手。" => {
                "The shortcut is inactive. Open lvsoso from the menu bar."
            }
            "请先停止当前回答，或等待完成；新草稿已保留。" => {
                "Stop the current response or wait for it to finish. Your draft is preserved."
            }
            "设置正在保存，请稍候。" => "Please wait while settings are being saved.",
            "请等待设置保存或当前回答结束后，再修改接入设置。" => {
                "Wait for the save or current response to finish before changing settings."
            }
            "请先返回并新建会话，再切换接入方式或地址，避免把原会话发送到其他服务。" => {
                "Start a new chat before changing the provider or endpoint."
            }
            "请等待当前回答或设置保存结束后，再切换模型。" => {
                "Wait for the response or save to finish before switching models."
            }
            "预设已填入，点击保存后生效。" => {
                "Preset filled in. Select Save to apply."
            }
            "请先处理当前草稿，再重试原问题。" => {
                "Send or clear your draft before retrying."
            }
            "请输入问题。" | "问题不能为空。" => "Enter a question.",
            "当前会话内容过长，请新建会话后发送。" => {
                "This conversation is too long. Start a new chat."
            }
            "请求超过总时限，请重试或缩短问题。" => {
                "The request timed out. Retry or shorten the question."
            }
            "请求已停止。" => "Request stopped.",
            "会话已关闭。" => "This chat is closed.",
            "无法初始化模型连接。" => "Could not initialize the connection.",
            "等待模型响应超时，请重试。" | "模型连接超时。" | "等待首段回答超时，请重试。" => {
                "The model did not respond in time. Try again."
            }
            "无法连接模型服务，请检查地址和网络。" => {
                "Could not connect. Check the endpoint and your network."
            }
            "模型服务拒绝了凭据或访问权限，请检查 API key。" => {
                "Access denied. Check your API key and permissions."
            }
            "模型或 API 地址不存在，请检查基础地址和模型名称。" => {
                "Model or endpoint not found. Check the base URL and model name."
            }
            "模型服务限流或额度不足，请稍后重试。" => {
                "Rate or quota limit reached. Check your quota or try again later."
            }
            "模型服务暂时出错，请稍后重试。" => {
                "The service is temporarily unavailable. Try again later."
            }
            "模型服务未返回 SSE 流，请检查是否支持 Chat Completions 流式协议。" => {
                "No SSE stream received. Check that the endpoint supports streaming Chat Completions."
            }
            "回答流等待超时，已保留收到的内容。" => {
                "The stream timed out. The partial response is preserved."
            }
            "回答连接中断，已保留收到的内容。" => {
                "The connection was interrupted. The partial response is preserved."
            }
            "回答流提前结束，未收到完整结束标志，请重试。" | "回答缺少正常结束状态，请重试。" => {
                "The response stream ended before completion. Try again."
            }
            "模型返回了无法解析的流式数据。" | "模型返回的流式格式不受支持。" => {
                "The model returned an invalid or unsupported stream."
            }
            "模型在生成过程中返回错误，请检查模型与额度后重试。" => {
                "Generation failed. Check the model and quota, then retry."
            }
            "P1 仅支持文字回答，模型返回了工具调用。" => {
                "The model requested a tool. Only text responses are supported."
            }
            "模型在结束状态后继续返回正文，协议异常。" => {
                "Protocol error: text arrived after the response ended."
            }
            "回答超过大小限制，已停止接收。" => {
                "Response size limit reached. Receiving stopped."
            }
            "回答达到模型输出上限，已保留部分内容。" => {
                "Model output limit reached. The partial response is preserved."
            }
            "模型服务停止了这次回答，请调整问题。" => {
                "The service stopped the response. Try rephrasing your question."
            }
            "模型未以正常文字回答结束，请检查模型配置。" => {
                "The model did not finish a text response. Check its configuration."
            }
            "模型流包含无效 UTF-8 文本。" => "The model stream contained invalid UTF-8.",
            "单个流式事件超过大小限制。" | "Codex 单个事件超过大小限制。" => {
                "A stream event exceeded the size limit."
            }
            "无法启动 Codex，请检查可执行文件路径。" => {
                "Could not start Codex. Check its executable path."
            }
            "当前仅验证 Codex CLI 0.172.0。请使用该版本，或切换 Provider。" => {
                "Use Codex CLI 0.172.0 or switch to an API provider."
            }
            "无法启动 Codex App Server。" => "Could not start Codex App Server.",
            "无法打开 Codex 输入通道。"
            | "无法打开 Codex 输出通道。"
            | "Codex 输入通道已关闭。"
            | "无法读取 Codex 输出。" => "Could not communicate with Codex.",
            "当前 Codex 配置不能应用 P1 的工具限制，请改用 Provider。" => {
                "Tool restrictions cannot be applied with this Codex configuration. Switch to an API provider."
            }
            "Codex 未确认临时会话，已停止发送。" => {
                "Codex did not confirm a temporary chat. Sending stopped."
            }
            "Codex 未返回会话 ID。" => "Codex did not return a session ID.",
            "Codex 请求失败，请检查登录状态、模型、网络和额度。"
            | "Codex 生成失败，请检查登录状态、模型、网络和额度后重试。" => {
                "Codex request failed. Check sign-in, model, network and quota."
            }
            "Codex 请求了 P1 不支持的工具或授权，已停止本次请求。"
            | "Codex 返回了 P1 不支持的工具任务，已停止本次请求。"
            | "Codex 请求了 P1 不支持的授权或工具，已停止初始化。" => {
                "Codex requested unsupported permissions or tools. The request was stopped."
            }
            "Codex 返回了无效文本增量。"
            | "Codex 返回了无法解析的协议数据。"
            | "Codex 协议响应缺少结果。" => "Codex returned an invalid protocol response.",
            "Codex 未返回文字回答，请重试。" => {
                "Codex did not return a text response. Try again."
            }
            "Codex 已中断回答，请重试。" => "Codex interrupted the response. Try again.",
            "无法构建 Codex 请求。" => "Could not build the Codex request.",
            "Codex 进程已退出，请检查登录状态与本机配置。" => {
                "Codex exited. Check sign-in and local settings."
            }
            "等待 Codex 回答超时，请重试。" => "Codex timed out. Try again.",
            "Codex 初始化失败，请检查登录、版本和本机配置。" => {
                "Could not initialize Codex. Check sign-in, version and local settings."
            }
            _ => return localize_details(message),
        };
        english.to_owned()
    }
}

/// Preserve native error details and numeric HTTP status codes in composite notices.
fn localize_details(message: &str) -> String {
    for (source, translated) in [
        (
            " 恢复原配置失败：",
            " Restoring the previous settings failed: ",
        ),
        (
            " 恢复原快捷键失败：",
            " Restoring the previous shortcut failed: ",
        ),
    ] {
        if let Some((cause, detail)) = message.split_once(source) {
            return format!(
                "{}{translated}{}",
                Locale::English.message(cause),
                Locale::English.message(detail)
            );
        }
    }
    if let Some(code) = message
        .strip_prefix("模型请求被拒绝（HTTP ")
        .and_then(|tail| tail.strip_suffix("），请检查地址、模型和请求配置。"))
    {
        return format!(
            "Request rejected (HTTP {code}). Check the endpoint, model and request settings."
        );
    }
    if let Some(reason) = message.strip_suffix("。仍可从菜单栏打开助手或修改快捷键。")
    {
        let reason = reason
            .replace("快捷键格式无效：", "Invalid shortcut: ")
            .replace(
                "无法注销旧快捷键 ",
                "Could not unregister the previous shortcut ",
            )
            .replace(
                "；未保存新绑定，请重启后确认系统注册状态",
                ". The new shortcut was not saved. Restart and check the registration",
            )
            .replace("；新快捷键回滚失败：", ". Could not restore the shortcut: ")
            .replace("无法撤销新快捷键：", "Could not remove the new shortcut: ")
            .replace("快捷键 ", "Shortcut ")
            .replace(" 注册失败：", " could not be registered: ")
            .replace('：', ": ");
        return format!("{reason}. Open lvsoso from the menu bar to change the shortcut.");
    }
    message.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn saved_language_round_trips_and_old_settings_follow_system() {
        let old: Settings = serde_json::from_str(r#"{"hotkey":"Alt+Space"}"#).unwrap();
        assert_eq!(old.language, Language::System);
        for language in [Language::System, Language::Chinese, Language::English] {
            let original = Settings {
                language,
                ..old.clone()
            };
            let saved = serde_json::to_string(&original).unwrap();
            assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), original);
        }
        assert_eq!(Locale::from_tag("zh-Hans-CN"), Locale::Chinese);
        assert_eq!(Locale::from_tag("zh_TW"), Locale::Chinese);
        assert_eq!(Locale::from_tag("de-DE"), Locale::English);
    }

    #[test]
    fn model_errors_keep_status_and_rollback_details() {
        let message =
            Locale::English.message("模型请求被拒绝（HTTP 418），请检查地址、模型和请求配置。");
        assert!(message.contains("HTTP 418") && message.contains("rejected"));
        let conflict = "快捷键 Alt+Space 注册失败：in use。仍可从菜单栏打开助手或修改快捷键。";
        assert!(
            Locale::English
                .message(conflict)
                .contains("Alt+Space could not be registered: in use")
        );
        assert!(Locale::English.message("无法保存设置。 恢复原快捷键失败：无法撤销新快捷键：in use。仍可从菜单栏打开助手或修改快捷键。").starts_with("Could not save settings. Restoring the previous shortcut failed: Could not remove"));
    }
}
