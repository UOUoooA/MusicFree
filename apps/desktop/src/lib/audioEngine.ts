/**
 * =============================================================================
 * 桌面端本地音频热缓存、下一首静默预加载与无损歌曲下载管理桥接层（audioEngine.ts）
 * 职责：
 *   1. 在 Tauri 桌面端自动把 `<audio>` 播放地址路由到本机 `127.0.0.1` 代理：
 *      - 已下载歌曲直接走 `/local-download` 零流量离线秒播（支持任意拖动进度）；
 *      - 在线曲目走 `/audio` 热缓存代理（首播边播边缓、二播与单曲循环 0 字节云端流量）；
 *   2. 提供静默预加载下一首曲目接口，提前拉入本地 SSD 缓存实现 0ms 无缝切歌；
 *   3. 提供实时进度与网速推送（`track-download-progress`）、已下载曲库查询、定位文件、删除本地文件；
 *   4. 在纯 Web 浏览器预览模式下优雅降级为直连播放与浏览器下载，零报错兼容。
 * =============================================================================
 */

import { api, type Track } from './api';

export interface AudioCacheStats {
  file_count: number;
  total_bytes: number;
  cache_dir: string;
  downloads_dir: string;
}

export interface DownloadTrackResult {
  saved_path: string;
  filename: string;
  size_bytes: number;
  from_cache: boolean;
  ext: string;
}

/** Tauri 原生下载线程实时推送给前端的单曲进度事件 */
export interface TrackDownloadProgress {
  track_id: string;
  downloaded: number;
  total: number;
  percent: number;
  speed_bps: number;
}

/** 持久化保存在本机索引中的已下载歌曲档案 */
export interface DownloadedTrackRecord {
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
  filename: string;
  saved_path: string;
  size_bytes: number;
  downloaded_at_ms: number;
}

const isTauriRuntime = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** 已就绪的本机回环音频缓存代理端口（0 表示尚未就绪或处于 Web 预览模式） */
let localAudioProxyPort = 0;

/** 轮询等待本机音频热缓存代理就绪（通常 5ms 内即完成绑定） */
export async function initLocalAudioProxy(): Promise<number> {
  if (!isTauriRuntime()) return 0;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    for (let attempt = 0; attempt < 12; attempt++) {
      const port = await invoke<number>('get_local_audio_proxy_port');
      if (port && port > 0) {
        localAudioProxyPort = port;
        return port;
      }
      await new Promise((r) => window.setTimeout(r, 80));
    }
  } catch {
    /* 降级直连云端 */
  }
  return 0;
}

/** 构造已下载本地歌曲的 0 流量直播地址 */
export function resolveLocalDownloadedAudioUrl(filename: string): string | null {
  if (localAudioProxyPort <= 0 || !filename) return null;
  const params = new URLSearchParams({ file: filename });
  return `http://127.0.0.1:${localAudioProxyPort}/local-download?${params.toString()}`;
}

/**
 * 解析当前曲目的最佳可播地址：
 *   1. 若曲目已下载到本机音乐目录且本地代理就绪，优先直读本地文件（100% 离线 0 流量）；
 *   2. 否则桌面端走本机 `127.0.0.1` 音频热缓存代理（命中磁盘 0 流量，未命中边播边缓）；
 *   3. Web 预览或代理未就绪时平滑回退到云端直连地址。
 */
export function resolvePlayableAudioUrl(track: Track, localDownloadedFilename?: string): string {
  if (localDownloadedFilename) {
    const localUrl = resolveLocalDownloadedAudioUrl(localDownloadedFilename);
    if (localUrl) return localUrl;
  }
  const cloudUrl = api.playUrl(track.source, track.source_id);
  if (localAudioProxyPort > 0) {
    const params = new URLSearchParams({
      url: cloudUrl,
      id: track.id,
      ext: track.ext || 'mp3',
    });
    return `http://127.0.0.1:${localAudioProxyPort}/audio?${params.toString()}`;
  }
  return cloudUrl;
}

