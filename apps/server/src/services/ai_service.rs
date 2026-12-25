// =============================================================================
// AI 音乐顾问业务编排服务（ai_service · 真实大模型流式透传版）
// 核心工程能力：
//   1. BYOK（Bring Your Own Key）配置解析：优先使用前端透传的用户自有 API 配置
//      （绝不写入数据库、绝不写入日志），其次回退服务端 .env 默认配置；均未配置时
//      明确返回 41201 引导前往配置，彻底杜绝假装聪明的规则 Mock；
//   2. 真实上游大模型 `stream: true` 逐 Token SSE 解析 + 尾部 `[[SEARCH: ...]]` 隐式标签过滤；
//   3. 真实听歌画像注入：自动结合登录用户近 30 天常听歌手/单曲与喜欢歌单；
//   4. 真实高清曲目并发召回 + 多轮对话持久化（ai_conversations / ai_messages）。
// =============================================================================

use std::collections::HashSet;
use std::time::{Duration, Instant};

use chrono::Utc;
use musicfree_types::{AiChatMessage, AiConversationSummary, MusicSource, Track};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::repositories::ai_repo::{self, StoredAssistantPayload};
use crate::repositories::{history_repo, playlist_repo};
use crate::services::playlist_service;
use crate::state::AppState;

/// 前端按请求透传的用户自有大模型配置（仅内存瞬时使用，严禁持久化或打印日志）
#[derive(Debug, Clone, Deserialize)]
pub struct ClientLlmConfig {
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model: String,
}

/// 解析完成、随时可发起真实上游请求的大模型连接参数
#[derive(Clone)]
pub struct ResolvedLlmConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

/// 判断地址是否为本机服务（如本地 Ollama / LM Studio，允许无 API Key 访问）
fn is_local_endpoint(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://[::1]")
}

/// 将任意合法的 OpenAI 兼容 Base URL 规范化为 `/chat/completions` 完整地址
pub fn build_chat_completions_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

/// 构造专用于大模型的长超时 HTTP 客户端（防大模型思考/长文输出时 10s 短超时中断）
pub fn build_llm_http_client() -> Client {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .user_agent("MusicFree-AI-Client/1.0")
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// 解析本轮应当使用的真实大模型配置：
///   1. 优先采用用户在前端配置的自有 API（BYOK）；
///   2. 其次回退到服务端 `.env` 预置的默认大模型；
///   3. 两者皆无时明确返回 41201，由前端引导用户前往配置，绝不使用假数据敷衍。
pub fn resolve_llm_config(
    state: &AppState,
    client_cfg: Option<&ClientLlmConfig>,
) -> AppResult<ResolvedLlmConfig> {
    if let Some(cfg) = client_cfg {
        let base_url = cfg.base_url.trim().to_string();
        let api_key = cfg.api_key.trim().to_string();
        let model = cfg.model.trim().to_string();

        if !base_url.is_empty() && !model.is_empty() {
            if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
                return Err(AppError::BadRequest(
                    "接口地址必须以 http:// 或 https:// 开头".to_string(),
                ));
            }
            if api_key.is_empty() && !is_local_endpoint(&base_url) {
                return Err(AppError::PreconditionFailed(
                    "请填写你的 API Key 后再开始对话".to_string(),
                ));
            }
            return Ok(ResolvedLlmConfig {
                base_url,
                api_key,
                model,
            });
        }
    }

    if let (Some(base), Some(key)) = (&state.config.llm_base_url, &state.config.llm_api_key) {
        let base_t = base.trim();
        let key_t = key.trim();
        if !base_t.is_empty() && !key_t.is_empty() {
            let model = state
                .config
                .llm_model
                .clone()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| "gpt-4o-mini".to_string());
            return Ok(ResolvedLlmConfig {
                base_url: base_t.to_string(),
                api_key: key_t.to_string(),
                model,
            });
        }
    }

    Err(AppError::PreconditionFailed(
        "尚未配置 AI 模型 API，请先前往配置你的接口地址与 API Key".to_string(),
    ))
}

/// 检查服务端 `.env` 是否预置了默认大模型
pub fn server_llm_status(state: &AppState) -> (bool, Option<String>) {
    let configured = state
        .config
        .llm_base_url
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        && state
            .config
            .llm_api_key
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    let model = if configured {
        Some(
            state
                .config
                .llm_model
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "gpt-4o-mini".to_string()),
        )
    } else {
        None
    };
    (configured, model)
}

