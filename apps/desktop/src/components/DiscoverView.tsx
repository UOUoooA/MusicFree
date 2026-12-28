/**
 * =============================================================================
 * 发现页三层真实唱片画廊组件（DiscoverView）
 * 设计原则（面向真实听歌用户的纯粹体验）：
 *   - 剔除所有面向开发者的技术副标题，让高清专辑封面与音乐本身成为绝对主角；
 *   - 首排 5 张竖版高清海报卡 + 中排 6 列 1:1 唱片墙 + 下排双列 10 首热歌速听。
 * =============================================================================
 */

import { Disc3, Heart, Play, Plus, RefreshCw } from 'lucide-react';
import type { DiscoverPayload, Track } from '../lib/api';
import { ArtistLinks } from './ArtistLinks';
import { DownloadTrackButton } from './DownloadTrackButton';

interface DiscoverViewProps {
  data: DiscoverPayload | null;
  loading: boolean;
  currentTrackId?: string;
  playing: boolean;
  favIdSet: Set<string>;
  downloadingIds: Set<string>;
  downloadedIds: Set<string>;
  onPlayList: (tracks: Track[], index: number) => void;
  onExploreTopic: (query: string) => void;
  onOpenArtist: (name: string) => void;
  onRefreshHero: () => void;
  onRefreshBatch: () => void;
  onToggleFavorite: (track: Track) => void;
  onOpenAddMenu: (e: React.MouseEvent, track: Track) => void;
  onDownloadTrack: (track: Track) => void;
}

/** 根据音质文案映射极简纤细描边微标 */
function qualityInlineClass(label: string): string {
  if (label.includes('母带') || label.includes('Hi-Res')) return 'q-tag hi';
  if (label.includes('无损')) return 'q-tag sq';
  return 'q-tag';
}

