/**
 * =============================================================================
 * 个人歌单管理视图组件（PlaylistView）
 * 职责：
 *   - 展示系统默认「我喜欢的音乐」及全部自建歌单；
 *   - 支持新建歌单、删除自建歌单、查看歌单曲目、点播与移出曲目；
 *   - 未登录时提供精致引导入口。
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
  currentTrackId?: string;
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
  currentTrackId,
  onRefreshPlaylists,
  onPlayList,
  onOpenAuth,
  onNotify,
}: PlaylistViewProps) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [items, setItems] = useState<FavoriteRecord[]>([]);
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState('');
  const [newDesc, setNewDesc] = useState('');

  // 当歌单列表加载或变化时，默认选中第一个（即「我喜欢的音乐」）
  useEffect(() => {
    if (!playlists.length) {
      setSelectedId(null);
      setItems([]);
      return;
    }
    if (!selectedId || !playlists.some((p) => p.id === selectedId)) {
      setSelectedId(playlists[0].id);
    }
  }, [playlists, selectedId]);

  useEffect(() => {
    if (!user || !selectedId) return;
    api.playlists
      .tracks(selectedId)
      .then((res) => setItems(res.data || []))
      .catch(() => setItems([]));
  }, [user, selectedId, playlists]);

  if (!user) {
    return (
      <div className="panel-card" style={{ alignItems: 'center', padding: 52, maxWidth: '100%' }}>
        <ListMusic size={34} color="#60a5fa" />
        <div style={{ fontSize: 16, fontWeight: 700 }}>登录后管理个人歌单与云端曲库</div>
        <div style={{ fontSize: 13, color: 'var(--text-2)', textAlign: 'center', maxWidth: 440 }}>
          所有歌单与收藏曲目将按用户严格隔离存储至数据库（<code className="mono">tracks</code> +{' '}
          <code className="mono">playlists</code>），支持多端同步与防越权校验。
        </div>
        <button className="btn-glow" onClick={onOpenAuth}>
          立即登录 / 注册
        </button>
      </div>
    );
  }

  const activePlaylist = playlists.find((p) => p.id === selectedId) || null;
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
      if (res.data) setSelectedId(res.data.id);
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
    if (!selectedId) return;
    try {
      await api.playlists.removeTrack(selectedId, trackId);
      setItems((prev) => prev.filter((x) => x.track_id !== trackId));
      await onRefreshPlaylists();
      onNotify(`已从歌单移除《${title}》`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '移除曲目失败');
    }
  };

  return (
    <div className="playlist-layout">
      {/* 左侧歌单列表 */}
      <div className="playlist-col">
        <div className="playlist-col-head">
          <span style={{ fontWeight: 700, fontSize: 14 }}>我的歌单 ({playlists.length})</span>
          <button className="btn-soft" onClick={() => setCreating((v) => !v)}>
            <FolderPlus size={14} />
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
              <button type="submit" className="btn-glow" style={{ height: 32, flex: 1, justifyContent: 'center' }}>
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
              className={`pl-item ${pl.id === selectedId ? 'active' : ''}`}
              onClick={() => setSelectedId(pl.id)}
            >
              <div className="pl-icon">
                {pl.is_favorite ? <Heart size={16} color="#fb7185" fill="#fb7185" /> : <ListMusic size={16} color="#60a5fa" />}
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
                <div style={{ fontSize: 19, fontWeight: 750 }}>{activePlaylist.name}</div>
                <div style={{ fontSize: 12.5, color: 'var(--text-2)', marginTop: 4 }}>
                  {activePlaylist.description || '在「发现与检索」中点击任意歌曲右侧 + 号即可加入歌单'}
                </div>
              </div>
              {playableTracks.length > 0 && (
                <button className="btn-glow" onClick={() => onPlayList(playableTracks, 0)}>
                  <Play size={14} fill="currentColor" />
                  播放全部
                </button>
              )}
            </div>

            {playableTracks.length === 0 ? (
              <div className="panel-card" style={{ alignItems: 'center', padding: 44, maxWidth: '100%' }}>
                <Disc3 size={28} color="#64748b" />
                <div style={{ fontSize: 13, color: 'var(--text-2)' }}>这个歌单还是空的，快去搜几首无损歌加进来吧</div>
              </div>
            ) : (
              <div className="track-list">
                {playableTracks.map((t, i) => (
                  <div
                    key={t.id}
                    className={`track-card ${currentTrackId === t.id ? 'active' : ''}`}
                    onClick={() => onPlayList(playableTracks, i)}
                  >
                    <div className="track-idx">{String(i + 1).padStart(2, '0')}</div>
                    <div className="cover-wrap">
                      {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={18} color="#64748b" />}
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
                    <div className="mono" style={{ fontSize: 12, color: 'var(--text-3)' }}>
                      {formatMs(t.duration_ms)}
                    </div>
                    <div onClick={(e) => e.stopPropagation()}>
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
            )}
          </>
        )}
      </div>
    </div>
  );
}
