/**
 * =============================================================================
 * 听歌历史与 30 天个人洞察看板组件（HistoryView）
 * 职责：
 *   - 展示近 30 天累计播放次数、去重曲目数、累计收听时长 KPI 卡片；
 *   - 可视化展示最常循环单曲前五与偏爱歌手分布；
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

interface HistoryViewProps {
  user: UserProfile | null;
  refreshTick: number;
  onPlayList: (tracks: Track[], index: number) => void;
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

export function HistoryView({ user, refreshTick, onPlayList, onOpenAuth }: HistoryViewProps) {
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
        <div className="empty-title">个人听歌档案与 30 天洞察</div>
        <div className="empty-desc">
          登录后每次收听超过 5 秒都会自动记入个人档案，实时统计你最爱的单曲、常听歌手与累计沉浸时长。
        </div>
        <button className="btn-primary lg" onClick={onOpenAuth}>
          登录开启记录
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
          <h1 className="page-title">听歌洞察</h1>
          <div className="page-subtitle">近 30 天的真实收听统计与最近播放足迹</div>
        </div>
      </div>

      {/* 1. 顶部核心指标卡片 */}
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">
            <Flame size={15} className="accent-icon" />
            累计播放次数
          </div>
          <div className="kpi-value mono">{stats?.total_plays ?? 0}</div>
          <div className="kpi-sub">近 30 天有效收听记录</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">
            <Disc3 size={15} className="accent-icon" />
            听过的曲目数
          </div>
          <div className="kpi-value mono">{stats?.unique_tracks ?? 0}</div>
          <div className="kpi-sub">去重后的独立歌曲数</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">
            <Clock3 size={15} className="accent-icon" />
            累计沉浸时长
          </div>
          <div className="kpi-value mono">{formatTotalMinutes(stats?.total_played_ms ?? 0)}</div>
          <div className="kpi-sub">按实际收听时间累计</div>
        </div>
      </div>

      {/* 2. 最常循环单曲 & 偏爱歌手分布 */}
      {stats && (stats.top_tracks.length > 0 || stats.top_artists.length > 0) && (
        <div className="insight-grid">
          <div className="panel-card full">
            <div className="section-heading">最常循环单曲</div>
            <div className="rank-list">
              {stats.top_tracks.map((t, idx) => (
                <div key={t.track_id} className="rank-row">
                  <span className={`mono rank-num ${idx === 0 ? 'top' : ''}`}>0{idx + 1}</span>
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div className="t-name">{t.title}</div>
                    <div className="t-sub">{t.artists}</div>
                  </div>
                  <span className="mono rank-count">{t.play_count} 次</span>
                </div>
              ))}
            </div>
          </div>

          <div className="panel-card full">
            <div className="section-heading">常听歌手分布</div>
            <div className="artist-bars">
              {stats.top_artists.map((a) => (
                <div key={a.artist} className="artist-bar-item">
                  <div className="artist-bar-head">
                    <span className="artist-bar-name">{a.artist}</span>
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
          <History size={17} className="accent-icon" />
          最近播放记录 <span className="mono muted-count">{history.length}</span>
        </div>
        {history.length === 0 ? (
          <div className="empty-desc" style={{ padding: '18px 0' }}>
            播放任意歌曲超过 5 秒或切歌时，系统会自动记录你的听歌足迹。
          </div>
        ) : (
          <div className="track-list">
            {history.map((h, i) => (
              <div key={h.id} className="track-card" onClick={() => onPlayList(playableTracks, i)}>
                <div className="track-idx">
                  <Play size={13} />
                </div>
                <div className="cover-wrap">
                  {h.cover_url ? <img src={h.cover_url} alt="" /> : <Disc3 size={20} className="muted-icon" />}
                </div>
                <div style={{ minWidth: 0 }}>
                  <div className="t-name">{h.title}</div>
                  <div className="t-sub">{h.artists}</div>
                </div>
                <div className="t-album">{h.album || '—'}</div>
                <div>
                  <span className="q-pill q-high">听了 {formatMs(h.played_ms)}</span>
                </div>
                <div className="src-tag">{h.source.toUpperCase()}</div>
                <div className="mono track-time" style={{ gridColumn: 'span 2', textAlign: 'right' }}>
                  {formatRelativeTime(h.played_at)}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
