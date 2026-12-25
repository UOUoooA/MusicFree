// =============================================================================
// AI 音乐顾问业务编排服务（ai_service）
// 核心工程能力（Phase 3）：
//   1. 真实听歌画像注入：读取登录用户近 30 天常听歌手/单曲与「我喜欢的音乐」，
//      动态融入 AI 提示词与推荐决策；
//   2. 多轮对话记忆管理：会话 CRUD + 防水平越权校验 + 历史上下文装配；
//   3. 真实曲目并发召回：基于 AI 给出的推荐关键词，使用 Tokio JoinSet 并发召回
//      带高清专辑封面的真实可播放曲目；
//   4. OpenAI 兼容大模型直连 + 无 Key 智能情绪引擎无缝兜底（面向最终用户零技术露馅）。
// =============================================================================

use std::collections::HashSet;

use chrono::Utc;
use musicfree_types::{AiChatMessage, AiConversationSummary, MusicSource, Track};
use serde_json::{json, Value};
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::repositories::ai_repo::{self, StoredAssistantPayload};
use crate::repositories::{history_repo, playlist_repo};
use crate::services::playlist_service;
use crate::state::AppState;

/// 用户的真实听歌画像摘要（用于个性化选歌）
#[derive(Debug, Default, Clone)]
pub struct UserTasteProfile {
    pub top_artists: Vec<String>,
    pub top_titles: Vec<String>,
    pub favorite_artists: Vec<String>,
}

impl UserTasteProfile {
    /// 是否采集到了足够用于个性化的真实听歌数据
    pub fn is_personalized(&self) -> bool {
        !self.top_artists.is_empty() || !self.favorite_artists.is_empty()
    }

    /// 合并去重后的用户偏爱歌手列表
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

