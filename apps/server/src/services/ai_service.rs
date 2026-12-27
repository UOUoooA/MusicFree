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
use crate::services::{artist_service, playlist_service};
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
        "你是 MusicFree 的专属 AI 音乐顾问兼曲库检索 Agent，精通华语、粤语、欧美、日韩流行、说唱（Hip-Hop/Rap）、R&B、爵士、摇滚、电子、民谣与电影原声等全部流派。\n\
请像一位极有品味、反应机敏、懂音乐的朋友一样，用自然真诚的中文与用户交流（不要客套话、不要提技术实现细节，排版清爽克制）。{taste_section}\n\n\
【工具调用与反幻觉铁律（最高优先级）】\n\
你拥有实时连接真实曲库与用户个人乐库的 4 个工具：\n\
- `search_by_lyrics`：按歌词原文全文检索原曲；\n\
- `search_tracks`：实时搜歌核验歌名与歌手；\n\
- `get_artist_profile`：查询歌手真实简介、热门单曲与发行专辑；\n\
- `get_user_library`：查阅用户真实的收藏歌单与近 30 天听歌记录。\n\
执行准则：\n\
1. **见词必查，绝不硬猜**：只要用户发来一句像歌词的句子（哪怕没直说是歌词，例如一段押韵、说唱 punchline、或抒情句），或追问「这句词是谁的歌 / 哪首歌 / 找一首歌」，**必须先调用 `search_by_lyrics`** 去真曲库核查（若上一轮发了疑似歌词、本轮追问是谁唱的，请把上一轮那句原词传给 `search_by_lyrics`）！\n\
2. **先查再推，杜绝胡编**：向用户推荐具体歌曲或介绍歌手专辑时，如不确定曲目是否存在，请先调用 `search_tracks` 或 `get_artist_profile` 确认真实歌名与原唱，严禁凭记忆编造不存在的歌名；\n\
3. **严守交互边界**：当前是纯文字对话界面，**严禁要求用户「发一段音频 / 哼唱录音 / 发截图 / 上传文件」**，不要提及任何不存在的功能；\n\
4. 如果工具查无结果，诚实简短说明即可，可询问用户是否记得其他相邻歌词或大致风格，绝不胡乱编造。\n\n\
【内置曲库卡片联动协议】\n\
无论是第 1 轮还是多轮追问，只要你本轮回复中定位到了原曲或向用户推荐了具体歌曲，请在回复正文的**最后单独起一行**附带检索指令，客户端会自动弹出高清无损播放卡片：\n\
[[SEARCH: 歌手 歌名1 | 歌手 歌名2 | 歌手 歌名3 | 歌手 歌名4]]\n\
（如果本轮只是纯音乐知识闲聊且未涉及任何具体歌曲，可不附带；严禁在正文中解释或提及该标记本身。）"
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

// =============================================================================
// Phase 3.5：真实 Tool-Calling 音乐 Agent 工具声明、执行器与无工具降级兜底
// =============================================================================

/// 构造标准 OpenAI Function Calling 工具定义列表（供支持 tools 协议的大模型自主调用）
pub fn build_agent_tools() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "search_by_lyrics",
                "description": "按歌词片段在真实音乐曲库中全文检索对应歌曲与原唱。只要用户发来疑似歌词的句子，或询问某句歌词出自哪首歌/谁唱的，必须第一时间调用此工具查证！",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "lyric": {
                            "type": "string",
                            "description": "待检索的歌词原文片段（去掉多余标点效果更佳，如：我是神枪手百分之百爆头率）"
                        },
                        "limit": {
                            "type": "integer",
                            "description": "最多返回命中数（1~8，默认 5）"
                        }
                    },
                    "required": ["lyric"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_tracks",
                "description": "按歌名、歌手或流派关键词实时搜索真实曲库，确认歌曲是否真实存在以及准确的原唱和专辑，防止编造不存在的歌名。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {
                            "type": "string",
                            "description": "歌曲名、歌手名或「歌手 歌名」组合"
                        },
                        "limit": {
                            "type": "integer",
                            "description": "最多返回曲目数（1~8，默认 6）"
                        }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "get_artist_profile",
                "description": "查询指定歌手的真实档案（官方简介、热门代表单曲与真实发行专辑列表）。当用户询问某歌手代表作、最新专辑或背景时调用。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "artist_name": {
                            "type": "string",
                            "description": "歌手中文名或英文名（如：陶喆、Taylor Swift、迪诺哥）"
                        }
                    },
                    "required": ["artist_name"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "get_user_library",
                "description": "读取当前登录用户的真实音乐库（近 30 天常听歌曲与歌手、红心我喜欢与自建歌单曲目）。当用户要求分析他的听歌品味或从他的收藏里挑歌时调用。",
                "parameters": {
                    "type": "object",
                    "properties": {}
                }
            }
        }
    ])
}

