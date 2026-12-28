/**
 * =============================================================================
 * 真实歌手主页组件（ArtistView）
 * 设计架构（无边框局部写真溶底 + 圆形高清头像 + 三段式内容面板）：
 *   1. 顶部写真区：168px 圆形高清头像 + 歌手名/英文别名 + 单曲/专辑总量 + 播放热门按钮；
 *   2. 热门歌曲 Tab：官方热度排序前 50 首原版单曲（支持展开全部、一键播放/红心/加歌单）；
 *   3. 专辑 Tab：6 列 1:1 真实发行专辑墙，点击任意专辑原地展开整张专辑曲目直接试听；
 *   4. 歌手简介 Tab：完整官方中文音乐档案与生涯简介。
 * =============================================================================
 */

import { useEffect, useState } from 'react';
import {
  ChevronLeft,
  Disc3,
  Heart,
  Loader2,
  Mic2,
  Play,
  Plus,
} from 'lucide-react';
import {
  api,
  ApiError,
  type AlbumDetail,
  type ArtistDetail,
  type Track,
} from '../lib/api';
import { formatMs } from '../lib/lrc';
import { ArtistLinks } from './ArtistLinks';
import { DownloadTrackButton } from './DownloadTrackButton';

type ArtistSubTab = 'songs' | 'albums' | 'bio';

interface ArtistViewProps {
  artist: ArtistDetail | null;
  loading: boolean;
  errorMsg: string | null;
  currentTrackId?: string;
  playing: boolean;
  favIdSet: Set<string>;
  downloadingIds: Set<string>;
  downloadedIds: Set<string>;
  onPlayList: (tracks: Track[], index: number) => void;
  onToggleFavorite: (track: Track) => void;
  onOpenAddMenu: (e: React.MouseEvent, track: Track) => void;
  onDownloadTrack: (track: Track) => void;
  onOpenArtist: (name: string) => void;
  onNotify: (msg: string) => void;
}

function qualityInlineClass(label: string): string {
  if (label.includes('母带') || label.includes('Hi-Res')) return 'q-tag hi';
  if (label.includes('无损')) return 'q-tag sq';
  return 'q-tag';
}