    /// 拼装注入大模型 System Prompt 的自然语言画像片段
    pub fn to_prompt_snippet(&self) -> String {
        if !self.is_personalized() {
            return String::new();
        }
        let artists = self.merged_artists();
        let mut parts = Vec::new();
        if !artists.is_empty() {
            parts.push(format!(
                "用户近期常听或喜欢的歌手：{}",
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
                "常循环的单曲：{}",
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

/// 单轮策展推理输出
#[derive(Debug, Clone)]
pub struct CurationOutcome {
    pub mode: String,
    pub model_name: String,
    pub summary: String,
    pub keywords: Vec<String>,
    pub personalized: bool,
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
) -> AppResult<(Option<String>, String, Vec<AiChatMessage>)> {
    let title: String = prompt.chars().take(18).collect();
    let Some(uid) = user_id else {
        return Ok((None, title, Vec::new()));
    };

    let now = Utc::now();
    let model_label = state
        .config
        .llm_model
        .clone()
        .unwrap_or_else(|| "musicfree-curator".to_string());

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
            ai_repo::create_conversation(&state.db, &new_id, uid, &title, &model_label, now)
                .await?;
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
        text: text.to_string(),
        keywords: keywords.to_vec(),
        tracks: tracks.to_vec(),
    };
    let raw = serde_json::to_string(&payload).unwrap_or_else(|_| text.to_string());
    let msg_id =
        ai_repo::insert_message(&state.db, conversation_id, "assistant", &raw, 0, 0, now).await?;
    ai_repo::touch_conversation(&state.db, conversation_id, now).await?;
    Ok(msg_id)
}

/// 执行核心 AI 音乐策展推理（优先走配置的 OpenAI 兼容大模型，否则走内置情绪+画像引擎）
pub async fn run_curation(
    state: &AppState,
    prompt: &str,
    taste: &UserTasteProfile,
    history: &[AiChatMessage],
) -> CurationOutcome {
    let personalized = taste.is_personalized();

    // 分支 1：已配置外部大模型时，注入听歌画像与最近多轮上下文
    if let (Some(base), Some(key)) = (&state.config.llm_base_url, &state.config.llm_api_key) {
        let model = state
            .config
            .llm_model
            .clone()
            .unwrap_or_else(|| "gpt-4o-mini".to_string());
        let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));

        let taste_note = taste.to_prompt_snippet();
        let system_prompt = if taste_note.is_empty() {
            "你是 MusicFree 的专属音乐顾问，品味克制高级、语气自然温暖。请根据用户的心情或场景，写一段 50~120 字走心优雅的中文乐评推荐语，并给出 4 个最贴切且可直接用于搜索的歌手名或经典歌名。严格只输出 JSON：{\"summary\":\"...\",\"keywords\":[\"...\"]}".to_string()
        } else {
            format!(
                "你是 MusicFree 的专属音乐顾问，品味克制高级、语气自然温暖。参考画像：{taste_note}。请结合用户当前要求与他的听歌偏好，写一段 50~120 字走心优雅的中文乐评推荐语，并给出 4 个可直接用于音乐搜索的歌手名或经典歌名。严格只输出 JSON：{{\"summary\":\"...\",\"keywords\":[\"...\"]}}"
            )
        };

        let mut messages = vec![json!({ "role": "system", "content": system_prompt })];
        for h in history.iter().rev().take(6).rev() {
            messages.push(json!({ "role": h.role, "content": h.content }));
        }
        messages.push(json!({ "role": "user", "content": prompt }));

        let body = json!({
            "model": model,
            "temperature": 0.75,
            "messages": messages,
        });

        if let Ok(resp) = state
            .engine
            .http_client()
            .post(&endpoint)
            .bearer_auth(key)
            .json(&body)
            .send()
            .await
        {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(raw_content) = val
                    .pointer("/choices/0/message/content")
                    .and_then(|v| v.as_str())
                {
                    let clean_json = raw_content
                        .trim()
                        .trim_start_matches("```json")
                        .trim_start_matches("```")
                        .trim_end_matches("```")
                        .trim();
                    if let Ok(parsed) = serde_json::from_str::<Value>(clean_json) {
                        let summary = parsed
                            .get("summary")
                            .and_then(|v| v.as_str())
                            .unwrap_or("已为你挑好这一组契合当下氛围的歌曲，不妨戴上耳机慢慢听。")
                            .to_string();
                        let keywords = parsed
                            .get("keywords")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|i| i.as_str().map(str::trim))
                                    .filter(|s| !s.is_empty())
                                    .map(ToString::to_string)
                                    .take(5)
                                    .collect::<Vec<_>>()
                            })
                            .filter(|k| !k.is_empty())
                            .unwrap_or_else(|| vec![prompt.to_string()]);
                        return CurationOutcome {
                            mode: "llm".to_string(),
                            model_name: model,
                            summary,
                            keywords,
                            personalized,
                        };
                    }
                }
            }
        }
    }

    // 分支 2：内置多场景情绪与真实听歌画像融合策展引擎（自然温暖、零开发露馅）
    let lower = prompt.to_lowercase();
    let user_artists = taste.merged_artists();

    let (summary, keywords) = if lower.contains("口味")
        || lower.contains("画像")
        || lower.contains("懂我")
        || lower.contains("平时")
        || lower.contains("最近听")
    {
        if !user_artists.is_empty() {
            let lead: Vec<String> = user_artists.iter().take(3).cloned().collect();
            let mut kws = lead.clone();
            if kws.len() < 4 {
                for extra in ["方大同", "孙燕姿", "陶喆", "落日飞车"] {
                    if !kws.iter().any(|x| x == extra) && kws.len() < 4 {
                        kws.push(extra.to_string());
                    }
                }
            }
            (
                format!(
                    "翻看了你最近的收听记录，你对 {} 这类耐听又有质感的声音格外偏爱。沿着这条听觉脉络，我为你挑了一组气质相近、适合循环播放的单曲，看看哪一首最合你此刻的胃口。",
                    lead.join("、")
                ),
                kws,
            )
        } else {
            (
                "你还没有太多历史记录，我先为你挑选了一组兼具旋律感与耐听度的精选华语与独立作品——听几首喜欢的点亮红心后，我会越来越懂你的口味。".to_string(),
                vec!["孙燕姿".into(), "方大同".into(), "陶喆".into(), "落日飞车".into()],
            )
        }
    } else if lower.contains("代码")
        || lower.contains("专注")
        || lower.contains("学习")
        || lower.contains("工作")
        || lower.contains("自习")
    {
        (
            "需要沉下心来推进手头的事时，太抢戏的人声容易打断思路。我为你挑了一组克制、通透的钢琴与器乐声场，用轻柔的律动把外界杂音隔开，陪你稳稳进入心流状态。".to_string(),
            vec!["坂本龙一".into(), "久石让".into(), "Ludovico Einaudi".into(), "Lo-Fi".into()],
        )
    } else if lower.contains("雨")
        || lower.contains("开车")
        || lower.contains("兜风")
        || lower.contains("夜")
    {
        (
            "雨点敲打车窗或独自夜行时，最适合带一点温暖混响与松弛鼓点的旋律。这组歌有复古合成器的浪漫微醺，也有克制温柔的都市声线，打开音量让夜晚慢下来。".to_string(),
            vec!["落日飞车".into(), "告五人".into(), "方大同".into(), "陈奕迅".into()],
        )
    } else if lower.contains("运动")
        || lower.contains("健身")
        || lower.contains("跑步")
        || lower.contains("唤醒")
        || lower.contains("早")
    {
        (
            "给身体注入一点干脆利落的推进感！我挑了几首节奏清晰、律动明快的流行与电子单曲，前奏一响就能把精气神迅速拉起来，适合晨间出发或畅快流汗。".to_string(),
            vec!["Daft Punk".into(), "Coldplay".into(), "邓紫棋".into(), "Taylor Swift".into()],
        )
    } else if lower.contains("r&b")
        || lower.contains("爵士")
        || lower.contains("复古")
        || lower.contains("灵魂")
    {
        (
            "复古 R&B 与灵魂乐最迷人的地方在于松弛又精准的切分律动，以及像丝绒一样包裹耳朵的和声。下面这几首经典之作，随便点开哪一首都百听不腻。".to_string(),
            vec!["陶喆".into(), "方大同".into(), "落日飞车".into(), "周杰伦".into()],
        )
    } else if lower.contains("粤语")
        || lower.contains("怀旧")
        || lower.contains("经典")
        || lower.contains("老歌")
    {
        (
            "经典之所以经得起反复回放，是因为旋律里藏着最克制却最直击人心的情绪。为你整理了一组跨越黄金年代的华语与粤语口碑曲目，戴上耳机重温那份历久弥新的感动。".to_string(),
            vec!["陈奕迅".into(), "王菲".into(), "孙燕姿".into(), "林俊杰".into()],
        )
    } else if lower.contains("伤感")
        || lower.contains("emo")
        || lower.contains("治愈")
        || lower.contains("民谣")
        || lower.contains("放松")
    {
        (
            "情绪需要一个柔软的落脚点。这几首歌没有过度煽情，而是用干净的吉他、温暖的钢琴和低声倾诉陪伴你把心绪慢慢抚平，希望它们能给你一点安静的力量。".to_string(),
            vec!["毛不易".into(), "梁静茹".into(), "孙燕姿".into(), "许嵩".into()],
        )
    } else if lower.contains("英文")
        || lower.contains("欧美")
        || lower.contains("日")
        || lower.contains("电影")
        || lower.contains("原声")
    {
        (
            "为你切换到了更具画面感与国际制作水准的声场，从英伦迷幻吉他、细腻耳语流行到极具电影叙事张力的原声作品，每一首都很适合闭上眼睛细细品。".to_string(),
            vec!["Coldplay".into(), "RADWIMPS".into(), "Billie Eilish".into(), "Taylor Swift".into()],
        )
    } else {
        let mut kws = vec![
            "陈奕迅".into(),
            "陶喆".into(),
            "孙燕姿".into(),
            "落日飞车".into(),
        ];
        let tail = if let Some(fav) = user_artists.first() {
            if !kws.iter().any(|k| k == fav) {
                kws[3] = fav.clone();
            }
            format!("也悄悄融入了你平时常听的 {fav} 风格。")
        } else {
            "旋律、编曲和人声质感都很耐听。".to_string()
        };
        (
            format!(
                "循着你说的「{prompt}」，我为你精选了一组氛围贴切、可直接点播的高解析曲目，{tail}你可以先听听看，如果想换个更轻快或更安静的方向随时告诉我。"
            ),
            kws,
        )
    };

    CurationOutcome {
        mode: "curated".to_string(),
        model_name: "musicfree-curator".to_string(),
        summary,
        keywords,
        personalized,
    }
}