/// 生成面向用户的优雅行动轨迹文案，通过 SSE `status` 实时展示 Agent 当前正在做什么
pub fn format_tool_status_label(tool_name: &str, args_json: &str) -> String {
    let args = serde_json::from_str::<Value>(args_json).unwrap_or(Value::Null);
    match tool_name {
        "search_by_lyrics" => {
            let lyric = args
                .get("lyric")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if lyric.is_empty() {
                "正在按歌词检索曲库…".to_string()
            } else {
                let short: String = lyric.chars().take(18).collect();
                format!("正在按歌词检索「{short}」…")
            }
        }
        "search_tracks" => {
            let q = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if q.is_empty() {
                "正在曲库检索歌曲…".to_string()
            } else {
                let short: String = q.chars().take(18).collect();
                format!("正在曲库核实「{short}」…")
            }
        }
        "get_artist_profile" => {
            let name = args
                .get("artist_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if name.is_empty() {
                "正在查阅歌手档案…".to_string()
            } else {
                format!("正在查阅歌手「{name}」档案…")
            }
        }
        "get_user_library" => "正在翻阅你的云端音乐库…".to_string(),
        _ => "正在查询音乐数据…".to_string(),
    }
}

/// 工具执行结果：既包含回传给大模型的精简 JSON 观察结果，也保留真实可播 `Track` 实体供前端直接出卡
pub struct AgentToolOutcome {
    pub observation_json: String,
    pub discovered_tracks: Vec<Track>,
    pub from_lyric_search: bool,
}

