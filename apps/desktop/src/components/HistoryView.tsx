/**
 * =============================================================================
 * 听歌历史与 30 天声学洞察看板组件（HistoryView）
 * 职责：
 *   - 展示近 30 天总播放次数、去重曲目数、累计收听时长 KPI 卡片；
 *   - 可视化展示 Top 5 常听单曲与 Top 5 挚爱歌手；
 *   - 展示最近播放流水，支持点击直接回播。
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
      <div className="panel-card" style={{ alignItems: 'center', padding: 52, maxWidth: '100%' }}>
        <BarChart3 size={34} color="#a855f7" />
        <div style={{ fontSize: 16, fontWeight: 700 }}>登录后解锁个人听歌洞察与播放足迹</div>
        <div style={{ fontSize: 13, color: 'var(--text-2)', textAlign: 'center', maxWidth: 460 }}>
          每次听歌将自动沉淀至 <code className="mono">play_histories</code> 表，实时统计你的挚爱单曲、常听歌手与收听时长，并为后续 AI 音乐人格分析提供真实数据。
        </div>
        <button className="btn-glow" onClick={onOpenAuth}>
          立即登录开启记录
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
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* 1. 顶部 KPI 概览 */}
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">
            <Flame size={14} color="#fbbf24" />
            近 30 天累计播放
          </div>
          <div className="kpi-value mono">{stats?.total_plays ?? 0}</div>
          <div className="kpi-sub">次有效收听记录</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">
            <Disc3 size={14} color="#60a5fa" />
            去重曲目数
          </div>
          <div className="kpi-value mono">{stats?.unique_tracks ?? 0}</div>
          <div className="kpi-sub">已沉淀至 tracks 中心表</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">
            <Clock3 size={14} color="#34d399" />
            累计沉浸时长
          </div>
          <div className="kpi-value mono">{formatTotalMinutes(stats?.total_played_ms ?? 0)}</div>
          <div className="kpi-sub">精准累计实际收听毫秒数</div>
        </div>
      </div>

      {/* 2. Top 5 单曲 & Top 5 歌手双栏排行 */}
      {stats && (stats.top_tracks.length > 0 || stats.top_artists.length > 0) && (
        <div className="insight-grid">
          <div className="panel-card" style={{ maxWidth: '100%' }}>
            <div style={{ fontWeight: 700, fontSize: 14 }}>最常循环单曲 Top 5</div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              {stats.top_tracks.map((t, idx) => (
                <div key={t.track_id} className="rank-row">
                  <span className="mono" style={{ width: 22, color: idx === 0 ? '#fbbf24' : 'var(--text-3)' }}>
                    0{idx + 1}
                  </span>
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div className="t-name">{t.title}</div>
                    <div className="t-sub">{t.artists}</div>
                  </div>
                  <span className="mono" style={{ fontSize: 12, color: '#60a5fa' }}>
                    {t.play_count} 次
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className="panel-card" style={{ maxWidth: '100%' }}>
            <div style={{ fontWeight: 700, fontSize: 14 }}>挚爱歌手分布 Top 5</div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              {stats.top_artists.map((a) => (
                <div key={a.artist} style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 13 }}>
                    <span style={{ fontWeight: 600 }}>{a.artist}</span>
                    <span className="mono" style={{ fontSize: 12, color: 'var(--text-2)' }}>
                      {a.play_count} 次
                    </span>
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
      <div className="panel-card" style={{ maxWidth: '100%' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 14 }}>
          <History size={16} color="#60a5fa" />
          最近播放流水 ({history.length})
        </div>
        {history.length === 0 ? (
          <div style={{ fontSize: 13, color: 'var(--text-3)', padding: '20px 0' }}>
            播放任意歌曲超过 5 秒或切歌时，系统会自动记录你的听歌足迹。
          </div>
        ) : (
          <div className="track-list">
            {history.map((h, i) => (
              <div key={h.id} className="track-card" onClick={() => onPlayList(playableTracks, i)}>
                <div className="track-idx">
                  <Play size={12} />
                </div>
                <div className="cover-wrap">
                  {h.cover_url ? <img src={h.cover_url} alt="" /> : <Disc3 size={18} color="#64748b" />}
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
                <div className="mono" style={{ fontSize: 11, color: 'var(--text-3)', gridColumn: 'span 2', textAlign: 'right' }}>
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
