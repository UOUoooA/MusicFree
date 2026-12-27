/**
 * =============================================================================
 * 同步 LRC 双语歌词解析与时间对齐工具（lrc.ts）
 * 职责：
 *   - 解析标准 `[mm:ss.xxx]` 原文歌词与中文翻译歌词（`tlyric`）；
 *   - 兼容网易云与 QQ 音乐常见的毫秒四舍五入微小偏差（±0.25s 内最近时间对齐）
 *     并自动过滤 QQ 音乐占位的 `//` 无效译文行；
 *   - 提供高效当前高亮句索引查询与毫秒/秒格式化工具。
 * =============================================================================
 */

export interface LyricLine {
  time: number;
  text: string;
  /** 对应句的中文翻译（无译文时为 undefined） */
  trans?: string;
}

const TIME_RE = /\[(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?\]/g;

/** 解析单轨 LRC 文本为按时间升序排列的句列表 */
function parseSingleTrack(raw: string): Array<{ time: number; text: string }> {
  if (!raw) return [];
  const lines: Array<{ time: number; text: string }> = [];
  for (const row of raw.split(/\r?\n/)) {
    const matches = [...row.matchAll(TIME_RE)];
    if (!matches.length) continue;
    const text = row.replace(TIME_RE, '').trim();
    // 跳过空行与 QQ 音乐常见的占位译文符号 `//`
    if (!text || text === '//') continue;
    for (const m of matches) {
      const min = Number(m[1] || 0);
      const sec = Number(m[2] || 0);
      const frac = m[3] ? Number(m[3].padEnd(3, '0')) / 1000 : 0;
      lines.push({ time: min * 60 + sec + frac, text });
    }
  }
  lines.sort((a, b) => a.time - b.time);
  return lines;
}

/**
 * 解析并合并原文歌词与翻译歌词（tlyric）
 * 算法：以原文句为基准，在 ±0.25 秒容差窗口内匹配最接近且尚未分配的译文行，
 * 避免因毫秒截断差异（如 .215 vs .21）导致译文漏配或串行。
 */
export function parseLrc(raw: string, rawTrans?: string | null): LyricLine[] {
  const baseLines: LyricLine[] = parseSingleTrack(raw).map((l) => ({
    time: l.time,
    text: l.text,
  }));
  if (!baseLines.length) return [];

  const transLines = rawTrans ? parseSingleTrack(rawTrans) : [];
  if (!transLines.length) return baseLines;

  const usedTrans = new Set<number>();

  for (const line of baseLines) {
    let bestIdx = -1;
    let bestDiff = 0.26;
    for (let j = 0; j < transLines.length; j++) {
      if (usedTrans.has(j)) continue;
      const diff = Math.abs(transLines[j].time - line.time);
      if (diff < bestDiff) {
        bestDiff = diff;
        bestIdx = j;
      }
      // 译文已按时间升序，超过容差上限即可提前终止扫描
      if (transLines[j].time > line.time + 0.3) break;
    }

    if (bestIdx !== -1) {
      usedTrans.add(bestIdx);
      const transText = transLines[bestIdx].text;
      // 仅当译文与原文不完全相同时附加，避免中文歌偶发重复显示两行一样的词
      if (transText.toLowerCase() !== line.text.toLowerCase()) {
        line.trans = transText;
      }
    }
  }

  return baseLines;
}

export function findActiveLyricIndex(lines: LyricLine[], currentTime: number): number {
  let active = -1;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].time <= currentTime + 0.15) active = i;
    else break;
  }
  return active;
}

export function formatMs(ms: number): string {
  if (!ms || !Number.isFinite(ms)) return '--:--';
  const totalSec = Math.floor(ms / 1000);
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

export function formatSec(sec: number): string {
  if (!sec || !Number.isFinite(sec)) return '00:00';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}
