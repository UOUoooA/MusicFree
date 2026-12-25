/**
 * =============================================================================
 * MusicFree 前端统一 API 客户端层（含企业级双 Token 单飞无感刷新拦截器）
 * 核心设计亮点：
 *   1. 所有网络请求收敛在此文件，自动附带 `Authorization: Bearer <access_token>`；
 *   2. 遇到 40101（短期 JWT 过期）时，使用 Single-Flight（单飞并发锁）静默调用
 *      `/api/v1/auth/refresh` 轮换新双 Token，并自动重试刚才失败的原请求，用户完全无感知；
 *   3. 遇到业务错误（如 40901 重复注册、42901 限流倒计时）统一抛出带 `code` 与 `message` 的 ApiError；
 *   4. 支持在「后端控制台」随时切换本地节点与云端服务器域名。
 * =============================================================================
 */

/** 支持的四大音乐源标识 */
export type MusicSource = 'netease' | 'qq' | 'kuwo' | 'migu';

/** 统一曲目数据结构 */
export interface Track {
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

/** 单音源本次搜索统计 */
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

/** 发现页首排：竖版高清氛围主题卡 */
export interface DiscoverHeroCard {
  id: string;
  badge: string;
  title: string;
  subtitle: string;
  query: string;
  cover_url?: string | null;
  accent: string;
  tracks: Track[];
}

/** 发现页第二排：1:1 高清唱片墙条目 */
export interface DiscoverAlbumShelf {
  id: string;
  title: string;
  subtitle: string;
  tag: string;
  query: string;
  cover_url?: string | null;
  tracks: Track[];
}

/** 发现页三层画廊全量返回 */
export interface DiscoverPayload {
  batch: number;
  hero_cards: DiscoverHeroCard[];
  shelves: DiscoverAlbumShelf[];
  quick_picks: Track[];
}

/** 收藏或歌单内曲目记录 */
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

/** 安全用户信息 DTO */
export interface UserProfile {
  id: string;
  username: string;
  email: string;
  nickname: string;
  avatar_url?: string | null;
  role: string;
  created_at: string;
}

/** 双 Token 凭据 */
export interface AuthTokens {
  access_token: StringOrEmpty;
  refresh_token: StringOrEmpty;
  token_type: string;
  expires_in_secs: number;
}

type StringOrEmpty = string;

/** 注册 / 登录统一响应 */
export interface AuthResponse {
  user: UserProfile;
  tokens: AuthTokens;
}

/** 歌单概览 */
export interface PlaylistSummary {
  id: string;
  user_id: string;
  name: string;
  description: string;
  cover_url?: string | null;
  is_favorite: boolean;
  is_public: boolean;
  track_count: number;
  created_at: string;
}

/** 播放历史流水项 */
export interface PlayHistoryItem {
  id: number;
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
  played_ms: number;
  played_at: string;
}

/** Top 曲目与 Top 歌手统计 */
export interface TopTrackStat {
  track_id: string;
  title: string;
  artists: string;
  cover_url?: string | null;
  play_count: number;
  total_played_ms: number;
}

export interface TopArtistStat {
  artist: string;
  play_count: number;
}

/** 近 N 天听歌统计总览 */
export interface ListeningStats {
  window_days: number;
  total_plays: number;
  unique_tracks: number;
  total_played_ms: number;
  top_tracks: TopTrackStat[];
  top_artists: TopArtistStat[];
}

/** 后端健康检查遥测数据 */
export interface HealthStatus {
  service: string;
  version: string;
  db_driver: string;
  cache_backend: string;
  uptime_secs: number;
}

/** 统一 REST 响应信封 */
export interface ApiEnvelope<T> {
  code: number;
  message: string;
  data: T | null;
  request_id?: string | null;
  latency_ms: number;
  cache_hit: boolean;
}

/** AI 语义推荐返回 */
export interface AiRecommendData {
  mode: string;
  summary: string;
  keywords: string[];
}

/** 携带后端业务错误码的统一异常类，方便组件精准提示用户 */
export class ApiError extends Error {
  public readonly code: number;
  public readonly httpStatus: number;

  constructor(code: number, message: string, httpStatus: number) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.httpStatus = httpStatus;
  }
}

