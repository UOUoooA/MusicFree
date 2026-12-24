export type MusicSource = 'netease' | 'qq' | 'kuwo' | 'migu';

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

export interface SourceSearchStat {
  source: MusicSource;
  count: number;
  latency_ms: number;
  error?: string | null;
}

export interface SearchResult {
  query: string;
  total: number;
  tracks: Track[];
  source_stats: SourceSearchStat[];
}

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

export interface HealthStatus {
  service: string;
  version: string;
  db_driver: string;
  cache_backend: string;
  uptime_secs: number;
}

export interface ApiEnvelope<T> {
  code: number;
  message: string;
  data: T | null;
  latency_ms: number;
  cache_hit: boolean;
}

export interface AiRecommendData {
  mode: string;
  summary: string;
  keywords: string[];
}

const STORAGE_KEY = 'musicfree.server.url';

export function getServerBaseUrl(): string {
  return localStorage.getItem(STORAGE_KEY) || 'http://127.0.0.1:3080';
}

export function setServerBaseUrl(url: string): void {
  const clean = url.trim().replace(/\/+$/, '');
  localStorage.setItem(STORAGE_KEY, clean || 'http://127.0.0.1:3080');
}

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

export const api = {
  health: () => request<HealthStatus>('/api/v1/health'),

  search: (q: string, sources: MusicSource[], signal?: AbortSignal) => {
    const params = new URLSearchParams({
      q,
      sources: sources.join(','),
      limit: '10',
    });
    return request<SearchResult>(`/api/v1/music/search?${params.toString()}`, { signal });
  },

  lyric: (source: string, id: string) =>
    request<{ track_id: string; lrc: string; tlyric?: string | null }>(
      `/api/v1/music/lyric/${encodeURIComponent(source)}/${encodeURIComponent(id)}`,
    ),

  playUrl: (source: string, id: string) =>
    `${getServerBaseUrl()}/api/v1/music/play/${encodeURIComponent(source)}/${encodeURIComponent(id)}`,

  listFavorites: () => request<FavoriteRecord[]>('/api/v1/favorites'),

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

  removeFavorite: (trackId: string) =>
    request<boolean>(`/api/v1/favorites/${encodeURIComponent(trackId)}`, {
      method: 'DELETE',
    }),

  aiRecommend: (prompt: string) =>
    request<AiRecommendData>('/api/v1/ai/recommend', {
      method: 'POST',
      body: JSON.stringify({ prompt }),
    }),
};
