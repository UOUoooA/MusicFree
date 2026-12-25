// =============================================================================
// AI 对话记忆数据访问层（ai_conversations / ai_messages）
// 职责：
//   - 管理用户的 AI 选歌多轮会话（创建、按最近活跃排序查询、防越权归属检查、删除）；
//   - 持久化每轮用户提问与 AI 策展回复（assistant 消息以结构化 JSON 保存乐评与曲目列表，
//     同时向后兼容纯文本记录）；
//   - 严格双引擎兼容（SQLite + PostgreSQL），全参数化查询，零 SELECT *。
// =============================================================================

use chrono::{DateTime, Utc};
use musicfree_types::{AiChatMessage, AiConversationSummary, Track};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::db::{parse_rfc3339_utc, Database};
use crate::error::AppResult;

/// 写入 ai_messages.content 的结构化存储包（用于无痛保存每轮推荐曲目与关键词）
#[derive(Debug, Serialize, Deserialize)]
pub struct StoredAssistantPayload {
    pub text: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

/// 解析存储在数据库里的消息正文：兼容纯文本（user）与结构化 JSON（assistant）
fn decode_message_content(role: &str, raw: String) -> (String, Vec<String>, Vec<Track>) {
    if role == "assistant" {
        if let Ok(parsed) = serde_json::from_str::<StoredAssistantPayload>(&raw) {
            return (parsed.text, parsed.keywords, parsed.tracks);
        }
    }
    (raw, Vec::new(), Vec::new())
}

/// 创建一条新的 AI 对话会话记录
pub async fn create_conversation(
    db: &Database,
    id: &str,
    user_id: &str,
    title: &str,
    model: &str,
    now: DateTime<Utc>,
) -> AppResult<AiConversationSummary> {
    match db {
        Database::Sqlite(pool) => {
            let now_str = now.to_rfc3339();
            sqlx::query(
                r#"
                INSERT INTO ai_conversations (id, user_id, title, model, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                "#,
            )
            .bind(id)
            .bind(user_id)
            .bind(title)
            .bind(model)
            .bind(&now_str)
            .bind(&now_str)
            .execute(pool)
            .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                r#"
                INSERT INTO ai_conversations (id, user_id, title, model, created_at, updated_at)
                VALUES ($1, $2, $3, $4, $5, $6)
                "#,
            )
            .bind(id)
            .bind(user_id)
            .bind(title)
            .bind(model)
            .bind(now)
            .bind(now)
            .execute(pool)
            .await?;
        }
    }

    Ok(AiConversationSummary {
        id: id.to_string(),
        title: title.to_string(),
        model: model.to_string(),
        created_at: now,
        updated_at: now,
    })
}

/// 查询指定用户的历史会话列表（按最后活跃时间倒序）
pub async fn list_conversations(
    db: &Database,
    user_id: &str,
    limit: i64,
) -> AppResult<Vec<AiConversationSummary>> {
    match db {
        Database::Sqlite(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT id, title, model, created_at, updated_at
                FROM ai_conversations
                WHERE user_id = ?1
                ORDER BY updated_at DESC
                LIMIT ?2
                "#,
            )
            .bind(user_id)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| AiConversationSummary {
                    id: r.get("id"),
                    title: r.get("title"),
                    model: r.get("model"),
                    created_at: parse_rfc3339_utc(r.get("created_at")),
                    updated_at: parse_rfc3339_utc(r.get("updated_at")),
                })
                .collect())
        }
        Database::Postgres(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT id, title, model, created_at, updated_at
                FROM ai_conversations
                WHERE user_id = $1
                ORDER BY updated_at DESC
                LIMIT $2
                "#,
            )
            .bind(user_id)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| AiConversationSummary {
                    id: r.get("id"),
                    title: r.get("title"),
                    model: r.get("model"),
                    created_at: r.get("created_at"),
                    updated_at: r.get("updated_at"),
                })
                .collect())
        }
    }
}

/// 查询会话归属人 ID 与标题（用于严格防越权校验）
pub async fn find_conversation_meta(
    db: &Database,
    conversation_id: &str,
) -> AppResult<Option<(String, String)>> {
    let row = match db {
        Database::Sqlite(pool) => sqlx::query(
            r#"
                SELECT user_id, title
                FROM ai_conversations
                WHERE id = ?1
                "#,
        )
        .bind(conversation_id)
        .fetch_optional(pool)
        .await?
        .map(|r| (r.get::<String, _>("user_id"), r.get::<String, _>("title"))),
        Database::Postgres(pool) => sqlx::query(
            r#"
                SELECT user_id, title
                FROM ai_conversations
                WHERE id = $1
                "#,
        )
        .bind(conversation_id)
        .fetch_optional(pool)
        .await?
        .map(|r| (r.get::<String, _>("user_id"), r.get::<String, _>("title"))),
    };
    Ok(row)
}