/// 将上游大模型错误状态码与正文整理成用户看得懂的精准提示
pub fn format_upstream_llm_error(status: u16, body: &str) -> String {
    let raw_msg = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("message"))
                .and_then(|m| m.as_str())
                .map(ToString::to_string)
        })
        .unwrap_or_default();

    let hint = match status {
        401 => "API Key 无效或已过期",
        402 => "该 API 账号余额不足",
        403 => "无权限访问该模型或地区受限",
        404 => "接口地址或模型名称不存在，请核对 Base URL 与 Model",
        429 => "上游模型触发限流或配额耗尽，请稍后再试",
        _ => "模型接口返回异常",
    };

    if raw_msg.is_empty() {
        format!("{hint} (HTTP {status})")
    } else {
        let short: String = raw_msg.chars().take(160).collect();
        format!("{hint} (HTTP {status})：{short}")
    }
}

/// 向用户填写的真实大模型发起一次极简握手测试，返回 (耗时毫秒, 模型回执预览)
pub async fn test_llm_connection(cfg: &ClientLlmConfig) -> AppResult<(u64, String)> {
    let base_url = cfg.base_url.trim();
    let api_key = cfg.api_key.trim();
    let model = cfg.model.trim();

    if base_url.is_empty() || model.is_empty() {
        return Err(AppError::BadRequest(
            "请完整填写接口地址与模型名称".to_string(),
        ));
    }
    if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
        return Err(AppError::BadRequest(
            "接口地址必须以 http:// 或 https:// 开头".to_string(),
        ));
    }
    if api_key.is_empty() && !is_local_endpoint(base_url) {
        return Err(AppError::BadRequest("请填写有效的 API Key".to_string()));
    }

    let endpoint = build_chat_completions_url(base_url);
    let client = build_llm_http_client();
    let start = Instant::now();

    let mut req = client.post(&endpoint).json(&json!({
        "model": model,
        "max_tokens": 16,
        "temperature": 0.1,
        "messages": [
            { "role": "user", "content": "请仅回复：OK" }
        ]
    }));
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("无法连接到模型接口，请检查网络或代理：{e}")))?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();

    if !(200..300).contains(&status) {
        return Err(AppError::Upstream(format_upstream_llm_error(status, &text)));
    }

    let preview = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| {
            v.pointer("/choices/0/message/content")
                .and_then(|c| c.as_str())
                .map(|s| s.trim().chars().take(40).collect::<String>())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "连接正常".to_string());

    Ok((start.elapsed().as_millis() as u64, preview))
}

/// 用户的真实听歌画像摘要
#[derive(Debug, Default, Clone)]
pub struct UserTasteProfile {
    pub top_artists: Vec<String>,
    pub top_titles: Vec<String>,
    pub favorite_artists: Vec<String>,
}

impl UserTasteProfile {
    pub fn is_personalized(&self) -> bool {
        !self.top_artists.is_empty() || !self.favorite_artists.is_empty()
    }

    pub fn merged_artists(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for a in self.top_artists.iter().chain(self.favorite_artists.iter()) {
            let clean = a.trim();
            if !clean.is_empty() && seen.insert(clean.to_string()) {
                out.push(clean.to_string());
            }
        }
        out
    }

    pub fn to_prompt_snippet(&self) -> String {
        if !self.is_personalized() {
            return String::new();
        }
        let artists = self.merged_artists();
        let mut parts = Vec::new();
        if !artists.is_empty() {
            parts.push(format!(
                "用户近期常听或红心喜欢的歌手：{}",
                artists
                    .iter()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("、")
            ));
        }
        if !self.top_titles.is_empty() {
            parts.push(format!(
                "近期最常循环的单曲：{}",
                self.top_titles
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("、")
            ));
        }
        parts.join("；")
    }
}

