/**
 * =============================================================================
 * 个人歌单详情页组件（PlaylistView）
 * 设计架构（参考 Apple Music / 网易云无边框溶底布局）：
 *   - 顶部采用局部柔光溶底头图（仅在头部呈现极柔和的专辑氛围并平滑溶入纯净暗底），
 *     去掉多余外边框与说明废话，聚焦封面、歌单名、创建者与操作按钮；
 *   - 曲目列表采用最舒眼的精简四列（# / 标题+内联音质标 / 专辑 / 操作 / 时长），
 *     彻底消除开发底层字段与视觉杂音。
 * =============================================================================
 */

import { useEffect, useMemo, useState } from 'react';
import { Disc3, Heart, ListMusic, Play, Trash2 } from 'lucide-react';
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
import { ArtistLinks } from './ArtistLinks';
import { DownloadTrackButton } from './DownloadTrackButton';

interface PlaylistViewProps {
  user: UserProfile | null;
  playlists: PlaylistSummary[];
  selectedPlaylistId: string | null;
  currentTrackId?: string;
  playing: boolean;
  downloadingIds: Set<string>;
  downloadedIds: Set<string>;
  onSelectPlaylist: (id: string | null) => void;
  onRefreshPlaylists: () => Promise<void>;
  onPlayList: (tracks: Track[], index: number) => void;
  onOpenArtist: (name: string) => void;
  onDownloadTrack: (track: Track) => void;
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

function qualityInlineClass(label: string): string {
  if (label.includes('母带') || label.includes('Hi-Res')) return 'q-tag hi';
  if (label.includes('无损')) return 'q-tag sq';
  return 'q-tag';
}

function formatTotalDuration(tracks: Track[]): string {
  const totalSec = Math.round(tracks.reduce((acc, t) => acc + (t.duration_ms || 0), 0) / 1000);
  if (totalSec <= 0) return '';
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
  playing,
  downloadingIds,
  downloadedIds,
  onSelectPlaylist,
  onRefreshPlaylists,
  onPlayList,
  onOpenArtist,
  onDownloadTrack,
  onOpenAuth,
  onNotify,
}: PlaylistViewProps) {
  const [items, setItems] = useState<FavoriteRecord[]>([]);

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
        <div className="empty-title">登录后查看你的歌单</div>
        <div className="empty-desc">创建专属歌单，随时随地同步你的收藏曲目。</div>
        <button className="btn-primary lg" onClick={onOpenAuth}>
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
        <div className="empty-title">还没有自建歌单</div>
        <div className="empty-desc">点击左侧「创建的歌单」旁的 + 号即可快速新建。</div>
      </div>
    );
  }

  const totalDurText = formatTotalDuration(playableTracks);
  const heroCover = distinctCovers[0] || null;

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
      onNotify(`已移除《${title}》`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '移除曲目失败');
    }
  };

  return (
    <div className="collection-page">
      {/* 无边框顶部局部封面溶底区：柔和融入下方绝对纯净的列表深底 */}
      <section className="collection-hero-clean">
        {heroCover && (
          <div
            className="hero-tint-backdrop"
            style={{ backgroundImage: `url(${heroCover})` }}
          />
        )}
        <div className="collection-hero-inner">
          <div className={`collection-artwork ${activePlaylist.is_favorite ? 'fav-art' : ''}`}>
            {distinctCovers.length >= 4 ? (
              <div className="artwork-collage">
                {distinctCovers.map((url) => (
                  <img key={url} src={url} alt="" />
                ))}
              </div>
            ) : heroCover ? (
              <img src={heroCover} alt={activePlaylist.name} />
            ) : activePlaylist.is_favorite ? (
              <Heart size={52} fill="currentColor" />
            ) : (
              <ListMusic size={50} />
            )}
          </div>

          <div className="collection-meta">
            <h1 className="collection-title">{activePlaylist.name}</h1>

            <div className="collection-stats">
              <span className="collection-author">{user.nickname}</span>
              <span className="dot-sep">·</span>
              <span>{playableTracks.length} 首歌曲</span>
              {totalDurText && (
                <>
                  <span className="dot-sep">·</span>
                  <span>{totalDurText}</span>
                </>
              )}
            </div>

            {activePlaylist.description && !activePlaylist.is_favorite && (
              <p className="collection-desc">{activePlaylist.description}</p>
            )}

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
        </div>
      </section>

      {/* 纯净清透的四列曲目表 */}
      {playableTracks.length === 0 ? (
        <div className="empty-stage compact">
          <Disc3 size={28} className="muted-icon" />
          <div className="empty-title">歌单里还没有歌曲</div>
          <div className="empty-desc">去发现页或搜索喜欢的歌曲，点击右侧 + 号加入这里。</div>
        </div>
      ) : (
        <div className="track-table">
          <div className="track-header">
            <span style={{ textAlign: 'center' }}>#</span>
            <span>标题</span>
            <span>专辑</span>
            <span style={{ textAlign: 'right' }}>操作</span>
            <span style={{ textAlign: 'right' }}>时长</span>
          </div>
          <div className="track-list">
            {playableTracks.map((t, i) => {
              const isCur = currentTrackId === t.id;
              return (
                <div
                  key={t.id}
                  className={`track-card ${isCur ? 'active' : ''}`}
                  onClick={() => onPlayList(playableTracks, i)}
                >
                  <div className="track-idx">
                    {isCur && playing ? (
                      <span className="eq-bars">
                        <i />
                        <i />
                        <i />
                      </span>
                    ) : (
                      String(i + 1).padStart(2, '0')
                    )}
                  </div>

                  <div className="track-title-cell">
                    <div className="cover-wrap">
                      {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={20} className="muted-icon" />}
                      <div className="cover-play-overlay">
                        <Play size={16} fill="currentColor" />
                      </div>
                    </div>
                    <div style={{ minWidth: 0 }}>
                      <div className="t-name">{t.title}</div>
                      <div className="t-sub-row">
                        <span className={qualityInlineClass(t.quality_label)}>{t.quality_label}</span>
                        <ArtistLinks artists={t.artists} onOpenArtist={onOpenArtist} />
                      </div>
                    </div>
                  </div>

                  <div className="t-album">{t.album || '—'}</div>

                  <div className="action-cell" onClick={(e) => e.stopPropagation()}>
                    <DownloadTrackButton
                      track={t}
                      downloading={downloadingIds.has(t.id)}
                      downloaded={downloadedIds.has(t.id)}
                      onDownload={onDownloadTrack}
                    />
                    <button
                      className="icon-btn"
                      title="移出歌单"
                      onClick={() => handleRemoveTrack(t.id, t.title)}
                    >
                      <Trash2 size={16} />
                    </button>
                  </div>

                  <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
