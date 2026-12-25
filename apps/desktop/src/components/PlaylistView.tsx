/**
 * =============================================================================
 * 个人歌单管理视图组件（PlaylistView）
 * 职责：
 *   - 展示系统默认「我喜欢的音乐」及全部自建歌单；
 *   - 支持新建歌单、删除自建歌单、查看歌单曲目、点播与移出曲目；
 *   - 统一采用 MusicFree 碳黑与暖金工业声学视觉体系。
 * =============================================================================
 */

import { useEffect, useState } from 'react';
import { Disc3, FolderPlus, Heart, ListMusic, Lock, Play, Trash2 } from 'lucide-react';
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
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState('');
  const [newDesc, setNewDesc] = useState('');

  // 当歌单列表加载或变化时，若外部未指定则默认选中第一个（即「我喜欢的音乐」）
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

  if (!user) {
    return (
      <div className="empty-stage">
        <div className="empty-icon">
          <ListMusic size={24} />
        </div>
        <div className="empty-title">管理你的私人歌单与无损曲库</div>
        <div className="empty-desc">
          登录后，所有歌单与曲目将按账号独立持久化至数据库（<code className="mono">tracks</code> +{' '}
          <code className="mono">playlists</code>），支持跨设备同步与权限隔离。
        </div>
        <button className="btn-primary" onClick={onOpenAuth}>
          登录 MusicFree ID
        </button>
      </div>
    );
  }

  const activePlaylist = playlists.find((p) => p.id === selectedPlaylistId) || null;
  const playableTracks = items.map(recordToTrack);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newName.trim()) return;
    try {
      const res = await api.playlists.create({ name: newName.trim(), description: newDesc.trim() });
      setNewName('');
      setNewDesc('');
      setCreating(false);
      await onRefreshPlaylists();
      if (res.data) onSelectPlaylist(res.data.id);
      onNotify(`已新建歌单《${res.data?.name}》`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '新建歌单失败');
    }
  };

  const handleDeletePlaylist = async (pl: PlaylistSummary) => {
    try {
      await api.playlists.remove(pl.id);
      await onRefreshPlaylists();
      onNotify(`已删除歌单《${pl.name}》`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '删除歌单失败');
    }
  };

  const handleRemoveTrack = async (trackId: string, title: string) => {
    if (!selectedPlaylistId) return;
    try {
      await api.playlists.removeTrack(selectedPlaylistId, trackId);
      setItems((prev) => prev.filter((x) => x.track_id !== trackId));
      await onRefreshPlaylists();
      onNotify(`已从歌单移除《${title}》`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '移除曲目失败');
    }
  };

  return (
    <div className="playlist-layout">
      {/* 左侧歌单索引栏 */}
      <div className="playlist-col">
        <div className="playlist-col-head">
          <span className="section-heading">
            我的歌单 <span className="mono muted-count">{playlists.length}</span>
          </span>
          <button className="btn-soft" onClick={() => setCreating((v) => !v)}>
            <FolderPlus size={13} />
            新建
          </button>
        </div>

        {creating && (
          <form className="playlist-create-box" onSubmit={handleCreate}>
            <input
              className="field-input"
              style={{ height: 34 }}
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="输入歌单名称..."
              required
            />
            <input
              className="field-input"
              style={{ height: 34 }}
              value={newDesc}
              onChange={(e) => setNewDesc(e.target.value)}
              placeholder="简介（选填）"
            />
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="submit" className="btn-primary" style={{ height: 32, flex: 1, justifyContent: 'center' }}>
                确认创建
              </button>
              <button type="button" className="btn-soft" style={{ height: 32 }} onClick={() => setCreating(false)}>
                取消
              </button>
            </div>
          </form>
        )}

        <div className="playlist-cards">
          {playlists.map((pl) => (
            <div
              key={pl.id}
              className={`pl-item ${pl.id === selectedPlaylistId ? 'active' : ''}`}
              onClick={() => onSelectPlaylist(pl.id)}
            >
              <div className={`pl-icon ${pl.is_favorite ? 'fav' : ''}`}>
                {pl.is_favorite ? (
                  <Heart size={15} fill="currentColor" />
                ) : (
                  <ListMusic size={15} />
                )}
              </div>
              <div style={{ minWidth: 0, flex: 1 }}>
                <div className="t-name">{pl.name}</div>
                <div className="t-sub" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <span className="mono">{pl.track_count} 首</span>
                  {!pl.is_public && <Lock size={10} />}
                </div>
              </div>
              {!pl.is_favorite && (
                <button
                  className="icon-btn"
                  title="删除歌单"
                  onClick={(e) => {
                    e.stopPropagation();
                    handleDeletePlaylist(pl);
                  }}
                >
                  <Trash2 size={14} />
                </button>
              )}
            </div>
          ))}
        </div>
      </div>

      {/* 右侧歌单曲目明细 */}
      <div className="playlist-detail">
        {activePlaylist && (
          <>
            <div className="pl-detail-head">
              <div>
                <div className="eyebrow-tag">{activePlaylist.is_favorite ? 'SYSTEM FAVORITES' : 'CUSTOM PLAYLIST'}</div>
                <div className="pl-detail-title">{activePlaylist.name}</div>
                <div className="pl-detail-desc">
                  {activePlaylist.description || '在「发现与检索」中点击任意歌曲右侧 + 号即可加入该歌单'}
                </div>
              </div>
              {playableTracks.length > 0 && (
                <button className="btn-primary" onClick={() => onPlayList(playableTracks, 0)}>
                  <Play size={14} fill="currentColor" />
                  播放全部
                </button>
              )}
            </div>

            {playableTracks.length === 0 ? (
              <div className="empty-stage compact">
                <Disc3 size={24} className="muted-icon" />
                <div className="empty-desc">这个歌单目前还没有曲目，去发现页挑选几首加入吧</div>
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
                  <span />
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
                        {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={17} className="muted-icon" />}
                      </div>
                      <div style={{ minWidth: 0 }}>
                        <div className="t-name">{t.title}</div>
                        <div className="t-sub">{t.artists}</div>
                      </div>
                      <div className="t-album">{t.album || '—'}</div>
                      <div>
                        <span className="q-pill q-lossless">{t.quality_label}</span>
                      </div>
                      <div className="src-tag">{t.source.toUpperCase()}</div>
                      <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                      <div className="action-cell" onClick={(e) => e.stopPropagation()}>
                        <button
                          className="icon-btn"
                          title="移出歌单"
                          onClick={() => handleRemoveTrack(t.id, t.title)}
                        >
                          <Trash2 size={14} />
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