/// 构造发送给真实大模型的完整 messages 数组（System Prompt + 听歌画像 + 最近多轮记忆 + 本轮输入）
pub fn build_llm_messages(
    prompt: &str,
    taste: &UserTasteProfile,
    history: &[AiChatMessage],
) -> Vec<Value> {
    let taste_note = taste.to_prompt_snippet();
    let taste_section = if taste_note.is_empty() {
        String::new()
    } else {
        format!("\n\n【用户真实听歌偏好参考】\n{taste_note}\n当用户要求结合自身口味推荐，或未指明特定曲风时，可自然参考这些偏好；当用户明确指定某种流派（例如说唱、摇滚、爵士、古典等）时，务必优先严格满足用户当下指定流派。")
    };

    let system_prompt = format!(
        "你是 MusicFree 的专属 AI 音乐顾问，精通华语、粤语、欧美、日韩流行、说唱（Hip-Hop/Rap）、R&B、爵士、摇滚、电子、民谣与电影原声等全部流派。\n\
请像一位有品味的懂音乐的朋友一样，用自然流畅、真诚具体的中文与用户对话（不要套话，也不要提任何技术实现细节；排版尽量清爽克制，用简短分段或列表介绍每首歌，不要堆砌多余符号）。{taste_section}\n\n\
【内置曲库联动协议（每轮必守，极其重要）】\n\
无论是第 1 轮对话还是后续多轮追问，只要你本轮回复中推荐或提到了具体歌曲或歌手，就**必须**在回复正文的**最后单独起一行**附带检索指令，否则客户端无法为用户展示可播放的歌曲卡片！格式严格如下：\n\
[[SEARCH: 歌手 歌名1 | 歌手 歌名2 | 歌手 歌名3 | 歌手 歌名4]]\n\
规则：\n\
1. 尽量给出具体准确的「歌手 歌名」（3~4 项，用竖线 | 分隔），客户端会自动为你匹配正版高清封面与无损直链；\n\
2. 仅当用户纯闲聊音乐知识且你完全没有推荐任何歌曲时，才不输出该标记；\n\
3. 严禁在正文中提及或解释 [[SEARCH:...]] 这个标记本身。"
    );

    let mut messages = vec![json!({ "role": "system", "content": system_prompt })];
    // 注入最近 8 条历史消息实现真正的多轮追问记忆
    for h in history.iter().rev().take(8).rev() {
        if !h.content.trim().is_empty() {
            messages.push(json!({ "role": h.role, "content": h.content }));
        }
    }
    messages.push(json!({ "role": "user", "content": prompt }));
    messages
}

/// 尾部隐式检索标签流式过滤器：
///   - 在模型逐字吐出正文时，安全保留末尾最多 9 个字符缓冲，避免 `[[SEARCH:` 被跨 chunk 截断；
///   - 一旦识别到 `[[SEARCH:`，立即切换为静默采集模式，不把标记原样露给用户；
///   - 流结束后调用 `finish()` 返回残余正文与解析出的推荐关键词数组。
pub struct SearchTagFilter {
    pending: String,
    capturing_tag: bool,
    tag_buf: String,
}

const SEARCH_TAG_PREFIX: &str = "[[SEARCH:";

impl SearchTagFilter {
    pub fn new() -> Self {
        Self {
            pending: String::new(),
            capturing_tag: false,
            tag_buf: String::new(),
        }
    }

    /// 喂入一小段模型新生成的文本，返回可安全立即推送给前端的纯净文本增量
    pub fn push(&mut self, chunk: &str) -> String {
        if chunk.is_empty() {
            return String::new();
        }
        if self.capturing_tag {
            self.tag_buf.push_str(chunk);
            return String::new();
        }

        self.pending.push_str(chunk);
        if let Some(pos) = self.pending.find(SEARCH_TAG_PREFIX) {
            let safe_before = self.pending[..pos].to_string();
            let rest = self.pending[pos + SEARCH_TAG_PREFIX.len()..].to_string();
            self.pending.clear();
            self.capturing_tag = true;
            self.tag_buf.push_str(&rest);
            return safe_before;
        }

        // 按 UTF-8 字符数保留最后 9 个字符以防 `[[SEARCH:` 跨块截断
        let total_chars = self.pending.chars().count();
        let keep_chars = SEARCH_TAG_PREFIX.len();
        if total_chars > keep_chars {
            let emit_chars = total_chars - keep_chars;
            if let Some((split_byte, _)) = self.pending.char_indices().nth(emit_chars) {
                let emit = self.pending[..split_byte].to_string();
                let remain = self.pending[split_byte..].to_string();
                self.pending = remain;
                return emit;
            }
        }
        String::new()
    }

