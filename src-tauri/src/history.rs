// ============================================================
// history.rs —— 多会话对话历史本地持久化
//
// 保存路径：%LOCALAPPDATA%\local-ai-helper\chat_history.json
// 上限：最多保留最近 30 个会话，每个会话最多 80 条消息，避免文件无限膨胀。
// ============================================================

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

const MAX_THREADS: usize = 30;
const MAX_MSGS_PER_THREAD: usize = 80;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMsg {
    pub who: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatThread {
    pub id: String,
    pub title: String,
    pub updated_at: u64,
    #[serde(default)]
    pub messages: Vec<StoredMsg>,
}

fn history_path() -> PathBuf {
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        if !base.trim().is_empty() {
            return PathBuf::from(base)
                .join("local-ai-helper")
                .join("chat_history.json");
        }
    }
    PathBuf::from("chat_history.json")
}

pub fn normalize_threads(mut threads: Vec<ChatThread>) -> Vec<ChatThread> {
    threads.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    threads.truncate(MAX_THREADS);
    for t in &mut threads {
        if t.messages.len() > MAX_MSGS_PER_THREAD {
            let drop_n = t.messages.len() - MAX_MSGS_PER_THREAD;
            t.messages.drain(0..drop_n);
        }
    }
    threads
}

pub fn load_from(path: &std::path::Path) -> Vec<ChatThread> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let parsed = serde_json::from_str::<Vec<ChatThread>>(&raw).unwrap_or_default();
    normalize_threads(parsed)
}

pub fn save_to(path: &std::path::Path, threads: Vec<ChatThread>) -> Result<(), String> {
    let cleaned = normalize_threads(threads);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建历史目录失败：{e}"))?;
    }
    let body = serde_json::to_string_pretty(&cleaned).map_err(|e| format!("序列化历史失败：{e}"))?;
    fs::write(path, body).map_err(|e| format!("保存对话历史失败：{e}"))
}

pub fn load() -> Vec<ChatThread> {
    load_from(&history_path())
}

pub fn save(threads: Vec<ChatThread>) -> Result<(), String> {
    save_to(&history_path(), threads)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_sorts_and_caps_threads_and_messages() {
        let mut threads = Vec::new();
        for i in 0..35 {
            let mut msgs = Vec::new();
            for m in 0..90 {
                msgs.push(StoredMsg {
                    who: "user".into(),
                    text: format!("m{m}"),
                    thinking: None,
                    meta: None,
                    agent_session: None,
                });
            }
            threads.push(ChatThread {
                id: format!("t{i}"),
                title: format!("会话{i}"),
                updated_at: i as u64,
                messages: msgs,
            });
        }
        let out = normalize_threads(threads);
        assert_eq!(out.len(), MAX_THREADS);
        assert_eq!(out[0].id, "t34");
        assert_eq!(out[0].messages.len(), MAX_MSGS_PER_THREAD);
        assert_eq!(out[0].messages[0].text, "m10");
    }

    #[test]
    fn 临时目录隔离读写与清理不碰真实配置() {
        let dir = std::env::temp_dir().join(format!("local_ai_helper_history_iso_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("chat_history.json");

        // 空文件降级
        assert!(load_from(&file).is_empty());

        // 正常写入与回读
        let sample = vec![ChatThread {
            id: "iso-1".into(),
            title: "隔离测试".into(),
            updated_at: 1700000000,
            messages: vec![StoredMsg {
                who: "user".into(),
                text: "测试不碰本机配置".into(),
                thinking: None,
                meta: Some("ok".into()),
                agent_session: None,
            }],
        }];
        save_to(&file, sample).unwrap();
        let loaded = load_from(&file);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "iso-1");

        // 损坏 JSON 降级不崩
        fs::write(&file, "{broken json").unwrap();
        assert!(load_from(&file).is_empty());

        let _ = fs::remove_dir_all(&dir);
        assert!(!dir.exists());
    }
}
