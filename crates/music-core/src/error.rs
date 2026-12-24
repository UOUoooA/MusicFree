use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("网络请求失败: {0}")]
    Http(#[from] reqwest::Error),

    #[error("响应解析失败: {0}")]
    Parse(String),

    #[error("未找到可用的播放直链: {0}")]
    StreamNotFound(String),

    #[error("不支持的音乐源: {0}")]
    UnsupportedSource(String),
}
