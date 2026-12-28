/**
 * =============================================================================
 * 听歌历史与 30 天听歌统计组件（HistoryView）
 * 职责：
 *   - 面向听歌用户呈现近 30 天累计播放、听过曲目与沉浸时长；
 *   - 展示最常循环单曲与常听歌手分布；
 *   - 展示最近播放记录，点击任意一条即可直接回播。
 * =============================================================================
 */

import { useEffect, useState } from 'react';
import { BarChart3, Clock3, Disc3, Flame, History, Play } from 'lucide-react';
import {
  api,
  type ListeningStats,
  type MusicSource,
  type PlayHistoryItem,
  type Track,
  type UserProfile,
} from '../lib/api';
import { formatMs } from '../lib/lrc';
import { ArtistLinks } from './ArtistLinks';
import { DownloadTrackButton } from './DownloadTrackButton';

interface HistoryViewProps {
  user: UserProfile | null;
  refreshTick: number;
  downloadingIds: Set<string>;
  downloadedIds: Set<string>;
  onPlayList: (tracks: Track[], index: number) => void;
  onOpenArtist: (name: string) => void;
  onDownloadTrack: (track: Track) => void;
  onOpenAuth: () => void;
}

function formatTotalMinutes(ms: number): string {
  const mins = Math.round(ms / 60000);
  if (mins < 60) return `${mins} 分钟`;
  const h = (mins / 60).toFixed(1);
  return `${h} 小时`;
}

function formatRelativeTime(iso: string): string {
  const diffSec = Math.max(0, Math.floor((Date.now() - new Date(iso).getTime()) / 1000));
  if (diffSec < 60) return '刚刚';
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)} 分钟前`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)} 小时前`;
  return `${Math.floor(diffSec / 86400)} 天前`;
}

export function HistoryView({
  user,
  refreshTick,
  downloadingIds,
  downloadedIds,
  onPlayList,
  onOpenArtist,
  onDownloadTrack,
  onOpenAuth,
}: HistoryViewProps) {
  const [stats, setStats] = useState<ListeningStats | null>(null);
  const [history, setHistory] = useState<PlayHistoryItem[]>([]);

  useEffect(() => {
    if (!user) {
      setStats(null);
      setHistory([]);
      return;
    }
    Promise.all([api.history.stats(30), api.history.list(30, 0)])
      .then(([sRes, hRes]) => {
        if (sRes.data) setStats(sRes.data);
        if (hRes.data) setHistory(hRes.data);
      })
      .catch(() => {
        /* 保持静默容错 */
      });
  }, [user, refreshTick]);

  if (!user) {
    return (
      <div className="empty-stage">
        <div className="empty-icon">
          <BarChart3 size={26} />
        </div>
        <div className="empty-title">记录你的每一次心动旋律</div>
        <div className="empty-desc">登录后自动统计你的最近播放、最常循环单曲与常听歌手。</div>
        <button className="btn-primary lg" onClick={onOpenAuth}>
          立即登录
        </button>
      </div>
    );
  }

  const playableTracks: Track[] = history.map((h) => ({
    id: h.track_id,
    source: (h.source as MusicSource) || 'netease',
    source_id: h.source_id,
    title: h.title,
    artists: h.artists,
    album: h.album,
    duration_ms: h.duration_ms,
    cover_url: h.cover_url,
    quality: 'high',
    quality_label: h.quality_label,
    ext: h.ext,
  }));

  const maxArtistCount = Math.max(1, ...(stats?.top_artists.map((a) => a.play_count) || [1]));

  return (
    <div className="insight-stack">
      <div className="view-heading-row">
        <div>
          <h1 className="page-title">最近播放与统计</h1>
          <div className="page-subtitle">近 30 天的收听足迹</div>
        </div>
      </div>

      {/* 1. 顶部三栏指标 */}
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">
            <Flame size={15} className="muted-icon" />
            累计播放
          </div>
          <div className="kpi-value mono">{stats?.total_plays ?? 0}</div>
          <div className="kpi-sub">近 30 天收听次数</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">
            <Disc3 size={15} className="muted-icon" />
            听过曲目
          </div>
          <div className="kpi-value mono">{stats?.unique_tracks ?? 0}</div>
          <div className="kpi-sub">不同歌曲总数</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">
            <Clock3 size={15} className="muted-icon" />
            收听时长
          </div>
          <div className="kpi-value mono">{formatTotalMinutes(stats?.total_played_ms ?? 0)}</div>
          <div className="kpi-sub">近 30 天累计</div>
        </div>
      </div>

      {/* 2. 常听单曲与歌手分布 */}
      {stats && (stats.top_tracks.length > 0 || stats.top_artists.length > 0) && (
        <div className="insight-grid">
          <div className="panel-card full">
            <div className="section-heading">最常循环</div>
            <div className="rank-list">
              {stats.top_tracks.map((t, idx) => (
                <div key={t.track_id} className="rank-row">
                  <span className={`mono rank-num ${idx === 0 ? 'top' : ''}`}>0{idx + 1}</span>
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div className="t-name">{t.title}</div>
                    <ArtistLinks artists={t.artists} onOpenArtist={onOpenArtist} />
                  </div>
                  <span className="mono rank-count">{t.play_count} 次</span>
                </div>
              ))}
            </div>
          </div>

          <div className="panel-card full">
            <div className="section-heading">常听歌手</div>
            <div className="artist-bars">
              {stats.top_artists.map((a) => (
                <div key={a.artist} className="artist-bar-item">
                  <div className="artist-bar-head">
                    <button
                      type="button"
                      className="artist-link artist-bar-name"
                      onClick={() => onOpenArtist(a.artist)}
                    >
                      {a.artist}
                    </button>
                    <span className="mono artist-bar-cnt">{a.play_count} 次</span>
                  </div>
                  <div className="bar-bg">
                    <div
                      className="bar-fill"
                      style={{ width: `${Math.round((a.play_count / maxArtistCount) * 100)}%` }}
                    />
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}

      {/* 3. 最近播放时间流 */}
      <div className="panel-card full">
        <div className="section-heading" style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
          <History size={17} className="muted-icon" />
          最近播放 <span className="mono muted-count">{history.length}</span>
        </div>
        {history.length === 0 ? (
          <div className="empty-desc" style={{ padding: '16px 0' }}>
            暂无播放记录，去发现页听几首歌就会出现在这里。
          </div>
        ) : (
          <div className="track-list">
            {history.map((h, i) => (
              <div key={h.id} className="track-card" onClick={() => onPlayList(playableTracks, i)}>
                <div className="track-idx">
                  <Play size={13} />
                </div>
                <div className="track-title-cell">
                  <div className="cover-wrap">
                    {h.cover_url ? <img src={h.cover_url} alt="" /> : <Disc3 size={20} className="muted-icon" />}
                  </div>
                  <div style={{ minWidth: 0 }}>
                    <div className="t-name">{h.title}</div>
                    <div className="t-sub-row">
                      <span className="q-tag">听了 {formatMs(h.played_ms)}</span>
                      <ArtistLinks artists={h.artists} onOpenArtist={onOpenArtist} />
                    </div>
                  </div>
                </div>
                <div className="t-album">{h.album || '—'}</div>
                <div className="action-cell" onClick={(e) => e.stopPropagation()}>
                  <DownloadTrackButton
                    track={playableTracks[i]}
                    downloading={downloadingIds.has(h.track_id)}
                    downloaded={downloadedIds.has(h.track_id)}
                    onDownload={onDownloadTrack}
                  />
                </div>
                <div className="mono track-time">{formatRelativeTime(h.played_at)}</div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
