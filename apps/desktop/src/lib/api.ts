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

/** 发现页三层画廊全量返回（支持双区轮换与用户画像个性化推荐） */
export interface DiscoverPayload {
  batch: number;
  hero_batch?: number;
  total_batches?: number;
  personalized?: boolean;
  profile_hint?: string | null;
  hero_cards: DiscoverHeroCard[];
  shelves: DiscoverAlbumShelf[];
  quick_picks: Track[];
}

/** 真实歌手卡片（用于搜索页直达卡片） */
export interface ArtistCard {
  id: string;
  name: string;
  alias: string;
  avatar_url?: string | null;
  music_count: number;
  album_count: number;
}

/** 歌手发行专辑概览卡片 */
export interface AlbumSummary {
  id: string;
  name: string;
  artist_name: string;
  cover_url?: string | null;
  publish_year: string;
  publish_date: string;
  track_count: number;
  company: string;
}

/** 真实歌手主页全量数据 */
export interface ArtistDetail {
  id: string;
  name: string;
  alias: string;
  avatar_url?: string | null;
  cover_url?: string | null;
  brief_desc: string;
  music_count: number;
  album_count: number;
  hot_tracks: Track[];
  albums: AlbumSummary[];
}

/** 单张发行专辑完整详情（含整张专辑真实曲目） */
export interface AlbumDetail {
  id: string;
  name: string;
  artist_name: string;
  cover_url?: string | null;
  publish_date: string;
  description: string;
  tracks: Track[];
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

/** 云端发布的客户端版本元信息 */
export interface AppReleaseInfo {
  version: string;
  notes: string;
  filename: string;
  size_bytes: number;
  sha256: string;
  force_update: boolean;
  published_at: string;
  download_path: string;
}

/** 检查更新接口响应 */
export interface AppVersionPayload {
  has_release: boolean;
  latest?: AppReleaseInfo | null;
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

/** AI 语义推荐返回（旧一次性接口） */
export interface AiRecommendData {
  mode: string;
  summary: string;
  keywords: string[];
}

/** AI 音乐顾问历史会话概览 */
export interface AiConversationSummary {
  id: string;
  title: string;
  model: string;
  created_at: string;
  updated_at: string;
}

/** AI 多轮对话消息（assistant 消息携带当轮召回的真实高清曲目） */
export interface AiChatMessage {
  id: number;
  conversation_id: string;
  role: 'user' | 'assistant' | string;
  content: string;
  keywords: string[];
  tracks: Track[];
  created_at: string;
}

/** 透传给后端的 BYOK 模型连接参数（仅内存透传） */
export interface ClientLlmPayload {
  base_url: string;
  api_key: string;
  model: string;
}

/** 服务端默认模型状态 */
export interface AiServerStatus {
  server_configured: boolean;
  default_model?: string | null;
}

/** 模型连通性测试结果 */
export interface AiTestResult {
  ok: boolean;
  model: string;
  latency_ms: number;
  reply_preview: string;
}

/** SSE 流式对话回调钩子 */
export interface AiStreamCallbacks {
  onMeta?: (meta: { conversation_id: string | null; title: string; model?: string; personalized: boolean }) => void;
  onDelta?: (text: string) => void;
  onStatus?: (status: { phase: string; tool?: string; label?: string }) => void;
  onTracks?: (payload: { keywords: string[]; tracks: Track[] }) => void;
  onError?: (err: { message: string }) => void;
  onDone?: (payload: { conversation_id: string | null; message_id: number | null; model: string }) => void;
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

/** 默认云端线上服务地址（支持在构建期通过 VITE_DEFAULT_SERVER_URL 覆盖） */
export const DEFAULT_SERVER_URL =
  ((import.meta.env.VITE_DEFAULT_SERVER_URL as string | undefined) || 'http://47.108.146.92:3080')
    .trim()
    .replace(/\/+$/, '');

/** 仅限管理员覆盖节点时写入的专用存储键，普通用户默认恒定指向云端线上地址 */
const SERVER_OVERRIDE_KEY = 'musicfree.admin.server.override';
const ACCESS_TOKEN_KEY = 'musicfree.auth.access_token';
const REFRESH_TOKEN_KEY = 'musicfree.auth.refresh_token';

/** 当 Refresh Token 也失效时触发回调，通知 App 清空登录态 */
let onAuthExpiredListener: (() => void) | null = null;

export function setOnAuthExpired(listener: (() => void) | null): void {
  onAuthExpiredListener = listener;
}

export function getServerBaseUrl(): string {
  return localStorage.getItem(SERVER_OVERRIDE_KEY) || DEFAULT_SERVER_URL;
}

export function setServerBaseUrl(url: string): void {
  const clean = url.trim().replace(/\/+$/, '');
  if (!clean || clean === DEFAULT_SERVER_URL) {
    localStorage.removeItem(SERVER_OVERRIDE_KEY);
  } else {
    localStorage.setItem(SERVER_OVERRIDE_KEY, clean);
  }
}

export function resetServerBaseUrl(): void {
  localStorage.removeItem(SERVER_OVERRIDE_KEY);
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

  /** 自托管客户端版本检查、云端高速下载与管理员一键发版 */
  app: {
    version: () => request<AppVersionPayload>('/api/v1/app/version'),

    downloadUrl: (downloadPath: string) => {
      if (downloadPath.startsWith('http://') || downloadPath.startsWith('https://')) {
        return downloadPath;
      }
      return `${getServerBaseUrl()}${downloadPath.startsWith('/') ? '' : '/'}${downloadPath}`;
    },

    /** 管理员专属：流式上传新版本安装包到云端并立刻向全员推送更新 */
    uploadRelease: async (
      params: { version: string; notes: string; forceUpdate: boolean; file: File },
      allowRetry = true,
    ): Promise<ApiEnvelope<AppReleaseInfo>> => {
      const base = getServerBaseUrl();
      const token = getAccessToken();
      const qs = new URLSearchParams({
        version: params.version.trim(),
        filename: params.file.name,
        notes: params.notes.trim(),
        force_update: String(params.forceUpdate),
      });
      const headers: Record<string, string> = {
        'Content-Type': 'application/octet-stream',
      };
      if (token) headers.Authorization = `Bearer ${token}`;

      const res = await fetch(`${base}/api/v1/app/releases?${qs.toString()}`, {
        method: 'POST',
        headers,
        body: params.file,
      });

      let payload: ApiEnvelope<AppReleaseInfo>;
      try {
        payload = (await res.json()) as ApiEnvelope<AppReleaseInfo>;
      } catch {
        throw new ApiError(res.status, `上传响应异常 (HTTP ${res.status})`, res.status);
      }

      if (res.status === 401 && payload.code === 40101 && allowRetry) {
        const refreshed = await trySilentRefresh();
        if (refreshed) {
          return api.app.uploadRelease(params, false);
        }
      }

      if (!res.ok || payload.code !== 0) {
        throw new ApiError(payload.code || res.status, payload.message || `HTTP ${res.status}`, res.status);
      }
      return payload;
    },
  },

  /** 获取发现页三层真实高清唱片画廊（已登录自动融合用户画像，支持双区独立换一批） */
  discover: (batch = 0, heroBatch = 0) =>
    request<DiscoverPayload>(`/api/v1/music/discover?batch=${batch}&hero_batch=${heroBatch}`),

  /** 四源异步并发搜索 */
  search: (q: string, sources: MusicSource[], signal?: AbortSignal) => {
    const params = new URLSearchParams({
      q,
      sources: sources.join(','),
      limit: '10',
    });
    return request<SearchResult>(`/api/v1/music/search?${params.toString()}`, { signal });
  },

  /** 真实歌手与发行专辑接口（后端自带 1 小时二级缓存） */
  artists: {
    search: (q: string, limit = 5) =>
      request<ArtistCard[]>(
        `/api/v1/music/artists/search?q=${encodeURIComponent(q)}&limit=${limit}`,
      ),

    byId: (id: string) => request<ArtistDetail>(`/api/v1/music/artists/${encodeURIComponent(id)}`),

    byName: (name: string) =>
      request<ArtistDetail>(`/api/v1/music/artists/by-name?name=${encodeURIComponent(name)}`),

    album: (albumId: string) =>
      request<AlbumDetail>(`/api/v1/music/albums/${encodeURIComponent(albumId)}`),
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

  /** AI 语义策展推荐（旧一次性接口） */
  aiRecommend: (prompt: string) =>
    request<AiRecommendData>('/api/v1/ai/recommend', {
      method: 'POST',
      body: JSON.stringify({ prompt }),
    }),

  /** Phase 3：AI 多轮记忆与真 SSE 流式音乐顾问（支持 BYOK） */
  ai: {
    status: () => request<AiServerStatus>('/api/v1/ai/status'),

    testConnection: (cfg: ClientLlmPayload) =>
      request<AiTestResult>('/api/v1/ai/test', {
        method: 'POST',
        body: JSON.stringify(cfg),
      }),

    listConversations: () => request<AiConversationSummary[]>('/api/v1/ai/conversations'),

    getMessages: (conversationId: string) =>
      request<AiChatMessage[]>(`/api/v1/ai/conversations/${encodeURIComponent(conversationId)}/messages`),

    deleteConversation: (conversationId: string) =>
      request<boolean>(`/api/v1/ai/conversations/${encodeURIComponent(conversationId)}`, {
        method: 'DELETE',
      }),

    /**
     * 通过 fetch + ReadableStream 消费真实上游大模型 SSE 事件流
     * （支持 BYOK 透传、40101 自动静默续期、41201 未配置识别与中断取消）
     */
    chatStream: async (
      params: { prompt: string; conversation_id?: string | null; llm_config?: ClientLlmPayload | null },
      callbacks: AiStreamCallbacks,
      signal?: AbortSignal,
      allowRetry = true,
    ): Promise<void> => {
      const base = getServerBaseUrl();
      const token = getAccessToken();
      const headers: Record<string, string> = {
        'Content-Type': 'application/json',
        Accept: 'text/event-stream',
      };
      if (token) headers.Authorization = `Bearer ${token}`;

      const res = await fetch(`${base}/api/v1/ai/chat/stream`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          prompt: params.prompt,
          conversation_id: params.conversation_id || undefined,
          llm_config: params.llm_config || undefined,
        }),
        signal,
      });

      if (!res.ok) {
        let code = res.status;
        let message = `请求失败 (HTTP ${res.status})`;
        try {
          const errJson = (await res.json()) as ApiEnvelope<unknown>;
          code = errJson.code || res.status;
          message = errJson.message || message;
        } catch {
          /* 忽略非 JSON 错误体 */
        }
        // 遇到 40101 短期 JWT 过期自动单飞静默续期并重连流
        if (res.status === 401 && code === 40101 && allowRetry) {
          const refreshed = await trySilentRefresh();
          if (refreshed) {
            return api.ai.chatStream(params, callbacks, signal, false);
          }
        }
        throw new ApiError(code, message, res.status);
      }

      if (!res.body) {
        throw new ApiError(500, '流式响应体为空', 500);
      }

      const reader = res.body.getReader();
      const decoder = new TextDecoder('utf-8');
      let buffer = '';

      const dispatchBlock = (rawBlock: string) => {
        let eventName = 'message';
        const dataLines: string[] = [];
        for (const line of rawBlock.split(/\r?\n/)) {
          if (line.startsWith('event:')) {
            eventName = line.slice(6).trim();
          } else if (line.startsWith('data:')) {
            dataLines.push(line.slice(5).trim());
          }
        }
        const dataStr = dataLines.join('\n');
        if (!dataStr) return;

        try {
          const parsed = JSON.parse(dataStr);
          if (eventName === 'meta') callbacks.onMeta?.(parsed);
          else if (eventName === 'delta' && typeof parsed.text === 'string') callbacks.onDelta?.(parsed.text);
          else if (eventName === 'status') callbacks.onStatus?.(parsed);
          else if (eventName === 'tracks') callbacks.onTracks?.(parsed);
          else if (eventName === 'error') callbacks.onError?.(parsed);
          else if (eventName === 'done') callbacks.onDone?.(parsed);
        } catch {
          /* 忽略无法解析的心跳或残块 */
        }
      };

      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const blocks = buffer.split(/\r?\n\r?\n/);
        buffer = blocks.pop() ?? '';
        for (const block of blocks) {
          if (block.trim()) dispatchBlock(block);
        }
      }
      if (buffer.trim()) {
        dispatchBlock(buffer);
      }
    },
  },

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
