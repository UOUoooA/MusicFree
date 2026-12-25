/**
 * =============================================================================
 * MusicFree 前端统一 API 客户端层
 * 架构原则：
 *   前端组件绝不硬编码请求地址或拼接底层细节，所有与 Rust 后端的通信全部收敛在此文件；
 *   通过 `getServerBaseUrl / setServerBaseUrl` 即可把整个桌面端从本地 `127.0.0.1:3080`
 *   无缝切换到未来你租好的云服务器域名。
 * =============================================================================
 */

/** 支持的四大音乐源标识（与后端 shared-types 中的 MusicSource 一一对应） */
export type MusicSource = 'netease' | 'qq' | 'kuwo' | 'migu';

/** 统一曲目数据结构 */
export interface Track {
  /** 全局唯一复合 ID，格式 "{source}:{source_id}" */
  id: string;
  source: MusicSource;
  source_id: string;
  title: string;
  artists: string;
  album: string;
  duration_ms: number;
  cover_url?: string | null;
  stream_url?: string | null;
  quality: 'master' | 'hi_res' | 'lossless' | 'high' | 'standard';
  quality_label: string;
  bitrate_kbps?: number | null;
  ext: string;
}

/** 单个音源本次搜索的统计指标（数量、毫秒耗时、错误信息） */
export interface SourceSearchStat {
  source: MusicSource;
  count: number;
  latency_ms: number;
  error?: string | null;
}

/** 搜索接口返回数据 */
export interface SearchResult {
  query: string;
  total: number;
  tracks: Track[];
  source_stats: SourceSearchStat[];
}

/** 持久化在后端数据库（SQLite / PostgreSQL）中的收藏记录 */
export interface FavoriteRecord {
  track_id: string;
  source: string;
  source_id: string;
  title: string;
  artists: string;
  album: string;
  duration_ms: number;
  cover_url?: string | null;
  quality_label: string;
  ext: string;
  created_at: string;
}

/** 后端健康检查遥测数据 */
export interface HealthStatus {
  service: string;
  version: string;
  db_driver: string;
  cache_backend: string;
  uptime_secs: number;
}

/** 统一 REST 响应信封：所有后端接口都返回该格式，附带耗时与缓存命中标记 */
export interface ApiEnvelope<T> {
  code: number;
  message: string;
  data: T | null;
  latency_ms: number;
  cache_hit: boolean;
}

/** AI 语义推荐返回数据 */
export interface AiRecommendData {
  mode: string;
  summary: string;
  keywords: string[];
}

const STORAGE_KEY = 'musicfree.server.url';

/** 读取当前生效的后端服务地址（默认指向本机 Rust Axum 服务） */
export function getServerBaseUrl(): string {
  return localStorage.getItem(STORAGE_KEY) || 'http://127.0.0.1:3080';
}

/** 保存自定义后端地址（用于切换到云服务器域名），自动去除末尾多余斜杠 */
export function setServerBaseUrl(url: string): void {
  const clean = url.trim().replace(/\/+$/, '');
  localStorage.setItem(STORAGE_KEY, clean || 'http://127.0.0.1:3080');
}

/** 通用 JSON 请求封装，统一附带 Content-Type 并检查 HTTP 状态码 */
async function request<T>(path: string, init?: RequestInit): Promise<ApiEnvelope<T>> {
  const base = getServerBaseUrl();
  const res = await fetch(`${base}${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers || {}),
    },
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status}`);
  }
  return (await res.json()) as ApiEnvelope<T>;
}

/** 业务 API 方法集合 */
export const api = {
  /** 获取后端健康状态、数据库类型、缓存引擎与运行时长 */
  health: () => request<HealthStatus>('/api/v1/health'),

  /** 多源异步并发搜索曲目（后端自动命中 Redis / Moka 缓存） */
  search: (q: string, sources: MusicSource[], signal?: AbortSignal) => {
    const params = new URLSearchParams({
      q,
      sources: sources.join(','),
      limit: '10',
    });
    return request<SearchResult>(`/api/v1/music/search?${params.toString()}`, { signal });
  },

  /** 拉取同步 LRC 歌词 */
  lyric: (source: string, id: string) =>
    request<{ track_id: string; lrc: string; tlyric?: string | null }>(
      `/api/v1/music/lyric/${encodeURIComponent(source)}/${encodeURIComponent(id)}`,
    ),

  /** 构造后端音频流代理地址（支持 Range 拖动进度与自动防盗链 Referer 透传） */
  playUrl: (source: string, id: string) =>
    `${getServerBaseUrl()}/api/v1/music/play/${encodeURIComponent(source)}/${encodeURIComponent(id)}`,

  /** 查询数据库中的全部收藏曲目 */
  listFavorites: () => request<FavoriteRecord[]>('/api/v1/favorites'),

  /** 收藏曲目到后端数据库 */
  addFavorite: (track: Track) =>
    request<FavoriteRecord>('/api/v1/favorites', {
      method: 'POST',
      body: JSON.stringify({
        track_id: track.id,
        source: track.source,
        source_id: track.source_id,
        title: track.title,
        artists: track.artists,
        album: track.album,
        duration_ms: track.duration_ms,
        cover_url: track.cover_url,
        quality_label: track.quality_label,
        ext: track.ext,
      }),
    }),

  /** 取消收藏 */
  removeFavorite: (trackId: string) =>
    request<boolean>(`/api/v1/favorites/${encodeURIComponent(trackId)}`, {
      method: 'DELETE',
    }),

  /** 调用后端 AI 语义点歌接口 */
  aiRecommend: (prompt: string) =>
    request<AiRecommendData>('/api/v1/ai/recommend', {
      method: 'POST',
      body: JSON.stringify({ prompt }),
    }),
};