export function DiscoverView({
  data,
  loading,
  currentTrackId,
  playing,
  favIdSet,
  downloadingIds,
  downloadedIds,
  onPlayList,
  onExploreTopic,
  onOpenArtist,
  onRefreshHero,
  onRefreshBatch,
  onToggleFavorite,
  onOpenAddMenu,
  onDownloadTrack,
}: DiscoverViewProps) {
  if (!data && loading) {
    return (
      <div className="discover-gallery">
        <section className="gallery-section">
          <div className="gallery-head">
            <h2 className="gallery-title">为你推荐</h2>
          </div>
          <div className="hero-poster-grid">
            {Array.from({ length: 5 }).map((_, i) => (
              <div key={i} className="hero-poster-card skeleton-box" />
            ))}
          </div>
        </section>

        <section className="gallery-section">
          <div className="gallery-head">
            <h2 className="gallery-title">精选唱片</h2>
          </div>
          <div className="shelf-grid">
            {Array.from({ length: 6 }).map((_, i) => (
              <div key={i} className="shelf-card">
                <div className="shelf-cover skeleton-box" />
                <div className="skeleton-line" style={{ width: '78%', marginTop: 10 }} />
                <div className="skeleton-line short" style={{ width: '52%', marginTop: 6 }} />
              </div>
            ))}
          </div>
        </section>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="empty-stage">
        <div className="empty-icon">
          <Disc3 size={24} />
        </div>
        <div className="empty-title">暂时无法加载推荐内容</div>
        <div className="empty-desc">请检查网络连接或本地音乐服务状态后重试。</div>
        <button className="btn-primary lg" onClick={onRefreshBatch}>
          <RefreshCw size={14} />
          重新加载
        </button>
      </div>
    );
  }

  return (
    <div className="discover-gallery">
      {/* ================= 第一层：5 列竖版高清封面海报卡（根据用户画像与时段动态生成） ================= */}
      <section className="gallery-section">
        <div className="gallery-head">
          <div className="gallery-head-left">
            <h2 className="gallery-title">为你推荐</h2>
            {data.profile_hint && <span className="gallery-taste-hint">{data.profile_hint}</span>}
          </div>
          <button
            className="gallery-refresh-btn"
            onClick={onRefreshHero}
            disabled={loading}
            title="换一组推荐"
          >
            <RefreshCw size={13} className={loading ? 'spin' : ''} />
            <span>换一换</span>
          </button>
        </div>

        <div className="hero-poster-grid">
          {data.hero_cards.map((card) => (
            <div
              key={card.id}
              className="hero-poster-card"
              style={{ backgroundColor: card.accent }}
              onClick={() => onExploreTopic(card.query)}
            >
              {card.cover_url ? (
                <img
                  className="hero-poster-img"
                  src={card.cover_url}
                  alt={card.title}
                  loading="lazy"
                />
              ) : (
                <div className="hero-poster-fallback">
                  <Disc3 size={44} />
                </div>
              )}

              <div className="hero-poster-top">
                <span className="hero-badge">{card.badge}</span>
              </div>

              <div className="hero-poster-foot">
                <div className="hero-poster-text">
                  <div className="hero-poster-title">{card.title}</div>
                  <div className="hero-poster-sub">{card.subtitle}</div>
                </div>
                {card.tracks.length > 0 && (
                  <button
                    className="poster-play-fab"
                    title={`播放：${card.title}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onPlayList(card.tracks, 0);
                    }}
                  >
                    <Play size={16} fill="currentColor" style={{ marginLeft: 2 }} />
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>
      </section>

      {/* ================= 第二层：6 列 1:1 精选唱片墙 ================= */}
      <section className="gallery-section">
        <div className="gallery-head">
          <h2 className="gallery-title">精选唱片</h2>
          <button
            className="gallery-refresh-btn"
            onClick={onRefreshBatch}
            disabled={loading}
            title="换一批"
          >
            <RefreshCw size={13} className={loading ? 'spin' : ''} />
            <span>换一批</span>
          </button>
        </div>

        <div className="shelf-grid">
          {data.shelves.map((shelf) => (
            <div
              key={shelf.id}
              className="shelf-card"
              onClick={() => onOpenArtist(shelf.query)}
            >
              <div className="shelf-cover">
                {shelf.cover_url ? (
                  <img src={shelf.cover_url} alt={shelf.title} loading="lazy" />
                ) : (
                  <div className="shelf-cover-fallback">
                    <Disc3 size={34} />
                  </div>
                )}
                {shelf.tracks.length > 0 && (
                  <button
                    className="shelf-play-fab"
                    title={`播放：${shelf.title}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onPlayList(shelf.tracks, 0);
                    }}
                  >
                    <Play size={16} fill="currentColor" style={{ marginLeft: 2 }} />
                  </button>
                )}
              </div>
              <div className="shelf-title">{shelf.title}</div>
              <div className="shelf-sub">{shelf.subtitle}</div>
            </div>
          ))}
        </div>
      </section>

      {/* ================= 第三层：双列热歌速听 ================= */}
      {data.quick_picks.length > 0 && (
        <section className="gallery-section">
          <div className="gallery-head">
            <h2 className="gallery-title">热歌速听</h2>
            <button
              className="btn-soft"
              onClick={() => onPlayList(data.quick_picks, 0)}
            >
              <Play size={13} fill="currentColor" />
              播放全部
            </button>
          </div>

          <div className="quick-grid">
            {data.quick_picks.map((track, idx) => {
              const isCur = currentTrackId === track.id;
              const isFav = favIdSet.has(track.id);
              return (
                <div
                  key={track.id}
                  className={`quick-card ${isCur ? 'active' : ''}`}
                  onClick={() => onPlayList(data.quick_picks, idx)}
                >
                  <div className="quick-cover">
                    {track.cover_url ? (
                      <img src={track.cover_url} alt={track.title} loading="lazy" />
                    ) : (
                      <Disc3 size={18} className="muted-icon" />
                    )}
                    <div className="quick-cover-mask">
                      {isCur && playing ? (
                        <span className="eq-bars">
                          <i />
                          <i />
                          <i />
                        </span>
                      ) : (
                        <Play size={15} fill="currentColor" />
                      )}
                    </div>
                  </div>

                  <div className="quick-info">
                    <div className="t-name">{track.title}</div>
                    <div className="quick-meta">
                      <span className={qualityInlineClass(track.quality_label)}>{track.quality_label}</span>
                      <ArtistLinks artists={track.artists} onOpenArtist={onOpenArtist} />
                    </div>
                  </div>

                  <div className="quick-actions" onClick={(e) => e.stopPropagation()}>
                    <DownloadTrackButton
                      track={track}
                      downloading={downloadingIds.has(track.id)}
                      downloaded={downloadedIds.has(track.id)}
                      onDownload={onDownloadTrack}
                      size={15}
                    />
                    <button
                      className="icon-btn"
                      title="加入歌单"
                      onClick={(e) => onOpenAddMenu(e, track)}
                    >
                      <Plus size={16} />
                    </button>
                    <button
                      className={`icon-btn ${isFav ? 'faved' : ''}`}
                      title={isFav ? '取消喜欢' : '喜欢'}
                      onClick={() => onToggleFavorite(track)}
                    >
                      <Heart size={16} fill={isFav ? 'currentColor' : 'none'} />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      )}
    </div>
  );
}