/** 后台静默预加载指定曲目到本地热缓存（供下一首零等待切歌） */
export async function preloadTrackToLocalCache(track: Track): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    const cloudUrl = api.playUrl(track.source, track.source_id);
    await invoke<string>('preload_audio_track', {
      url: cloudUrl,
      trackId: track.id,
      ext: track.ext || 'mp3',
    });
  } catch {
    /* 静默预加载失败绝不打断听歌体验 */
  }
}

/** 一键下载歌曲到本机「我的音乐\MusicFree」目录（实时触发进度事件，命中热缓存 2ms 秒拷） */
export async function downloadTrackToLocal(track: Track): Promise<DownloadTrackResult> {
  const cloudUrl = api.playUrl(track.source, track.source_id);
  if (!isTauriRuntime()) {
    const ext = track.ext || 'mp3';
    const a = document.createElement('a');
    a.href = cloudUrl;
    a.download = `${track.artists} - ${track.title}.${ext}`;
    a.target = '_blank';
    a.rel = 'noopener noreferrer';
    document.body.appendChild(a);
    a.click();
    a.remove();
    return {
      saved_path: '',
      filename: a.download,
      size_bytes: 0,
      from_cache: false,
      ext,
    };
  }

  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<DownloadTrackResult>('download_track_to_disk', {
    input: {
      url: cloudUrl,
      track_id: track.id,
      source: track.source,
      source_id: track.source_id,
      title: track.title,
      artists: track.artists,
      album: track.album || '',
      duration_ms: track.duration_ms || 0,
      cover_url: track.cover_url ?? null,
      quality_label: track.quality_label || '',
      ext: track.ext || 'mp3',
    },
  });
}

/** 订阅 Tauri 原生歌曲下载实时进度事件，返回卸载清理函数 */
export async function listenTrackDownloadProgress(
  onProgress: (payload: TrackDownloadProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  try {
    const { listen } = await import('@tauri-apps/api/event');
    const unlisten = await listen<TrackDownloadProgress>('track-download-progress', (ev) => {
      if (ev.payload) onProgress(ev.payload);
    });
    return unlisten;
  } catch {
    return () => {};
  }
}

/** 读取本机所有已下载歌曲档案（自动校验文件仍在磁盘并兼容扫描目录存量音频） */
export async function listDownloadedTracks(): Promise<DownloadedTrackRecord[]> {
  if (!isTauriRuntime()) return [];
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    return await invoke<DownloadedTrackRecord[]>('list_downloaded_tracks');
  } catch {
    return [];
  }
}

/** 删除单首本地已下载歌曲并移除本地索引 */
export async function deleteDownloadedTrack(savedPath: string, trackId?: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('delete_downloaded_track', {
    savedPath,
    trackId: trackId ?? null,
  });
}

/** 在系统资源管理器中打开并高亮选中已下载的歌曲文件 */
export async function revealDownloadedFile(savedPath: string): Promise<void> {
  if (!isTauriRuntime()) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke<void>('reveal_downloaded_file', { savedPath });
}

/** 读取本地音频热缓存统计 */
export async function getAudioCacheStats(): Promise<AudioCacheStats | null> {
  if (!isTauriRuntime()) return null;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    return await invoke<AudioCacheStats>('get_audio_cache_stats');
  } catch {
    return null;
  }
}

/** 清空本地音频热缓存（保留已主动下载到音乐目录的歌曲） */
export async function clearAudioCache(): Promise<number> {
  if (!isTauriRuntime()) return 0;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<number>('clear_audio_cache');
}

/** 在系统资源管理器中打开本机歌曲下载目录 */
export async function openDownloadsFolder(): Promise<string> {
  if (!isTauriRuntime()) return '';
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string>('open_downloads_folder');
}

/** 将字节每秒速率格式化为易读网速（如 4.6 MB/s 或 680 KB/s） */
export function formatTransferSpeed(bps: number): string {
  if (!bps || bps <= 0) return '连接中…';
  if (bps < 1024) return `${bps} B/s`;
  if (bps < 1024 * 1024) return `${(bps / 1024).toFixed(0)} KB/s`;
  return `${(bps / (1024 * 1024)).toFixed(1)} MB/s`;
}
