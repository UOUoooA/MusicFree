/**
 * =============================================================================
 * 个人歌单全宽详情视图组件（PlaylistView）
 * 设计架构：
 *   - 左侧主导航栏已直出全部歌单，本页面不再重复嵌套歌单列表，而是专注呈现
 *     全宽沉浸式歌单详情页：148px 大封面（支持单图与四宫格拼接）+ 歌单信息 + 大字号音频表；
 *   - 支持一键播放全部、单曲点播、移出曲目与删除自建歌单。
 * =============================================================================
 */

import { useEffect, useMemo, useState } from 'react';
import { Disc3, Heart, ListMusic, Lock, Play, Trash2 } from 'lucide-react';
import {
  api,
  ApiError,
  type FavoriteRecord,
  type MusicSource,
  type PlaylistSummary,
  type Track,
  type UserProfile,
} from '../lib/api';
import { formatMs } from '../lib/lrc';

interface PlaylistViewProps {
  user: UserProfile | null;
  playlists: PlaylistSummary[];
  selectedPlaylistId: string | null;
  currentTrackId?: string;
  onSelectPlaylist: (id: string | null) => void;
  onRefreshPlaylists: () => Promise<void>;
  onPlayList: (tracks: Track[], index: number) => void;
  onOpenAuth: () => void;
  onNotify: (msg: string) => void;
}

function recordToTrack(rec: FavoriteRecord): Track {
  return {
    id: rec.track_id,
    source: (rec.source as MusicSource) || 'netease',
    source_id: rec.source_id,
    title: rec.title,
    artists: rec.artists,
    album: rec.album,
    duration_ms: rec.duration_ms,
    cover_url: rec.cover_url,
    quality: 'high',
    quality_label: rec.quality_label,
    ext: rec.ext,
  };
}

/** 根据音质文案映射徽标样式 */
function qualityClass(label: string): string {
  if (label.includes('母带')) return 'q-pill q-master';
  if (label.includes('Hi-Res')) return 'q-pill q-hires';
  if (label.includes('无损')) return 'q-pill q-lossless';
  return 'q-pill q-high';
}

/** 汇总歌单总时长为自然中文描述 */
function formatTotalDuration(tracks: Track[]): string {
  const totalSec = Math.round(tracks.reduce((acc, t) => acc + (t.duration_ms || 0), 0) / 1000);
  if (totalSec <= 0) return '0 分钟';
  const mins = Math.max(1, Math.round(totalSec / 60));
  if (mins < 60) return `${mins} 分钟`;
  const h = Math.floor(mins / 60);
  const rem = mins % 60;
  return rem > 0 ? `${h} 小时 ${rem} 分钟` : `${h} 小时`;
}