/// 刷新会话最后活跃时间
pub async fn touch_conversation(
    db: &Database,
    conversation_id: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query("UPDATE ai_conversations SET updated_at = ?1 WHERE id = ?2")
                .bind(now.to_rfc3339())
                .bind(conversation_id)
                .execute(pool)
                .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query("UPDATE ai_conversations SET updated_at = $1 WHERE id = $2")
                .bind(now)
                .bind(conversation_id)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

/// 删除指定会话（外键 ON DELETE CASCADE 自动级联清理 ai_messages）
pub async fn delete_conversation(db: &Database, conversation_id: &str) -> AppResult<()> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query("DELETE FROM ai_conversations WHERE id = ?1")
                .bind(conversation_id)
                .execute(pool)
                .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query("DELETE FROM ai_conversations WHERE id = $1")
                .bind(conversation_id)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

/// 写入单条对话消息，返回自增消息 ID
pub async fn insert_message(
    db: &Database,
    conversation_id: &str,
    role: &str,
    raw_content: &str,
    prompt_tokens: i32,
    completion_tokens: i32,
    now: DateTime<Utc>,
) -> AppResult<i64> {
    let id = match db {
        Database::Sqlite(pool) => {
            let res = sqlx::query(
                r#"
                INSERT INTO ai_messages
                    (conversation_id, role, content, prompt_tokens, completion_tokens, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                "#,
            )
            .bind(conversation_id)
            .bind(role)
            .bind(raw_content)
            .bind(prompt_tokens)
            .bind(completion_tokens)
            .bind(now.to_rfc3339())
            .execute(pool)
            .await?;
            res.last_insert_rowid()
        }
        Database::Postgres(pool) => {
            sqlx::query_scalar(
                r#"
                INSERT INTO ai_messages
                    (conversation_id, role, content, prompt_tokens, completion_tokens, created_at)
                VALUES ($1, $2, $3, $4, $5, $6)
                RETURNING id
                "#,
            )
            .bind(conversation_id)
            .bind(role)
            .bind(raw_content)
            .bind(prompt_tokens)
            .bind(completion_tokens)
            .bind(now)
            .fetch_one(pool)
            .await?
        }
    };
    Ok(id)
}

/// 按时间正序拉取某会话内的全部对话消息（自动反序列化 assistant 推荐曲目）
pub async fn list_messages(
    db: &Database,
    conversation_id: &str,
    limit: i64,
) -> AppResult<Vec<AiChatMessage>> {
    match db {
        Database::Sqlite(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT id, conversation_id, role, content, created_at
                FROM ai_messages
                WHERE conversation_id = ?1
                ORDER BY created_at ASC, id ASC
                LIMIT ?2
                "#,
            )
            .bind(conversation_id)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    let role: String = r.get("role");
                    let raw: String = r.get("content");
                    let (content, keywords, tracks) = decode_message_content(&role, raw);
                    AiChatMessage {
                        id: r.get("id"),
                        conversation_id: r.get("conversation_id"),
                        role,
                        content,
                        keywords,
                        tracks,
                        created_at: parse_rfc3339_utc(r.get("created_at")),
                    }
                })
                .collect())
        }
        Database::Postgres(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT id, conversation_id, role, content, created_at
                FROM ai_messages
                WHERE conversation_id = $1
                ORDER BY created_at ASC, id ASC
                LIMIT $2
                "#,
            )
            .bind(conversation_id)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    let role: String = r.get("role");
                    let raw: String = r.get("content");
                    let (content, keywords, tracks) = decode_message_content(&role, raw);
                    AiChatMessage {
                        id: r.get("id"),
                        conversation_id: r.get("conversation_id"),
                        role,
                        content,
                        keywords,
                        tracks,
                        created_at: r.get("created_at"),
                    }
                })
                .collect())
        }
    }
}

/// 拉取用户近期在 AI 推荐中探讨过的对话标题与已召回曲目歌手，用于打通 AI 兴趣与首页推荐画像
/// 返回：(近期对话主题词列表, 近期 AI 推荐过的歌手名列表)
pub async fn list_recent_ai_taste_signals(
    db: &Database,
    user_id: &str,
    msg_limit: i64,
) -> AppResult<(Vec<String>, Vec<String>)> {
    let rows: Vec<(String, String)> = match db {
        Database::Sqlite(pool) => sqlx::query(
            r#"
            SELECT c.title, m.content
            FROM ai_messages m
            INNER JOIN ai_conversations c ON m.conversation_id = c.id
            WHERE c.user_id = ?1 AND m.role = 'assistant'
            ORDER BY m.created_at DESC, m.id DESC
            LIMIT ?2
            "#,
        )
        .bind(user_id)
        .bind(msg_limit)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|r| (r.get("title"), r.get("content")))
        .collect(),
        Database::Postgres(pool) => sqlx::query(
            r#"
            SELECT c.title, m.content
            FROM ai_messages m
            INNER JOIN ai_conversations c ON m.conversation_id = c.id
            WHERE c.user_id = $1 AND m.role = 'assistant'
            ORDER BY m.created_at DESC, m.id DESC
            LIMIT $2
            "#,
        )
        .bind(user_id)
        .bind(msg_limit)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|r| (r.get("title"), r.get("content")))
        .collect(),
    };

    let mut topic_hints = Vec::new();
    let mut ai_artists = Vec::new();

    for (title, raw) in rows {
        if !title.trim().is_empty() {
            topic_hints.push(title);
        }
        let (_, keywords, tracks) = decode_message_content("assistant", raw);
        for kw in keywords {
            if !kw.trim().is_empty() {
                topic_hints.push(kw);
            }
        }
        for track in tracks {
            if !track.artists.trim().is_empty() {
                ai_artists.push(track.artists);
            }
        }
    }

    Ok((topic_hints, ai_artists))
}