    /// 结束流解析：返回剩余可发送的正文与提取出的搜索关键词列表
    pub fn finish(self) -> (String, Vec<String>) {
        if !self.capturing_tag {
            return (self.pending, Vec::new());
        }
        let raw_inside = self
            .tag_buf
            .split("]]")
            .next()
            .unwrap_or(&self.tag_buf)
            .trim();
        let keywords: Vec<String> = raw_inside
            .split(&['|', '｜', '、', ',', '，', '\n'][..])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .take(5)
            .collect();
        (String::new(), keywords)
    }
}

impl Default for SearchTagFilter {
    fn default() -> Self {
        Self::new()
    }
}

/// 读取登录用户的真实听歌画像（近 30 天历史统计 + 我喜欢的音乐）
pub async fn load_user_taste_profile(state: &AppState, user_id: Option<&str>) -> UserTasteProfile {
    let Some(uid) = user_id else {
        return UserTasteProfile::default();
    };

    let mut profile = UserTasteProfile::default();

    if let Ok(stats) = history_repo::get_listening_stats(&state.db, uid, 30).await {
        profile.top_artists = stats
            .top_artists
            .into_iter()
            .take(5)
            .map(|a| a.artist)
            .collect();
        profile.top_titles = stats
            .top_tracks
            .into_iter()
            .take(5)
            .map(|t| t.title)
            .collect();
    }

    if let Ok(fav_pid) = playlist_service::ensure_favorite_playlist(state, uid).await {
        if let Ok(fav_tracks) = playlist_repo::list_playlist_tracks(&state.db, &fav_pid).await {
            let mut seen = HashSet::new();
            for rec in fav_tracks.into_iter().take(12) {
                let first_artist = rec
                    .artists
                    .split(&['/', '、', ','][..])
                    .next()
                    .unwrap_or(&rec.artists)
                    .trim()
                    .to_string();
                if !first_artist.is_empty() && seen.insert(first_artist.clone()) {
                    profile.favorite_artists.push(first_artist);
                }
            }
        }
    }

    profile
}

/// 列出当前用户的全部历史 AI 对话
pub async fn list_conversations(
    state: &AppState,
    user_id: &str,
) -> AppResult<Vec<AiConversationSummary>> {
    ai_repo::list_conversations(&state.db, user_id, 40).await
}

/// 查询指定会话的消息记录（严格校验归属人，杜绝水平越权）
pub async fn get_conversation_messages(
    state: &AppState,
    user_id: &str,
    conversation_id: &str,
) -> AppResult<Vec<AiChatMessage>> {
    let Some((owner_id, _)) = ai_repo::find_conversation_meta(&state.db, conversation_id).await?
    else {
        return Err(AppError::NotFound("对话不存在或已被删除".to_string()));
    };
    if owner_id != user_id {
        return Err(AppError::Forbidden("无权查看他人的对话记录".to_string()));
    }
    ai_repo::list_messages(&state.db, conversation_id, 80).await
}

/// 删除指定会话（严格校验归属人）
pub async fn delete_conversation(
    state: &AppState,
    user_id: &str,
    conversation_id: &str,
) -> AppResult<()> {
    let Some((owner_id, _)) = ai_repo::find_conversation_meta(&state.db, conversation_id).await?
    else {
        return Err(AppError::NotFound("对话不存在或已被删除".to_string()));
    };
    if owner_id != user_id {
        return Err(AppError::Forbidden("无权删除他人的对话记录".to_string()));
    }
    ai_repo::delete_conversation(&state.db, conversation_id).await
}