const SERVER_URL_KEY = 'musicfree.server.url';
const ACCESS_TOKEN_KEY = 'musicfree.auth.access_token';
const REFRESH_TOKEN_KEY = 'musicfree.auth.refresh_token';

/** 当 Refresh Token 也失效时触发回调，通知 App 清空登录态 */
let onAuthExpiredListener: (() => void) | null = null;

export function setOnAuthExpired(listener: (() => void) | null): void {
  onAuthExpiredListener = listener;
}

export function getServerBaseUrl(): string {
  return localStorage.getItem(SERVER_URL_KEY) || 'http://127.0.0.1:3080';
}

export function setServerBaseUrl(url: string): void {
  const clean = url.trim().replace(/\/+$/, '');
  localStorage.setItem(SERVER_URL_KEY, clean || 'http://127.0.0.1:3080');
}

export function getAccessToken(): string | null {
  return localStorage.getItem(ACCESS_TOKEN_KEY);
}

export function getRefreshToken(): string | null {
  return localStorage.getItem(REFRESH_TOKEN_KEY);
}

export function saveAuthTokens(tokens: AuthTokens): void {
  localStorage.setItem(ACCESS_TOKEN_KEY, tokens.access_token);
  localStorage.setItem(REFRESH_TOKEN_KEY, tokens.refresh_token);
}

export function clearAuthTokens(): void {
  localStorage.removeItem(ACCESS_TOKEN_KEY);
  localStorage.removeItem(REFRESH_TOKEN_KEY);
}

/**
 * 单飞锁（Single-Flight）：
 * 若页面并发发起 3 个请求同时遇到 40101，只发 1 次 `/auth/refresh` 轮换请求，
 * 其他 2 个请求复用同一个 Promise，避免 Refresh Token 轮换竞态失败！
 */
let refreshingPromise: Promise<boolean> | null = null;

async function trySilentRefresh(): Promise<boolean> {
  if (refreshingPromise) {
    return refreshingPromise;
  }
  const rt = getRefreshToken();
  if (!rt) {
    return false;
  }

  refreshingPromise = (async () => {
    try {
      const base = getServerBaseUrl();
      const res = await fetch(`${base}/api/v1/auth/refresh`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ refresh_token: rt, device_name: 'MusicFree Studio Desktop' }),
      });
      const json = (await res.json()) as ApiEnvelope<AuthTokens>;
      if (res.ok && json.code === 0 && json.data) {
        saveAuthTokens(json.data);
        return true;
      }
      clearAuthTokens();
      onAuthExpiredListener?.();
      return false;
    } catch {
      return false;
    } finally {
      refreshingPromise = null;
    }
  })();

  return refreshingPromise;
}

/** 通用 JSON 请求封装：自动注入 Bearer Token、处理 40101 无感续期重试与统一错误抛出 */
async function request<T>(
  path: string,
  init?: RequestInit,
  allowRetry = true,
): Promise<ApiEnvelope<T>> {
  const base = getServerBaseUrl();
  const token = getAccessToken();
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    ...((init?.headers as Record<string, string>) || {}),
  };
  if (token && !headers.Authorization) {
    headers.Authorization = `Bearer ${token}`;
  }

  const res = await fetch(`${base}${path}`, {
    ...init,
    headers,
  });

  let payload: ApiEnvelope<T>;
  try {
    payload = (await res.json()) as ApiEnvelope<T>;
  } catch {
    throw new ApiError(res.status, `网络响应异常 (HTTP ${res.status})`, res.status);
  }

  // 若短期 JWT 过期（40101）且允许重试，自动静默换新 Token 并重放本次请求
  if (res.status === 401 && payload.code === 40101 && allowRetry && !path.startsWith('/api/v1/auth/')) {
    const refreshed = await trySilentRefresh();
    if (refreshed) {
      return request<T>(path, init, false);
    }
  }

  if (!res.ok || payload.code !== 0) {
    throw new ApiError(payload.code || res.status, payload.message || `HTTP ${res.status}`, res.status);
  }

  return payload;
}

/** 将 Track 转为后端通用的曲目快照提交体 */
function toTrackPayload(track: Track) {
  return {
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
  };
}