/// 根据 AI 给出的关键词列表，并发从核心引擎召回 6 首带高清封面的真实可播曲目
pub async fn fetch_recommended_tracks(state: &AppState, keywords: &[String]) -> Vec<Track> {
    let preferred_sources = [MusicSource::Netease, MusicSource::Qq];
    let mut join_set = JoinSet::new();

    for kw in keywords.iter().take(4) {
        let engine = state.engine.clone();
        let query = kw.clone();
        join_set.spawn(async move {
            let res = engine.search(&query, &preferred_sources, 4).await;
            res.tracks
        });
    }

    let mut buckets: Vec<Vec<Track>> = Vec::new();
    while let Some(res) = join_set.join_next().await {
        if let Ok(mut list) = res {
            // 优先保留拥有高清专辑封面的歌曲，确保对话内嵌卡片视觉饱满
            list.sort_by_key(|t| {
                !t.cover_url
                    .as_deref()
                    .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
            });
            if !list.is_empty() {
                buckets.push(list);
            }
        }
    }

    let mut picked: Vec<Track> = Vec::with_capacity(6);
    let mut seen_ids = HashSet::new();
    let mut seen_titles = HashSet::new();

    for round in 0..4 {
        for bucket in &buckets {
            if picked.len() >= 6 {
                return picked;
            }
            if let Some(t) = bucket.get(round) {
                let key = format!("{}|{}", t.title, t.artists);
                if seen_ids.insert(t.id.clone()) && seen_titles.insert(key) {
                    picked.push(t.clone());
                }
            }
        }
    }

    picked
}
