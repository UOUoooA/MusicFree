/**
 * =============================================================================
 * 全站通用可点击歌手名组件（ArtistLinks）
 * 职责：
 *   - 自动拆分合作歌手字符串（如 "陶喆 / 蔡依林"、"周杰伦、费玉清"）；
 *   - 点击任意单个歌手名即阻止行冒泡（不误触切歌），直接跳转至该歌手的真实主页。
 * =============================================================================
 */

interface ArtistLinksProps {
  artists: string;
  onOpenArtist: (name: string) => void;
  className?: string;
}

export function ArtistLinks({ artists, onOpenArtist, className = 't-sub' }: ArtistLinksProps) {
  const parts = artists
    .split(/\s*[/、,，&]\s*/)
    .map((s) => s.trim())
    .filter(Boolean);

  if (parts.length === 0) {
    return <span className={className}>{artists || '未知歌手'}</span>;
  }

  return (
    <span className={`${className} artist-links-wrap`}>
      {parts.map((name, idx) => (
        <span key={`${name}-${idx}`}>
          {idx > 0 && <span className="artist-sep"> / </span>}
          <button
            type="button"
            className="artist-link"
            title={`查看歌手「${name}」主页`}
            onClick={(e) => {
              e.stopPropagation();
              onOpenArtist(name);
            }}
          >
            {name}
          </button>
        </span>
      ))}
    </span>
  );
}