/// 为当前轮次准备或复用会话，并将用户消息持久化落库（已登录用户）
pub async fn prepare_user_turn(
    state: &AppState,
    user_id: Option<&str>,
    requested_conv_id: Option<&str>,
    prompt: &str,
    model_name: &str,
) -> AppResult<(Option<String>, String, Vec<AiChatMessage>)> {
    let title: String = prompt.chars().take(18).collect();
    let Some(uid) = user_id else {
        return Ok((None, title, Vec::new()));
    };

    let now = Utc::now();
    let (conv_id, conv_title, history) = match requested_conv_id.filter(|s| !s.trim().is_empty()) {
        Some(existing_id) => {
            let Some((owner_id, existing_title)) =
                ai_repo::find_conversation_meta(&state.db, existing_id).await?
            else {
                return Err(AppError::NotFound("所选对话不存在".to_string()));
            };
            if owner_id != uid {
                return Err(AppError::Forbidden("无权向他人对话追加消息".to_string()));
            }
            let prev = ai_repo::list_messages(&state.db, existing_id, 12).await?;
            ai_repo::touch_conversation(&state.db, existing_id, now).await?;
            (existing_id.to_string(), existing_title, prev)
        }
        None => {
            let new_id = Uuid::new_v4().to_string();
            ai_repo::create_conversation(&state.db, &new_id, uid, &title, model_name, now).await?;
            (new_id, title, Vec::new())
        }
    };

    ai_repo::insert_message(&state.db, &conv_id, "user", prompt, 0, 0, now).await?;
    Ok((Some(conv_id), conv_title, history))
}

/// 将本轮 AI 回复与真实召回的曲目列表持久化写入 ai_messages
pub async fn save_assistant_turn(
    state: &AppState,
    conversation_id: &str,
    text: &str,
    keywords: &[String],
    tracks: &[Track],
) -> AppResult<i64> {
    let now = Utc::now();
    let payload = StoredAssistantPayload {
        text: text.trim().to_string(),
        keywords: keywords.to_vec(),
        tracks: tracks.to_vec(),
    };
    let raw = serde_json::to_string(&payload).unwrap_or_else(|_| text.to_string());
    let msg_id =
        ai_repo::insert_message(&state.db, conversation_id, "assistant", &raw, 0, 0, now).await?;
    ai_repo::touch_conversation(&state.db, conversation_id, now).await?;
    Ok(msg_id)
}

/// 一次性（非流式）调用真实大模型做策展，供 `/api/v1/ai/recommend` 使用
pub async fn call_llm_once(
    llm: &ResolvedLlmConfig,
    prompt: &str,
    taste: &UserTasteProfile,
) -> AppResult<(String, Vec<String>)> {
    let endpoint = build_chat_completions_url(&llm.base_url);
    let client = build_llm_http_client();
    let messages = build_llm_messages(prompt, taste, &[]);

    let mut req = client.post(&endpoint).json(&json!({
        "model": llm.model,
        "temperature": 0.75,
        "messages": messages,
    }));
    if !llm.api_key.is_empty() {
        req = req.bearer_auth(&llm.api_key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("连接大模型服务失败：{e}")))?;
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(AppError::Upstream(format_upstream_llm_error(status, &body)));
    }

    let full_text = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| {
            v.pointer("/choices/0/message/content")
                .and_then(|c| c.as_str())
                .map(ToString::to_string)
        })
        .ok_or_else(|| AppError::Upstream("大模型返回格式异常，缺少回复正文".to_string()))?;

    let mut filter = SearchTagFilter::new();
    let mut clean = filter.push(&full_text);
    let (tail, mut keywords) = filter.finish();
    clean.push_str(&tail);
    let clean_trimmed = clean.trim().to_string();
    if keywords.is_empty() {
        keywords = extract_fallback_keywords(&clean_trimmed);
    }
    Ok((clean_trimmed, keywords))
}

/// 清理从 Markdown 列表或书名号中提取出来的候选检索词（去掉破折号、标点与多余空白）
fn clean_extracted_keyword(raw: &str) -> String {
    let replaced = raw
        .replace(
            ['—', '–', '－', '《', '》', '「', '」', '*', '`', '"', '\''],
            " ",
        )
        .replace(" - ", " ");
    let collapsed: Vec<&str> = replaced
        .trim_matches(|c: char| {
            matches!(
                c,
                ':' | '：' | '?' | '？' | '!' | '！' | '.' | '。' | ',' | '，'
            )
        })
        .split_whitespace()
        .collect();
    collapsed.join(" ")
}