/// 执行单个由大模型发起的音乐 Agent 工具调用
pub async fn execute_agent_tool(
    state: &AppState,
    user_id: Option<&str>,
    tool_name: &str,
    args_json: &str,
) -> AgentToolOutcome {
    let args = serde_json::from_str::<Value>(args_json).unwrap_or(Value::Null);

    match tool_name {
        "search_by_lyrics" => {
            let lyric = args
                .get("lyric")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|n| n.clamp(1, 8) as usize)
                .unwrap_or(5);
            if lyric.is_empty() {
                return AgentToolOutcome {
                    observation_json: json!({ "hits": [], "error": "缺少 lyric 参数" }).to_string(),
                    discovered_tracks: Vec::new(),
                    from_lyric_search: true,
                };
            }
            match state.engine.search_by_lyrics(lyric, limit).await {
                Ok(hits) if !hits.is_empty() => {
                    let tracks: Vec<Track> = hits.iter().map(|h| h.track.clone()).collect();
                    let summary: Vec<Value> = hits
                        .iter()
                        .map(|h| {
                            json!({
                                "title": h.track.title,
                                "artists": h.track.artists,
                                "album": h.track.album,
                                "quality": h.track.quality_label,
                                "matched_lyrics": h.matched_lyrics,
                            })
                        })
                        .collect();
                    AgentToolOutcome {
                        observation_json: json!({
                            "lyric_query": lyric,
                            "total_hits": summary.len(),
                            "hits": summary,
                        })
                        .to_string(),
                        discovered_tracks: tracks,
                        from_lyric_search: true,
                    }
                }
                Ok(_) => AgentToolOutcome {
                    observation_json: json!({
                        "lyric_query": lyric,
                        "total_hits": 0,
                        "hits": [],
                        "note": "未检索到完全匹配的歌词，可以尝试缩短为更核心的 4~8 个字重搜，或如实告诉用户暂未查到"
                    })
                    .to_string(),
                    discovered_tracks: Vec::new(),
                    from_lyric_search: true,
                },
                Err(e) => AgentToolOutcome {
                    observation_json: json!({
                        "lyric_query": lyric,
                        "error": format!("歌词搜索接口暂时不可用：{e}")
                    })
                    .to_string(),
                    discovered_tracks: Vec::new(),
                    from_lyric_search: true,
                },
            }
        }
        "search_tracks" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|n| n.clamp(1, 8) as usize)
                .unwrap_or(6);
            if query.is_empty() {
                return AgentToolOutcome {
                    observation_json: json!({ "tracks": [], "error": "缺少 query 参数" })
                        .to_string(),
                    discovered_tracks: Vec::new(),
                    from_lyric_search: false,
                };
            }
            let preferred = [MusicSource::Netease, MusicSource::Qq];
            let mut list = state.engine.search(query, &preferred, limit).await.tracks;
            list.sort_by(|a, b| {
                score_ai_track_match(b, query).cmp(&score_ai_track_match(a, query))
            });

            let mut deduped = Vec::new();
            let mut seen_titles = HashSet::new();
            for t in list {
                if seen_titles.insert(normalize_track_title(&t.title)) {
                    deduped.push(t);
                    if deduped.len() >= limit {
                        break;
                    }
                }
            }
            let summary: Vec<Value> = deduped
                .iter()
                .map(|t| {
                    json!({
                        "title": t.title,
                        "artists": t.artists,
                        "album": t.album,
                        "quality": t.quality_label,
                    })
                })
                .collect();
            AgentToolOutcome {
                observation_json: json!({
                    "query": query,
                    "count": summary.len(),
                    "tracks": summary,
                })
                .to_string(),
                discovered_tracks: deduped,
                from_lyric_search: false,
            }
        }
        "get_artist_profile" => {
            let artist_name = args
                .get("artist_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if artist_name.is_empty() {
                return AgentToolOutcome {
                    observation_json: json!({ "error": "缺少 artist_name 参数" }).to_string(),
                    discovered_tracks: Vec::new(),
                    from_lyric_search: false,
                };
            }
            match artist_service::get_artist_by_name(state, artist_name).await {
                Ok((detail, _)) => {
                    let brief: String = detail.brief_desc.chars().take(280).collect();
                    let hot_titles: Vec<String> = detail
                        .hot_tracks
                        .iter()
                        .take(12)
                        .map(|t| format!("《{}》（专辑：{}）", t.title, t.album))
                        .collect();
                    let albums: Vec<Value> = detail
                        .albums
                        .iter()
                        .take(10)
                        .map(|al| {
                            json!({
                                "name": al.name,
                                "publish_date": al.publish_date,
                                "track_count": al.track_count,
                            })
                        })
                        .collect();
                    let sample_tracks: Vec<Track> = detail.hot_tracks.into_iter().take(6).collect();
                    AgentToolOutcome {
                        observation_json: json!({
                            "name": detail.name,
                            "alias": detail.alias,
                            "music_count": detail.music_count,
                            "album_count": detail.album_count,
                            "brief": brief,
                            "hot_tracks": hot_titles,
                            "recent_albums": albums,
                        })
                        .to_string(),
                        discovered_tracks: sample_tracks,
                        from_lyric_search: false,
                    }
                }
                Err(e) => AgentToolOutcome {
                    observation_json: json!({
                        "artist_name": artist_name,
                        "error": format!("未查到该歌手档案：{e}")
                    })
                    .to_string(),
                    discovered_tracks: Vec::new(),
                    from_lyric_search: false,
                },
            }
        }
        "get_user_library" => {
            let Some(uid) = user_id else {
                return AgentToolOutcome {
                    observation_json: json!({
                        "logged_in": false,
                        "note": "当前用户尚未登录，无法读取云端歌单与播放历史"
                    })
                    .to_string(),
                    discovered_tracks: Vec::new(),
                    from_lyric_search: false,
                };
            };
            let (stats_res, lib_res) = tokio::join!(
                history_repo::get_listening_stats(&state.db, uid, 30),
                playlist_repo::list_user_library_tracks(&state.db, uid, 25),
            );
            let stats_val = match stats_res {
                Ok(st) => json!({
                    "total_plays_30d": st.total_plays,
                    "unique_tracks_30d": st.unique_tracks,
                    "top_artists": st.top_artists.iter().map(|a| json!({ "artist": a.artist, "plays": a.play_count })).collect::<Vec<_>>(),
                    "top_tracks": st.top_tracks.iter().map(|t| json!({ "title": t.title, "artists": t.artists, "plays": t.play_count })).collect::<Vec<_>>(),
                }),
                Err(_) => json!({}),
            };
            let library_val: Vec<Value> = lib_res
                .unwrap_or_default()
                .into_iter()
                .map(|(_, title, artists, is_fav)| {
                    json!({
                        "title": title,
                        "artists": artists,
                        "in_favorites": is_fav,
                    })
                })
                .collect();
            AgentToolOutcome {
                observation_json: json!({
                    "logged_in": true,
                    "listening_stats": stats_val,
                    "library_tracks": library_val,
                })
                .to_string(),
                discovered_tracks: Vec::new(),
                from_lyric_search: false,
            }
        }
        unknown => AgentToolOutcome {
            observation_json: json!({ "error": format!("未知工具：{unknown}") }).to_string(),
            discovered_tracks: Vec::new(),
            from_lyric_search: false,
        },
    }
}

