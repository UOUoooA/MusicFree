/**
 * =============================================================================
 * 轻量流式 Markdown 安全排版组件（AiMarkdown）
 * 职责：
 *   - 将真实大模型返回的 Markdown 文本（**加粗**、*斜体*、`行内标签`、无序/有序列表、
 *     标题、引用块与分段）渲染为纯净易读的 React 节点树，彻底告别满屏裸露的 ** ** 与 - ；
 *   - 100% 纯 React 渲染（零 dangerouslySetInnerHTML），彻底杜绝 XSS 风险；
 *   - 针对 SSE 逐 Token 流式输出做了容错：半截尚未闭合的 `**` 不会闪烁乱码，并支持中文书名号
 *     与两侧空格（如 `** 《peace》 **`）的干净渲染。
 * =============================================================================
 */

import React from 'react';

interface AiMarkdownProps {
  content: string;
  streaming?: boolean;
}

/** 渲染单行或段内行内语法：**加粗** / __加粗__ / `行内代码` / *斜体* */
function renderInline(raw: string, streaming: boolean): React.ReactNode[] {
  // 流式输出中途若末尾恰好落了单个未闭合的 `**`，暂时隐去尾部残符避免闪烁
  const text = streaming ? raw.replace(/\*\*$/, '') : raw;

  const nodes: React.ReactNode[] = [];
  // 匹配顺序：1) **加粗**（兼容内侧带空格如 ** 《peace》 **） 2) __加粗__ 3) `行内代码` 4) *斜体*
  const tokenRe = /\*\*\s*([^*\n]+?)\s*\*\*|__\s*([^_\n]+?)\s*__|`([^`\n]+?)`|(?<!\*)\*([^*\n]+?)\*(?!\*)/g;

  let lastIdx = 0;
  let key = 0;
  let match: RegExpExecArray | null = tokenRe.exec(text);

  while (match !== null) {
    if (match.index > lastIdx) {
      nodes.push(text.slice(lastIdx, match.index));
    }

    if (match[1] !== undefined || match[2] !== undefined) {
      const inner = (match[1] ?? match[2] ?? '').trim();
      nodes.push(
        <strong key={`b-${key++}`} className="ai-md-strong">
          {inner}
        </strong>,
      );
    } else if (match[3] !== undefined) {
      nodes.push(
        <code key={`c-${key++}`} className="ai-md-code">
          {match[3]}
        </code>,
      );
    } else if (match[4] !== undefined) {
      nodes.push(
        <em key={`i-${key++}`} className="ai-md-em">
          {match[4].trim()}
        </em>,
      );
    }

    lastIdx = tokenRe.lastIndex;
    match = tokenRe.exec(text);
  }

  if (lastIdx < text.length) {
    // 清理残余不成对的双星号，避免模型偶发漏写闭合 `**` 时污染阅读观感
    const tail = text.slice(lastIdx).replace(/\*\*/g, '');
    if (tail) nodes.push(tail);
  }

  return nodes;
}

/** 块级 AST 轻量节点定义 */
type MdBlock =
  | { type: 'heading'; level: number; text: string }
  | { type: 'ul'; items: string[] }
  | { type: 'ol'; items: string[] }
  | { type: 'quote'; lines: string[] }
  | { type: 'hr' }
  | { type: 'p'; lines: string[] };

/** 将完整文本拆分为结构化块级节点 */
function parseBlocks(content: string): MdBlock[] {
  const lines = content.replace(/\r\n/g, '\n').split('\n');
  const blocks: MdBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const rawLine = lines[i];
    const trimmed = rawLine.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    // 分隔线
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push({ type: 'hr' });
      i += 1;
      continue;
    }

    // 标题（# ~ ####）
    const hMatch = trimmed.match(/^(#{1,4})\s+(.+)$/);
    if (hMatch) {
      blocks.push({ type: 'heading', level: hMatch[1].length, text: hMatch[2].trim() });
      i += 1;
      continue;
    }

    // 引用块（> ...）
    if (trimmed.startsWith('>')) {
      const qLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith('>')) {
        qLines.push(lines[i].trim().replace(/^>\s?/, ''));
        i += 1;
      }
      blocks.push({ type: 'quote', lines: qLines });
      continue;
    }

    // 无序列表（- / * / •）
    if (/^([-*•])\s+(.+)$/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length) {
        const m = lines[i].trim().match(/^([-*•])\s+(.+)$/);
        if (!m) break;
        items.push(m[2].trim());
        i += 1;
      }
      blocks.push({ type: 'ul', items });
      continue;
    }

    // 有序列表（1. / 2. / 1、）
    if (/^\d+[.、)]\s+(.+)$/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length) {
        const m = lines[i].trim().match(/^\d+[.、)]\s+(.+)$/);
        if (!m) break;
        items.push(m[1].trim());
        i += 1;
      }
      blocks.push({ type: 'ol', items });
      continue;
    }

    // 普通段落：合并相邻普通文本行
    const pLines: string[] = [];
    while (i < lines.length) {
      const cur = lines[i].trim();
      if (
        !cur ||
        /^#{1,4}\s+/.test(cur) ||
        cur.startsWith('>') ||
        /^([-*•])\s+/.test(cur) ||
        /^\d+[.、)]\s+/.test(cur) ||
        /^(-{3,}|\*{3,}|_{3,})$/.test(cur)
      ) {
        break;
      }
      pLines.push(cur);
      i += 1;
    }
    if (pLines.length > 0) {
      blocks.push({ type: 'p', lines: pLines });
    }
  }

  return blocks;
}

export function AiMarkdown({ content, streaming = false }: AiMarkdownProps) {
  const blocks = parseBlocks(content);
  if (blocks.length === 0) {
    return null;
  }

  return (
    <div className="ai-md">
      {blocks.map((block, idx) => {
        const isLastBlock = idx === blocks.length - 1;
        const cursor = streaming && isLastBlock ? <span className="ai-cursor" /> : null;

        if (block.type === 'hr') {
          return <hr key={idx} className="ai-md-hr" />;
        }

        if (block.type === 'heading') {
          return (
            <div key={idx} className={`ai-md-h h${block.level}`}>
              {renderInline(block.text, streaming && isLastBlock)}
              {cursor}
            </div>
          );
        }

        if (block.type === 'quote') {
          return (
            <blockquote key={idx} className="ai-md-quote">
              {block.lines.map((line, li) => (
                <React.Fragment key={li}>
                  {li > 0 && <br />}
                  {renderInline(line, streaming && isLastBlock && li === block.lines.length - 1)}
                </React.Fragment>
              ))}
              {cursor}
            </blockquote>
          );
        }

        if (block.type === 'ul') {
          return (
            <ul key={idx} className="ai-md-ul">
              {block.items.map((item, li) => {
                const isLastItem = isLastBlock && li === block.items.length - 1;
                return (
                  <li key={li}>
                    {renderInline(item, streaming && isLastItem)}
                    {streaming && isLastItem && <span className="ai-cursor" />}
                  </li>
                );
              })}
            </ul>
          );
        }

        if (block.type === 'ol') {
          return (
            <ol key={idx} className="ai-md-ol">
              {block.items.map((item, li) => {
                const isLastItem = isLastBlock && li === block.items.length - 1;
                return (
                  <li key={li}>
                    {renderInline(item, streaming && isLastItem)}
                    {streaming && isLastItem && <span className="ai-cursor" />}
                  </li>
                );
              })}
            </ol>
          );
        }

        return (
          <p key={idx} className="ai-md-p">
            {block.lines.map((line, li) => (
              <React.Fragment key={li}>
                {li > 0 && <br />}
                {renderInline(line, streaming && isLastBlock && li === block.lines.length - 1)}
              </React.Fragment>
            ))}
            {cursor}
          </p>
        );
      })}
    </div>
  );
}