export function ArtistView({
  artist,
  loading,
  errorMsg,
  currentTrackId,
  playing,
  favIdSet,
  downloadingIds,
  downloadedIds,
  onPlayList,
  onToggleFavorite,
  onOpenAddMenu,
  onDownloadTrack,
  onOpenArtist,
  onNotify,
}: ArtistViewProps) {
  const [subTab, setSubTab] = useState<ArtistSubTab>('songs');
  const [showAllSongs, setShowAllSongs] = useState(false);

  // 点击某张专辑后原地展开该专辑详情
  const [activeAlbum, setActiveAlbum] = useState<AlbumDetail | null>(null);
  const [albumLoading, setAlbumLoading] = useState(false);

  // 切换歌手时重置子标签与已打开专辑
  useEffect(() => {
    setSubTab('songs');
    setShowAllSongs(false);
    setActiveAlbum(null);
  }, [artist?.id]);

  /** 拉取并展开某张发行专辑的完整曲目 */
  const handleOpenAlbum = async (albumId: string) => {
    setAlbumLoading(true);
    try {
      const res = await api.artists.album(albumId);
      if (res.data) {
        setActiveAlbum(res.data);
      }
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '加载专辑详情失败');
    } finally {
      setAlbumLoading(false);
    }
  };

  if (loading && !artist) {
    return (
      <div className="collection-page">
        <div className="artist-skeleton-hero">
          <div className="artist-avatar-circle skeleton-box" />
          <div style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div className="skeleton-line" style={{ width: '28%', height: 32 }} />
            <div className="skeleton-line short" style={{ width: '40%', height: 14 }} />
            <div className="skeleton-line" style={{ width: 132, height: 40, borderRadius: 10, marginTop: 6 }} />
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {Array.from({ length: 8 }).map((_, i) => (
            <div key={i} className="skeleton-line" style={{ height: 54, borderRadius: 10 }} />
          ))}
        </div>
      </div>
    );
  }

  if (errorMsg || !artist) {
    return (
      <div className="empty-stage">
        <div className="empty-icon">
          <Mic2 size={26} />
        </div>
        <div className="empty-title">暂时没有找到这位歌手的档案</div>
        <div className="empty-desc">{errorMsg || '可以尝试在顶部搜索框直接检索歌曲名称。'}</div>
      </div>
    );
  }

  const visibleTracks = showAllSongs ? artist.hot_tracks : artist.hot_tracks.slice(0, 20);
  const backdropUrl = artist.cover_url || artist.avatar_url || null;
  const bioParagraphs = artist.brief_desc
    .split(/\n+/)
    .map((p) => p.trim())
    .filter(Boolean);

  return (
    <div className="collection-page">
      {/* 顶部无边框局部写真溶底区 */}
      <section className="collection-hero-clean">
        {backdropUrl && (
          <div
            className="hero-tint-backdrop"
            style={{ backgroundImage: `url(${backdropUrl})` }}
          />
        )}

        <div className="collection-hero-inner">
          <div className="artist-avatar-circle">
            {artist.avatar_url ? (
              <img src={artist.avatar_url} alt={artist.name} />
            ) : (
              <Mic2 size={54} className="muted-icon" />
            )}
          </div>

          <div className="collection-meta">
            <h1 className="collection-title">{artist.name}</h1>
            {artist.alias && <div className="artist-alias">{artist.alias}</div>}

            <div className="collection-stats">
              <span>单曲 {artist.music_count || artist.hot_tracks.length}</span>
              <span className="dot-sep">·</span>
              <span>专辑 {artist.album_count || artist.albums.length}</span>
            </div>

            <div className="collection-actions">
              <button
                className="btn-primary lg"
                disabled={artist.hot_tracks.length === 0}
                onClick={() => onPlayList(artist.hot_tracks, 0)}
              >
                <Play size={16} fill="currentColor" />
                播放热门歌曲
              </button>
            </div>
          </div>
        </div>
      </section>

      {/* 三段式歌手子视图导航 */}
      <div className="artist-tabs">
        <button
          className={`artist-tab ${subTab === 'songs' ? 'active' : ''}`}
          onClick={() => {
            setSubTab('songs');
            setActiveAlbum(null);
          }}
        >
          热门歌曲 <span className="mono artist-tab-cnt">{artist.hot_tracks.length}</span>
        </button>
        <button
          className={`artist-tab ${subTab === 'albums' ? 'active' : ''}`}
          onClick={() => {
            setSubTab('albums');
            setActiveAlbum(null);
          }}
        >
          专辑 <span className="mono artist-tab-cnt">{artist.albums.length}</span>
        </button>
        <button
          className={`artist-tab ${subTab === 'bio' ? 'active' : ''}`}
          onClick={() => {
            setSubTab('bio');
            setActiveAlbum(null);
          }}
        >
          歌手简介
        </button>
      </div>

      {/* 1. 官方热度 Top 热门单曲 */}
      {subTab === 'songs' && (
        <div className="artist-songs-section">
          {artist.hot_tracks.length === 0 ? (
            <div className="empty-stage compact">
              <Disc3 size={26} className="muted-icon" />
              <div className="empty-title">暂无热门单曲</div>
            </div>
          ) : (
            <>
              <div className="track-table">
                <div className="track-header">
                  <span style={{ textAlign: 'center' }}>#</span>
                  <span>标题</span>
                  <span>专辑</span>
                  <span style={{ textAlign: 'right' }}>操作</span>
                  <span style={{ textAlign: 'right' }}>时长</span>
                </div>
                <div className="track-list">
                  {visibleTracks.map((t, i) => {
                    const isCur = currentTrackId === t.id;
                    const isFav = favIdSet.has(t.id);
                    return (
                      <div
                        key={t.id}
                        className={`track-card ${isCur ? 'active' : ''}`}
                        onClick={() => onPlayList(artist.hot_tracks, i)}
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
                            {t.cover_url ? (
                              <img src={t.cover_url} alt="" loading="lazy" />
                            ) : (
                              <Disc3 size={20} className="muted-icon" />
                            )}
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
                            title="加入歌单"
                            onClick={(e) => onOpenAddMenu(e, t)}
                          >
                            <Plus size={17} />
                          </button>
                          <button
                            className={`icon-btn ${isFav ? 'faved' : ''}`}
                            title={isFav ? '取消喜欢' : '喜欢'}
                            onClick={() => onToggleFavorite(t)}
                          >
                            <Heart size={17} fill={isFav ? 'currentColor' : 'none'} />
                          </button>
                        </div>

                        <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                      </div>
                    );
                  })}
                </div>
              </div>

              {!showAllSongs && artist.hot_tracks.length > 20 && (
                <div style={{ display: 'flex', justifyContent: 'center', marginTop: 14 }}>
                  <button className="btn-soft lg" onClick={() => setShowAllSongs(true)}>
                    展开全部 {artist.hot_tracks.length} 首热门歌曲
                  </button>
                </div>
              )}
            </>
          )}
        </div>
      )}

      {/* 2. 真实发行专辑墙 & 单张专辑展开详情 */}
      {subTab === 'albums' && (
        <div>
          {albumLoading ? (
            <div className="empty-stage compact">
              <Loader2 size={24} className="spin" />
              <div className="empty-desc">正在加载专辑曲目...</div>
            </div>
          ) : activeAlbum ? (
            <div className="album-expanded">
              <div className="album-expanded-bar">
                <button className="btn-soft" onClick={() => setActiveAlbum(null)}>
                  <ChevronLeft size={15} />
                  返回全部专辑
                </button>
              </div>

              <div className="album-expanded-head">
                <div className="album-expanded-cover">
                  {activeAlbum.cover_url ? (
                    <img src={activeAlbum.cover_url} alt={activeAlbum.name} />
                  ) : (
                    <Disc3 size={48} className="muted-icon" />
                  )}
                </div>
                <div className="collection-meta">
                  <h2 className="album-expanded-title">{activeAlbum.name}</h2>
                  <div className="collection-stats">
                    <span className="collection-author">{activeAlbum.artist_name}</span>
                    {activeAlbum.publish_date && (
                      <>
                        <span className="dot-sep">·</span>
                        <span>发行于 {activeAlbum.publish_date}</span>
                      </>
                    )}
                    <span className="dot-sep">·</span>
                    <span>{activeAlbum.tracks.length} 首歌曲</span>
                  </div>
                  {activeAlbum.description && (
                    <p className="album-expanded-desc">{activeAlbum.description}</p>
                  )}
                  <div className="collection-actions">
                    <button
                      className="btn-primary lg"
                      disabled={activeAlbum.tracks.length === 0}
                      onClick={() => onPlayList(activeAlbum.tracks, 0)}
                    >
                      <Play size={16} fill="currentColor" />
                      播放整张专辑
                    </button>
                  </div>
                </div>
              </div>

              <div className="track-table">
                <div className="track-header">
                  <span style={{ textAlign: 'center' }}>#</span>
                  <span>标题</span>
                  <span>专辑</span>
                  <span style={{ textAlign: 'right' }}>操作</span>
                  <span style={{ textAlign: 'right' }}>时长</span>
                </div>
                <div className="track-list">
                  {activeAlbum.tracks.map((t, i) => {
                    const isCur = currentTrackId === t.id;
                    const isFav = favIdSet.has(t.id);
                    return (
                      <div
                        key={t.id}
                        className={`track-card ${isCur ? 'active' : ''}`}
                        onClick={() => onPlayList(activeAlbum.tracks, i)}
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
                            {t.cover_url ? (
                              <img src={t.cover_url} alt="" loading="lazy" />
                            ) : (
                              <Disc3 size={20} className="muted-icon" />
                            )}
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
                        <div className="t-album">{t.album || activeAlbum.name}</div>
                        <div className="action-cell" onClick={(e) => e.stopPropagation()}>
                          <DownloadTrackButton
                            track={t}
                            downloading={downloadingIds.has(t.id)}
                            downloaded={downloadedIds.has(t.id)}
                            onDownload={onDownloadTrack}
                          />
                          <button
                            className="icon-btn"
                            title="加入歌单"
                            onClick={(e) => onOpenAddMenu(e, t)}
                          >
                            <Plus size={17} />
                          </button>
                          <button
                            className={`icon-btn ${isFav ? 'faved' : ''}`}
                            title={isFav ? '取消喜欢' : '喜欢'}
                            onClick={() => onToggleFavorite(t)}
                          >
                            <Heart size={17} fill={isFav ? 'currentColor' : 'none'} />
                          </button>
                        </div>
                        <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          ) : artist.albums.length === 0 ? (
            <div className="empty-stage compact">
              <Disc3 size={26} className="muted-icon" />
              <div className="empty-title">暂无发行专辑记录</div>
            </div>
          ) : (
            <div className="shelf-grid">
              {artist.albums.map((al) => (
                <div
                  key={al.id}
                  className="shelf-card"
                  onClick={() => handleOpenAlbum(al.id)}
                >
                  <div className="shelf-cover">
                    {al.cover_url ? (
                      <img src={al.cover_url} alt={al.name} loading="lazy" />
                    ) : (
                      <div className="shelf-cover-fallback">
                        <Disc3 size={34} />
                      </div>
                    )}
                    <button
                      className="shelf-play-fab"
                      title={`打开专辑：${al.name}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        handleOpenAlbum(al.id);
                      }}
                    >
                      <Play size={16} fill="currentColor" style={{ marginLeft: 2 }} />
                    </button>
                  </div>
                  <div className="shelf-title">{al.name}</div>
                  <div className="shelf-sub">
                    {al.publish_year ? `${al.publish_year} · ` : ''}
                    {al.track_count} 首
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* 3. 官方歌手简介 */}
      {subTab === 'bio' && (
        <div className="artist-bio-card">
          <h2 className="section-heading" style={{ fontSize: 18 }}>
            关于 {artist.name}
          </h2>
          {bioParagraphs.length === 0 ? (
            <p className="artist-bio-para">暂无官方简介。</p>
          ) : (
            bioParagraphs.map((para, idx) => (
              <p key={idx} className="artist-bio-para">
                {para}
              </p>
            ))
          )}
        </div>
      )}
    </div>
  );
}