export function PlaylistView({
  user,
  playlists,
  selectedPlaylistId,
  currentTrackId,
  onSelectPlaylist,
  onRefreshPlaylists,
  onPlayList,
  onOpenAuth,
  onNotify,
}: PlaylistViewProps) {
  const [items, setItems] = useState<FavoriteRecord[]>([]);

  // 若外部尚未指定歌单，默认定位到首个歌单（系统默认「我喜欢的音乐」）
  useEffect(() => {
    if (!playlists.length) {
      if (selectedPlaylistId !== null) onSelectPlaylist(null);
      setItems([]);
      return;
    }
    if (!selectedPlaylistId || !playlists.some((p) => p.id === selectedPlaylistId)) {
      onSelectPlaylist(playlists[0].id);
    }
  }, [playlists, selectedPlaylistId, onSelectPlaylist]);

  useEffect(() => {
    if (!user || !selectedPlaylistId) return;
    api.playlists
      .tracks(selectedPlaylistId)
      .then((res) => setItems(res.data || []))
      .catch(() => setItems([]));
  }, [user, selectedPlaylistId, playlists]);

  const activePlaylist = playlists.find((p) => p.id === selectedPlaylistId) || null;
  const playableTracks = useMemo(() => items.map(recordToTrack), [items]);

  // 自动从歌单曲目中提取去重高清封面，满 4 张渲染经典四宫格唱片封面，不足则取首张大图
  const distinctCovers = useMemo(() => {
    const set = new Set<string>();
    for (const t of playableTracks) {
      if (t.cover_url && (t.cover_url.startsWith('http://') || t.cover_url.startsWith('https://'))) {
        set.add(t.cover_url);
        if (set.size >= 4) break;
      }
    }
    return Array.from(set);
  }, [playableTracks]);

  if (!user) {
    return (
      <div className="empty-stage">
        <div className="empty-icon">
          <ListMusic size={26} />
        </div>
        <div className="empty-title">管理你的私人歌单与无损曲库</div>
        <div className="empty-desc">
          登录后，所有歌单与曲目将按账号独立持久存储，支持跨设备同步。
        </div>
        <button className="btn-primary" onClick={onOpenAuth}>
          立即登录
        </button>
      </div>
    );
  }

  if (!activePlaylist) {
    return (
      <div className="empty-stage">
        <div className="empty-icon">
          <ListMusic size={26} />
        </div>
        <div className="empty-title">还没有创建歌单</div>
        <div className="empty-desc">点击左侧栏「创建的歌单」右侧 + 号即可快速新建你的第一个歌单。</div>
      </div>
    );
  }

  const handleDeletePlaylist = async () => {
    try {
      await api.playlists.remove(activePlaylist.id);
      await onRefreshPlaylists();
      onNotify(`已删除歌单《${activePlaylist.name}》`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '删除歌单失败');
    }
  };

  const handleRemoveTrack = async (trackId: string, title: string) => {
    try {
      await api.playlists.removeTrack(activePlaylist.id, trackId);
      setItems((prev) => prev.filter((x) => x.track_id !== trackId));
      await onRefreshPlaylists();
      onNotify(`已从歌单移除《${title}》`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '移除曲目失败');
    }
  };

  return (
    <div className="collection-page">
      {/* 顶部大封面歌单头图区 */}
      <section className="collection-hero">
        <div className={`collection-artwork ${activePlaylist.is_favorite ? 'fav-art' : ''}`}>
          {distinctCovers.length >= 4 ? (
            <div className="artwork-collage">
              {distinctCovers.map((url) => (
                <img key={url} src={url} alt="" />
              ))}
            </div>
          ) : distinctCovers.length > 0 ? (
            <img src={distinctCovers[0]} alt={activePlaylist.name} />
          ) : activePlaylist.is_favorite ? (
            <Heart size={52} fill="currentColor" />
          ) : (
            <ListMusic size={50} />
          )}
        </div>

        <div className="collection-meta">
          <div className="collection-kind">
            <span>{activePlaylist.is_favorite ? '默认收藏歌单' : '自建歌单'}</span>
            {!activePlaylist.is_public && (
              <span className="collection-lock">
                <Lock size={12} />
                仅自己可见
              </span>
            )}
          </div>

          <h1 className="collection-title">{activePlaylist.name}</h1>

          <p className="collection-desc">
            {activePlaylist.description || '点击发现页或搜索结果中任意歌曲右侧的 + 号，即可将曲目加入此歌单。'}
          </p>

          <div className="collection-stats">
            <span className="collection-author">{user.nickname}</span>
            <span className="dot-sep">·</span>
            <span>共 {playableTracks.length} 首歌曲</span>
            {playableTracks.length > 0 && (
              <>
                <span className="dot-sep">·</span>
                <span>总时长 {formatTotalDuration(playableTracks)}</span>
              </>
            )}
          </div>

          <div className="collection-actions">
            <button
              className="btn-primary lg"
              disabled={playableTracks.length === 0}
              onClick={() => onPlayList(playableTracks, 0)}
            >
              <Play size={16} fill="currentColor" />
              播放全部
            </button>
            {!activePlaylist.is_favorite && (
              <button className="btn-soft lg danger-soft" onClick={handleDeletePlaylist}>
                <Trash2 size={15} />
                删除歌单
              </button>
            )}
          </div>
        </div>
      </section>

      {/* 全宽大字号曲目明细列表 */}
      {playableTracks.length === 0 ? (
        <div className="empty-stage compact">
          <Disc3 size={28} className="muted-icon" />
          <div className="empty-title">歌单里还没有歌曲</div>
          <div className="empty-desc">去「发现推荐」或顶部搜索喜欢的曲目，点击右侧 + 号即可加入歌单。</div>
        </div>
      ) : (
        <div className="track-table">
          <div className="track-header">
            <span style={{ textAlign: 'center' }}>#</span>
            <span />
            <span>曲目</span>
            <span>专辑</span>
            <span>音质</span>
            <span>音源</span>
            <span>时长</span>
            <span style={{ textAlign: 'right' }}>操作</span>
          </div>
          <div className="track-list">
            {playableTracks.map((t, i) => (
              <div
                key={t.id}
                className={`track-card ${currentTrackId === t.id ? 'active' : ''}`}
                onClick={() => onPlayList(playableTracks, i)}
              >
                <div className="track-idx">{String(i + 1).padStart(2, '0')}</div>
                <div className="cover-wrap">
                  {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={20} className="muted-icon" />}
                  <div className="cover-play-overlay">
                    <Play size={16} fill="currentColor" />
                  </div>
                </div>
                <div style={{ minWidth: 0 }}>
                  <div className="t-name">{t.title}</div>
                  <div className="t-sub">{t.artists}</div>
                </div>
                <div className="t-album">{t.album || '—'}</div>
                <div>
                  <span className={qualityClass(t.quality_label)}>{t.quality_label}</span>
                </div>
                <div className="src-tag">{t.source.toUpperCase()}</div>
                <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                <div className="action-cell" onClick={(e) => e.stopPropagation()}>
                  <button
                    className="icon-btn"
                    title="移出歌单"
                    onClick={() => handleRemoveTrack(t.id, t.title)}
                  >
                    <Trash2 size={16} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
