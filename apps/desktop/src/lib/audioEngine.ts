/**
 * =============================================================================
 * 桌面端本地音频热缓存、下一首静默预加载与无损歌曲下载桥接层（audioEngine.ts）
 * 职责：
 *   1. 在 Tauri 桌面端自动把 `<audio>` 播放地址路由到本机 `127.0.0.1` 热缓存代理，
 *      实现「首播边播边缓、二播与单曲循环 0 字节云端流量、Range 任意拖动」；
 *   2. 提供静默预加载下一首曲目接口，提前拉入本地 SSD 缓存实现 0ms 无缝切歌；
 *   3. 提供一键下载到本机「我的音乐\MusicFree」目录、打开下载目录与缓存容量管理；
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

/**
 * 解析当前曲目的最佳可播地址：
 *   - 桌面端代理就绪时走本机 `127.0.0.1` 缓存代理（命中磁盘 0 流量，未命中边播边缓）；
 *   - Web 预览或代理未就绪时平滑回退到云端直连地址。
 */
export function resolvePlayableAudioUrl(track: Track): string {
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

/** 一键下载歌曲到本机「我的音乐\MusicFree」目录（桌面端复用热缓存秒拷，Web 端回退浏览器下载） */
export async function downloadTrackToLocal(track: Track): Promise<DownloadTrackResult> {
  const cloudUrl = api.playUrl(track.source, track.source_id);
  if (!isTauriRuntime()) {
    const a = document.createElement('a');
    a.href = cloudUrl;
    a.download = `${track.artists} - ${track.title}.${track.ext || 'mp3'}`;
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
    };
  }

  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<DownloadTrackResult>('download_track_to_disk', {
    url: cloudUrl,
    trackId: track.id,
    title: track.title,
    artists: track.artists,
    ext: track.ext || 'mp3',
  });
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