/** 全站业务 API 集合 */
export const api = {
  /** 后端健康检查与数据库/缓存驱动遥测 */
  health: () => request<HealthStatus>('/api/v1/health'),

  /** 获取发现页三层真实高清唱片画廊（batch 支持 0/1/2 换一批轮换） */
  discover: (batch = 0) => request<DiscoverPayload>(`/api/v1/music/discover?batch=${batch}`),

  /** 四源异步并发搜索 */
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

  /** 后端音频流代理地址（透传 Range 与 Referer） */
  playUrl: (source: string, id: string) =>
    `${getServerBaseUrl()}/api/v1/music/play/${encodeURIComponent(source)}/${encodeURIComponent(id)}`,

  /** 收藏接口（已登录走个人「我喜欢」歌单，游客平滑降级本地表） */
  listFavorites: () => request<FavoriteRecord[]>('/api/v1/favorites'),

  addFavorite: (track: Track) =>
    request<FavoriteRecord>('/api/v1/favorites', {
      method: 'POST',
      body: JSON.stringify(toTrackPayload(track)),
    }),

  removeFavorite: (trackId: string) =>
    request<boolean>(`/api/v1/favorites/${encodeURIComponent(trackId)}`, {
      method: 'DELETE',
    }),

  /** AI 语义策展推荐（含每日额度限流） */
  aiRecommend: (prompt: string) =>
    request<AiRecommendData>('/api/v1/ai/recommend', {
      method: 'POST',
      body: JSON.stringify({ prompt }),
    }),

  /** 账号注册、登录、资料查询与安全登出 */
  auth: {
    register: async (params: { username: string; email: string; password: string; nickname?: string }) => {
      const res = await request<AuthResponse>('/api/v1/auth/register', {
        method: 'POST',
        body: JSON.stringify({ ...params, device_name: 'MusicFree Studio Desktop' }),
      });
      if (res.data) saveAuthTokens(res.data.tokens);
      return res;
    },

    login: async (params: { account: string; password: string }) => {
      const res = await request<AuthResponse>('/api/v1/auth/login', {
        method: 'POST',
        body: JSON.stringify({ ...params, device_name: 'MusicFree Studio Desktop' }),
      });
      if (res.data) saveAuthTokens(res.data.tokens);
      return res;
    },

    me: () => request<UserProfile>('/api/v1/auth/me'),

    logout: async (allDevices = false) => {
      const rt = getRefreshToken();
      try {
        await request<boolean>(
          '/api/v1/auth/logout',
          {
            method: 'POST',
            body: JSON.stringify({ refresh_token: rt, all_devices: allDevices }),
          },
          false,
        );
      } finally {
        clearAuthTokens();
      }
    },
  },

  /** 个人歌单 CRUD（需登录态） */
  playlists: {
    list: () => request<PlaylistSummary[]>('/api/v1/playlists'),

    create: (params: { name: string; description?: string; is_public?: boolean }) =>
      request<PlaylistSummary>('/api/v1/playlists', {
        method: 'POST',
        body: JSON.stringify(params),
      }),

    remove: (playlistId: string) =>
      request<boolean>(`/api/v1/playlists/${encodeURIComponent(playlistId)}`, {
        method: 'DELETE',
      }),

    tracks: (playlistId: string) =>
      request<FavoriteRecord[]>(`/api/v1/playlists/${encodeURIComponent(playlistId)}/tracks`),

    addTrack: (playlistId: string, track: Track) =>
      request<FavoriteRecord>(`/api/v1/playlists/${encodeURIComponent(playlistId)}/tracks`, {
        method: 'POST',
        body: JSON.stringify(toTrackPayload(track)),
      }),

    removeTrack: (playlistId: string, trackId: string) =>
      request<boolean>(
        `/api/v1/playlists/${encodeURIComponent(playlistId)}/tracks/${encodeURIComponent(trackId)}`,
        { method: 'DELETE' },
      ),
  },

  /** 播放历史流水上报与近 N 天听歌洞察（需登录态） */
  history: {
    record: (track: Track, playedMs: number) =>
      request<PlayHistoryItem>('/api/v1/history', {
        method: 'POST',
        body: JSON.stringify({ ...toTrackPayload(track), played_ms: Math.round(playedMs) }),
      }),

    list: (limit = 30, offset = 0) =>
      request<PlayHistoryItem[]>(`/api/v1/history?limit=${limit}&offset=${offset}`),

    stats: (days = 30) => request<ListeningStats>(`/api/v1/history/stats?days=${days}`),
  },
};
