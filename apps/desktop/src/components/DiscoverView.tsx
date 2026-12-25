/**
 * =============================================================================
 * 发现页三层真实唱片画廊组件（DiscoverView）
 * 设计架构（兼顾成熟音乐软件的高视觉密度与 MusicFree 黑金母带美学）：
 *   1. 首排「今日声学精选」：5 张竖版满铺高清专辑封面氛围卡，悬停弹出暖金播放钮；
 *   2. 中排「高解析唱片墙」：6 列 1:1 方形高清专辑墙，右上角支持「换一批」轮换；
 *   3. 下排「热歌速听」：2 列 × 5 行高密度带封面曲目网格，打开软件零输入即刻开播。
 * =============================================================================
 */

import { Disc3, Heart, Play, Plus, RefreshCw } from 'lucide-react';
import type { DiscoverPayload, Track } from '../lib/api';

interface DiscoverViewProps {
  data: DiscoverPayload | null;
  loading: boolean;
  currentTrackId?: string;
  playing: boolean;
  favIdSet: Set<string>;
  onPlayList: (tracks: Track[], index: number) => void;
  onExploreTopic: (query: string) => void;
  onRefreshBatch: () => void;
  onToggleFavorite: (track: Track) => void;
  onOpenAddMenu: (e: React.MouseEvent, track: Track) => void;
}

/** 根据音质文案映射克制的金属徽标样式 */
function qualityClass(label: string): string {
  if (label.includes('母带')) return 'q-pill q-master';
  if (label.includes('Hi-Res')) return 'q-pill q-hires';
  if (label.includes('无损')) return 'q-pill q-lossless';
  return 'q-pill q-high';
}

export function DiscoverView({
  data,
  loading,
  currentTrackId,
  playing,
  favIdSet,
  onPlayList,
  onExploreTopic,
  onRefreshBatch,
  onToggleFavorite,
  onOpenAddMenu,
}: DiscoverViewProps) {
  // 首次冷加载时的三层结构骨架屏，避免白屏或空黑闪烁
  if (!data && loading) {
    return (
      <div className="discover-gallery">
        <section className="gallery-section">
          <div className="gallery-head">
            <h2 className="gallery-title">今日声学精选</h2>
          </div>
          <div className="hero-poster-grid">
            {Array.from({ length: 5 }).map((_, i) => (
              <div key={i} className="hero-poster-card skeleton-box" />
            ))}
          </div>
        </section>

        <section className="gallery-section">
          <div className="gallery-head">
            <h2 className="gallery-title">高解析唱片墙</h2>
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
        <div className="empty-title">发现画廊暂时未能连上 Rust 引擎</div>
        <div className="empty-desc">请确认本地 musicfree-server 正在运行，或点击下方重新加载实时唱片封面。</div>
        <button className="btn-primary" onClick={onRefreshBatch}>
          <RefreshCw size={14} />
          重新加载
        </button>
      </div>
    );
  }

  return (
    <div className="discover-gallery">
      {/* ================= 第一层：5 列竖版高清封面氛围推荐卡 ================= */}
      <section className="gallery-section">
        <div className="gallery-head">
          <div className="gallery-head-left">
            <h2 className="gallery-title">今日声学精选</h2>
            <span className="gallery-caption">实时四源高清母带策展</span>
          </div>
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

              {/* 顶部极精致磨砂角标 */}
              <div className="hero-poster-top">
                <span className="hero-badge">{card.badge}</span>
              </div>

              {/* 底部深色柔光渐变 + 标题与快捷播放大按钮 */}
              <div className="hero-poster-foot">
                <div className="hero-poster-text">
                  <div className="hero-poster-title">{card.title}</div>
                  <div className="hero-poster-sub">{card.subtitle}</div>
                </div>
                {card.tracks.length > 0 && (
                  <button
                    className="poster-play-fab"
                    title={`立即播放：${card.title}`}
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

      {/* ================= 第二层：6 列 1:1 高清唱片歌单墙 ================= */}
      <section className="gallery-section">
        <div className="gallery-head">
          <div className="gallery-head-left">
            <h2 className="gallery-title">高解析唱片墙</h2>
            <span className="gallery-caption">精选艺人无损曲库 · 一键直达</span>
          </div>
          <button
            className="gallery-refresh-btn"
            onClick={onRefreshBatch}
            disabled={loading}
            title="换一批精选唱片"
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
              onClick={() => onExploreTopic(shelf.query)}
            >
              <div className="shelf-cover">
                {shelf.cover_url ? (
                  <img src={shelf.cover_url} alt={shelf.title} loading="lazy" />
                ) : (
                  <div className="shelf-cover-fallback">
                    <Disc3 size={34} />
                  </div>
                )}
                <span className="shelf-tag mono">{shelf.tag}</span>
                {shelf.tracks.length > 0 && (
                  <button
                    className="shelf-play-fab"
                    title={`立刻试听：${shelf.title}`}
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

      {/* ================= 第三层：双列高密度热歌速听（填满下半屏，即点即播） ================= */}
      {data.quick_picks.length > 0 && (
        <section className="gallery-section">
          <div className="gallery-head">
            <div className="gallery-head-left">
              <h2 className="gallery-title">热歌速听</h2>
              <span className="gallery-caption">高清封面单曲 · 秒级无损直连</span>
            </div>
            <button
              className="btn-soft"
              onClick={() => onPlayList(data.quick_picks, 0)}
            >
              <Play size={12} fill="currentColor" />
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
                      <span className={qualityClass(track.quality_label)}>{track.quality_label}</span>
                      <span className="t-sub" style={{ marginTop: 0 }}>
                        {track.artists}
                      </span>
                    </div>
                  </div>

                  <div className="quick-actions" onClick={(e) => e.stopPropagation()}>
                    <button
                      className="icon-btn"
                      title="加入歌单"
                      onClick={(e) => onOpenAddMenu(e, track)}
                    >
                      <Plus size={14} />
                    </button>
                    <button
                      className={`icon-btn ${isFav ? 'faved' : ''}`}
                      title={isFav ? '取消收藏' : '收藏'}
                      onClick={() => onToggleFavorite(track)}
                    >
                      <Heart size={14} fill={isFav ? 'currentColor' : 'none'} />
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