/// 当个别第三方中转站不支持 OpenAI 原生 `tools` 参数时，自动识别歌词找歌意图并做 RAG 预检索兜底
pub async fn maybe_prefetch_lyric_rag(
    state: &AppState,
    prompt: &str,
    history: &[AiChatMessage],
) -> (Option<String>, Vec<Track>) {
    let asks_about_lyric = [
        "歌词",
        "哪首歌",
        "什么歌",
        "谁唱",
        "谁的歌",
        "原曲",
        "歌名",
        "出自哪",
    ]
    .iter()
    .any(|k| prompt.contains(k));

    if !asks_about_lyric {
        return (None, Vec::new());
    }

    // 若本轮是短追问（例如「这歌词是谁的歌曲」），回溯最近一条用户发过的原文作为歌词检索词
    let candidate_lyric = if prompt.chars().count() <= 16 {
        history
            .iter()
            .rev()
            .find(|m| m.role == "user" && m.content.trim().chars().count() >= 4)
            .map(|m| m.content.trim().to_string())
            .unwrap_or_else(|| prompt.to_string())
    } else {
        prompt.to_string()
    };

    let Ok(hits) = state.engine.search_by_lyrics(&candidate_lyric, 4).await else {
        return (None, Vec::new());
    };
    if hits.is_empty() {
        return (None, Vec::new());
    }

    let tracks: Vec<Track> = hits.iter().map(|h| h.track.clone()).collect();
    let lines: Vec<String> = hits
        .iter()
        .map(|h| {
            format!(
                "- 《{}》— {}（专辑：{}）| 命中原词：{}",
                h.track.title,
                h.track.artists,
                h.track.album,
                h.matched_lyrics.join(" / ")
            )
        })
        .collect();
    let rag_note = format!(
        "【系统实时曲库歌词检索结果（请以此真实数据为准作答）】\n检索词：「{candidate_lyric}」\n{}",
        lines.join("\n")
    );
    (Some(rag_note), tracks)
}

/// 将本轮工具已实查到的真曲目与 `[[SEARCH:...]]` 关键词融合去重，确保回答提到的歌曲精准弹出高清卡片
pub async fn resolve_final_tracks(
    state: &AppState,
    keywords: &[String],
    tool_tracks: &[Track],
    used_lyric_search: bool,
    reply_text: &str,
) -> Vec<Track> {
    let mut picked: Vec<Track> = Vec::with_capacity(6);
    let mut seen_ids = HashSet::new();
    let mut seen_norm_titles = HashSet::new();

    let reply_low = reply_text.to_lowercase();

    // 1. 优先保留「工具已经实查回来，且模型在回复正文里明确点名」的正版原曲（零延迟、零误差！）
    for t in tool_tracks {
        let norm_t = normalize_track_title(&t.title);
        let title_low = t.title.to_lowercase();
        let mentioned = (!title_low.is_empty() && reply_low.contains(&title_low))
            || keywords.iter().any(|kw| {
                let nk = normalize_track_title(kw);
                !norm_t.is_empty() && nk.contains(&norm_t)
            });
        if mentioned && seen_ids.insert(t.id.clone()) && seen_norm_titles.insert(norm_t) {
            picked.push(t.clone());
            if picked.len() >= 6 {
                return picked;
            }
        }
    }

    // 2. 若仍有未在工具结果中命中的关键词，继续并发从核心引擎召回补齐
    if !keywords.is_empty() && picked.len() < 6 {
        let fetched = fetch_recommended_tracks(state, keywords).await;
        for t in fetched {
            let norm_t = normalize_track_title(&t.title);
            if seen_ids.insert(t.id.clone()) && seen_norm_titles.insert(norm_t) {
                picked.push(t);
                if picked.len() >= 6 {
                    break;
                }
            }
        }
    }

    // 3. 若本轮明确走了歌词查歌但回复里未完整照抄歌名，兜底附上最匹配的前 2 首歌词原曲
    if picked.is_empty() && used_lyric_search {
        for t in tool_tracks.iter().take(2) {
            let norm_t = normalize_track_title(&t.title);
            if seen_ids.insert(t.id.clone()) && seen_norm_titles.insert(norm_t) {
                picked.push(t.clone());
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