/// 兜底曲目关键词提取器：
///   - 当大模型在多轮对话中列出了具体推荐歌单（例如 `- **Taylor Swift — Sweet Nothing**: ...`
///     或出现多首 `《歌名》`），但偶发漏写了末尾 `[[SEARCH: ...]]` 时，自动从回复正文补全检索词；
///   - 对纯闲聊（无列表推荐且不足 2 个书名号）保持静默，绝不误弹无关卡片。
pub fn extract_fallback_keywords(reply_text: &str) -> Vec<String> {
    let mut extracted: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // 策略 1：识别列表行里的加粗歌名/歌手（如 `- **Taylor Swift — Sweet Nothing**: ...` 或 `1. **稻香**`）
    for line in reply_text.lines() {
        let trimmed = line.trim();
        let is_list_item = trimmed.starts_with("- ")
            || trimmed.starts_with("* ")
            || trimmed.starts_with("• ")
            || trimmed.chars().next().is_some_and(|c| c.is_ascii_digit())
                && (trimmed.contains(". ") || trimmed.contains("、"));
        if !is_list_item {
            continue;
        }
        if let Some(start) = trimmed.find("**") {
            let after_start = &trimmed[start + 2..];
            if let Some(end) = after_start.find("**") {
                let candidate = clean_extracted_keyword(&after_start[..end]);
                let char_len = candidate.chars().count();
                if (2..=48).contains(&char_len) && seen.insert(candidate.to_lowercase()) {
                    extracted.push(candidate);
                    if extracted.len() >= 4 {
                        return extracted;
                    }
                }
            }
        }
    }

    if !extracted.is_empty() {
        return extracted;
    }

    // 策略 2：若回复中集中推荐了 >= 2 首《书名号》曲目，提取前 4 首作为检索词
    let mut guillemets: Vec<String> = Vec::new();
    let mut rest = reply_text;
    while let Some(s) = rest.find('《') {
        let after = &rest[s + '《'.len_utf8()..];
        let Some(e) = after.find('》') else {
            break;
        };
        let candidate = clean_extracted_keyword(&after[..e]);
        let char_len = candidate.chars().count();
        if (2..=36).contains(&char_len) && seen.insert(candidate.to_lowercase()) {
            guillemets.push(candidate);
        }
        rest = &after[e + '》'.len_utf8()..];
    }

    if guillemets.len() >= 2 {
        guillemets.truncate(4);
        return guillemets;
    }

    Vec::new()
}

/// 标准化歌曲主标题用于强去重（忽略大小写及括号内的 Live / Studio Sessions / Remix 后缀）
fn normalize_track_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth = 0u32;
    for ch in title.chars() {
        match ch {
            '(' | '（' | '[' | '【' => depth += 1,
            ')' | '）' | ']' | '】' => depth = depth.saturating_sub(1),
            _ if depth == 0
                && (ch.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&ch)) =>
            {
                for lc in ch.to_lowercase() {
                    out.push(lc);
                }
            }
            _ => {}
        }
    }
    if out.is_empty() {
        title.trim().to_lowercase()
    } else {
        out
    }
}

/// 针对单条 AI 推荐检索词对候选曲目打分（优先原唱正版 + 高清封面，压低山寨翻唱与伴奏）
fn score_ai_track_match(track: &Track, query: &str) -> i32 {
    let mut score = 0;
    let q_low = query.trim().to_lowercase();
    let title_low = track.title.to_lowercase();
    let norm_title = normalize_track_title(&track.title);
    let norm_query = normalize_track_title(query);
    let artists_low = track.artists.to_lowercase();

    if track
        .cover_url
        .as_deref()
        .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
    {
        score += 25;
    }

    // 歌名匹配度
    if !norm_title.is_empty() && norm_query.contains(&norm_title) {
        score += 35;
    }
    // 歌手名精准匹配加权（有效剔除像 "Taylor Swifta" 这样的山寨高仿账号）
    let artist_exact_in_query = artists_low
        .split(&['/', '、', ','][..])
        .map(str::trim)
        .filter(|a| a.chars().count() >= 2)
        .any(|a| q_low.contains(a));
    if artist_exact_in_query {
        score += 45;
    } else if !artists_low.is_empty() && artists_low.contains(&q_low) {
        score += 35;
    }

    // 若原曲名不含版本修饰（非 live/remix/studio session），给原版 studio 录制更高分
    if !title_low.contains('(') && !title_low.contains('（') {
        score += 10;
    }
    for noisy in ["翻唱", "伴奏", "cover", "dj版", "remix", "纯音乐版", "教学"] {
        if title_low.contains(noisy) || track.album.to_lowercase().contains(noisy) {
            score -= 40;
        }
    }

    score
}

/// 根据真实大模型输出的检索关键词，并发从核心引擎召回 4~6 首互不重复的正版高清曲目
pub async fn fetch_recommended_tracks(state: &AppState, keywords: &[String]) -> Vec<Track> {
    if keywords.is_empty() {
        return Vec::new();
    }
    let preferred_sources = [MusicSource::Netease, MusicSource::Qq];
    let mut join_set = JoinSet::new();

    for (order, kw) in keywords.iter().take(5).enumerate() {
        let engine = state.engine.clone();
        let query = kw.clone();
        join_set.spawn(async move {
            let res = engine.search(&query, &preferred_sources, 6).await;
            (order, query, res.tracks)
        });
    }

    let mut ordered_buckets: Vec<(usize, Vec<Track>)> = Vec::new();
    while let Some(res) = join_set.join_next().await {
        if let Ok((order, query, mut list)) = res {
            list.sort_by(|a, b| {
                score_ai_track_match(b, &query).cmp(&score_ai_track_match(a, &query))
            });
            if !list.is_empty() {
                ordered_buckets.push((order, list));
            }
        }
    }
    // 保持与模型推荐列表一致的展示顺序，观感更对齐
    ordered_buckets.sort_by_key(|(order, _)| *order);

    let mut picked: Vec<Track> = Vec::with_capacity(6);
    let mut seen_ids = HashSet::new();
    let mut seen_norm_titles = HashSet::new();

    // 第一轮：优先为每个推荐词各取 1 首最贴合的正版原唱
    for (_, bucket) in &ordered_buckets {
        if picked.len() >= 6 {
            return picked;
        }
        if let Some(t) = bucket.iter().find(|t| {
            let norm = normalize_track_title(&t.title);
            !seen_ids.contains(&t.id) && !seen_norm_titles.contains(&norm)
        }) {
            seen_ids.insert(t.id.clone());
            seen_norm_titles.insert(normalize_track_title(&t.title));
            picked.push(t.clone());
        }
    }

    // 第二轮：若词条数少于 4（例如仅推荐了 1~2 位歌手），继续从各桶补充不同歌名的代表作凑齐最多 6 首；
    // 严格按标准化主标题去重，绝不会塞入同一首歌的翻唱版或重复 Live 版！
    if picked.len() < 4 || ordered_buckets.len() <= 3 {
        for round in 1..4 {
            for (_, bucket) in &ordered_buckets {
                if picked.len() >= 6 {
                    return picked;
                }
                if let Some(t) = bucket.get(round) {
                    let norm = normalize_track_title(&t.title);
                    if seen_ids.insert(t.id.clone()) && seen_norm_titles.insert(norm) {
                        picked.push(t.clone());
                    }
                }
            }
        }
    }

    picked
}

#[cfg(test)]
mod tests {
    use super::{extract_fallback_keywords, normalize_track_title};

    #[test]
    fn test_fallback_keywords_from_markdown_list() {
        let reply = "\
这几首很适合晚上放松听：\n\
- **Taylor Swift — Sweet Nothing**: 钢琴轻轻铺着，很安稳。\n\
- **Taylor Swift — invisible string**: 原声吉他清亮。\n\
- **Taylor Swift — the lakes**: 弦乐带一点复古气息。\n\
- **Taylor Swift — peace**: 编曲克制，适合独处。";
        let kws = extract_fallback_keywords(reply);
        assert_eq!(kws.len(), 4);
        assert_eq!(kws[0], "Taylor Swift Sweet Nothing");
        assert_eq!(kws[3], "Taylor Swift peace");
    }

    #[test]
    fn test_fallback_keywords_silent_on_smalltalk() {
        let reply = "布鲁斯音阶通常在自然小调基础上加入了降五音，因此自带一种慵懒微醺的张力。";
        let kws = extract_fallback_keywords(reply);
        assert!(kws.is_empty());
    }

    #[test]
    fn test_normalize_track_title_strips_versions() {
        assert_eq!(
            normalize_track_title("invisible string"),
            normalize_track_title("invisible string (the long pond studio sessions)")
        );
        assert_eq!(
            normalize_track_title("稻香"),
            normalize_track_title("稻香（Live）")
        );
    }
}
