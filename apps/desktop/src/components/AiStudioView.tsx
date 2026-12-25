/**
 * =============================================================================
 * Phase 3：全满屏双栏 AI 音乐顾问工作室（AiStudioView）
 * 核心体验与工程能力：
 *   1. 左侧多轮历史对话栏：自动同步数据库 `ai_conversations`，支持新建、切换与删除；
 *   2. 右侧沉浸选歌舞台：空态呈现 2×3 场景灵感卡片，零空洞；对话态支持真 SSE 流式打字机回复；
 *   3. 对话内嵌可播高清曲目墙：每轮回复直接附带后端召回的真实高清歌曲，支持单曲点播、
 *      「播放全部」以及「存为新歌单」一键落地至个人歌单库！
 * =============================================================================
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  CloudRain,
  Coffee,
  Disc3,
  FolderPlus,
  Heart,
  Headphones,
  Loader2,
  MessageSquare,
  Moon,
  Play,
  Plus,
  Send,
  Sparkles,
  Square,
  Sun,
  Trash2,
  User,
} from 'lucide-react';
import {
  api,
  ApiError,
  type AiChatMessage,
  type AiConversationSummary,
  type Track,
  type UserProfile,
} from '../lib/api';

interface AiStudioViewProps {
  user: UserProfile | null;
  currentTrackId?: string;
  playing: boolean;
  favIdSet: Set<string>;
  onPlayList: (tracks: Track[], index: number) => void;
  onSearchKeyword: (keyword: string) => void;
  onToggleFavorite: (track: Track) => void;
  onOpenAddMenu: (e: React.MouseEvent, track: Track) => void;
  onRefreshPlaylists: () => Promise<void>;
  onOpenAuth: () => void;
  onNotify: (msg: string) => void;
}

/** 欢迎态 6 张场景灵感卡（覆盖最真实的听歌需求，视觉饱满） */
const INSPIRATION_CARDS = [
  {
    icon: Sparkles,
    title: '按我的听歌口味推荐',
    desc: '结合我最近的播放记录与红心偏好',
    prompt: '根据我最近的听歌口味和常听风格，挑几首耐听的歌',
  },
  {
    icon: CloudRain,
    title: '雨夜开车兜风',
    desc: '复古合成器、微醺与松弛鼓点',
    prompt: '雨夜一个人开车兜风，想要温柔松弛、带点浪漫微醺氛围的歌',
  },
  {
    icon: Moon,
    title: '深夜沉浸专注',
    desc: '克制钢琴与通透器乐，进入心流',
    prompt: '深夜专注工作学习，来几首安静不抢戏的钢琴与纯音乐',
  },
  {
    icon: Headphones,
    title: '复古 R&B 律动',
    desc: '丝绒和声与百听不腻的切分节奏',
    prompt: '想听节奏松弛、高级耐听的复古 R&B 和灵魂乐',
  },
  {
    icon: Coffee,
    title: '放松治愈时刻',
    desc: '干净吉他与温柔低语，抚平情绪',
    prompt: '今天有点累，推荐几首安静治愈、适合放松听的歌',
  },
  {
    icon: Sun,
    title: '唤醒清晨能量',
    desc: '明快节拍与干脆利落的推进感',
    prompt: '早晨出发或者运动健身，来几首节奏明快提神的歌',
  },
];

/** 音质内联描边标签样式 */
function qualityInlineClass(label: string): string {
  if (label.includes('母带') || label.includes('Hi-Res')) return 'q-tag hi';
  if (label.includes('无损')) return 'q-tag sq';
  return 'q-tag';
}

export function AiStudioView({
  user,
  currentTrackId,
  playing,
  favIdSet,
  onPlayList,
  onSearchKeyword,
  onToggleFavorite,
  onOpenAddMenu,
  onRefreshPlaylists,
  onOpenAuth,
  onNotify,
}: AiStudioViewProps) {
  const [conversations, setConversations] = useState<AiConversationSummary[]>([]);
  const [activeConvId, setActiveConvId] = useState<string | null>(null);
  const [messages, setMessages] = useState<AiChatMessage[]>([]);
  const [input, setInput] = useState('');
  const [streaming, setStreaming] = useState(false);
  const [loadingTracksMsgId, setLoadingTracksMsgId] = useState<number | null>(null);
  const [savingPlaylistMsgId, setSavingPlaylistMsgId] = useState<number | null>(null);

  const abortRef = useRef<AbortController | null>(null);
  const scrollBottomRef = useRef<HTMLDivElement | null>(null);

  /** 拉取已登录用户的历史会话列表 */
  const loadConversations = useCallback(async () => {
    if (!user) {
      setConversations([]);
      return;
    }
    try {
      const res = await api.ai.listConversations();
      if (res.data) setConversations(res.data);
    } catch {
      /* 忽略网络波动 */
    }
  }, [user]);

  useEffect(() => {
    loadConversations();
    if (!user) {
      setActiveConvId(null);
    }
  }, [user, loadConversations]);

  // 消息更新时自动平滑滚到底部
  useEffect(() => {
    scrollBottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [messages, streaming]);

  // 卸载时中止未完成的流
  useEffect(() => {
    return () => {
      abortRef.current?.abort();
    };
  }, []);

  /** 切换并加载某条历史对话的完整多轮消息与推荐曲目 */
  const handleSelectConversation = async (convId: string) => {
    if (streaming) abortRef.current?.abort();
    setActiveConvId(convId);
    try {
      const res = await api.ai.getMessages(convId);
      if (res.data) setMessages(res.data);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '加载对话记录失败');
    }
  };

  /** 开启一段全新空白对话 */
  const handleNewChat = () => {
    if (streaming) abortRef.current?.abort();
    setStreaming(false);
    setLoadingTracksMsgId(null);
    setActiveConvId(null);
    setMessages([]);
  };

  /** 删除指定历史对话 */
  const handleDeleteConversation = async (e: React.MouseEvent, convId: string) => {
    e.stopPropagation();
    try {
      await api.ai.deleteConversation(convId);
      setConversations((prev) => prev.filter((c) => c.id !== convId));
      if (activeConvId === convId) {
        setActiveConvId(null);
        setMessages([]);
      }
      onNotify('已删除对话记录');
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '删除对话失败');
    }
  };

  /** 一键把本轮 AI 推荐曲目真正存成个人数据库里的自建歌单 */
  const handleSaveAsPlaylist = async (msg: AiChatMessage) => {
    if (!user) {
      onNotify('登录后即可将 AI 推荐一键存为个人歌单');
      onOpenAuth();
      return;
    }
    if (!msg.tracks.length) return;
    setSavingPlaylistMsgId(msg.id);
    try {
      const activeTitle =
        conversations.find((c) => c.id === activeConvId)?.title ||
        msg.keywords.slice(0, 2).join(' · ') ||
        'AI 精选歌单';
      const plName = `AI 精选 · ${activeTitle}`.slice(0, 32);
      const created = await api.playlists.create({
        name: plName,
        description: msg.content.slice(0, 80),
      });
      if (created.data) {
        for (const t of msg.tracks) {
          await api.playlists.addTrack(created.data.id, t);
        }
        await onRefreshPlaylists();
        onNotify(`已为你创建歌单《${created.data.name}》（共 ${msg.tracks.length} 首）`);
      }
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : '保存歌单失败');
    } finally {
      setSavingPlaylistMsgId(null);
    }
  };

  /** 发送一轮消息并消费真 SSE 流式回复 */
  const sendMessage = async (customPrompt?: string) => {
    const prompt = (customPrompt ?? input).trim();
    if (!prompt || streaming) return;

    if (customPrompt === undefined) setInput('');
    const tempUserId = Date.now();
    const tempAssistantId = tempUserId + 1;
    const nowIso = new Date().toISOString();

    const userMsg: AiChatMessage = {
      id: tempUserId,
      conversation_id: activeConvId || '',
      role: 'user',
      content: prompt,
      keywords: [],
      tracks: [],
      created_at: nowIso,
    };
    const assistantStub: AiChatMessage = {
      id: tempAssistantId,
      conversation_id: activeConvId || '',
      role: 'assistant',
      content: '',
      keywords: [],
      tracks: [],
      created_at: nowIso,
    };

    setMessages((prev) => [...prev, userMsg, assistantStub]);
    setStreaming(true);
    setLoadingTracksMsgId(tempAssistantId);

    const controller = new AbortController();
    abortRef.current = controller;
    let resolvedConvId = activeConvId;

    try {
      await api.ai.chatStream(
        { prompt, conversation_id: activeConvId },
        {
          onMeta: (meta) => {
            if (meta.conversation_id) {
              resolvedConvId = meta.conversation_id;
              setActiveConvId(meta.conversation_id);
            }
          },
          onDelta: (chunk) => {
            setMessages((prev) =>
              prev.map((m) => (m.id === tempAssistantId ? { ...m, content: m.content + chunk } : m)),
            );
          },
          onTracks: (payload) => {
            setLoadingTracksMsgId(null);
            setMessages((prev) =>
              prev.map((m) =>
                m.id === tempAssistantId
                  ? { ...m, keywords: payload.keywords || [], tracks: payload.tracks || [] }
                  : m,
              ),
            );
          },
          onDone: (done) => {
            if (done.conversation_id) {
              resolvedConvId = done.conversation_id;
              setActiveConvId(done.conversation_id);
            }
          },
        },
        controller.signal,
      );

      if (user && resolvedConvId) {
        loadConversations();
      }
    } catch (err) {
      if ((err as Error).name !== 'AbortError') {
        const msg = err instanceof ApiError ? err.message : '暂时无法连接 AI 推荐服务，请稍后再试';
        onNotify(msg);
        setMessages((prev) =>
          prev.map((m) =>
            m.id === tempAssistantId && !m.content ? { ...m, content: `抱歉，${msg}` } : m,
          ),
        );
      }
    } finally {
      setStreaming(false);
      setLoadingTracksMsgId(null);
      abortRef.current = null;
    }
  };

  return (
    <div className="ai-studio">
      {/* 左侧历史对话管理栏 */}
      <aside className="ai-sidebar">
        <button className="btn-primary ai-new-btn" onClick={handleNewChat}>
          <Plus size={15} />
          开启新对话
        </button>

        <div className="ai-conv-scroll">
          {user ? (
            conversations.length > 0 ? (
              <div className="ai-conv-list">
                <div className="ai-conv-label">历史对话</div>
                {conversations.map((conv) => (
                  <div
                    key={conv.id}
                    className={`ai-conv-item ${activeConvId === conv.id ? 'active' : ''}`}
                    onClick={() => handleSelectConversation(conv.id)}
                  >
                    <MessageSquare size={14} className="muted-icon" style={{ flexShrink: 0 }} />
                    <span className="ai-conv-title">{conv.title}</span>
                    <button
                      className="ai-conv-del"
                      title="删除对话"
                      onClick={(e) => handleDeleteConversation(e, conv.id)}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                ))}
              </div>
            ) : (
              <div className="ai-conv-empty">你的选歌对话会自动保存在这里，随时回顾与续聊。</div>
            )
          ) : (
            <div className="ai-conv-guest">
              <div className="ai-conv-empty">登录后可云端保存对话记录，并结合你的真实听歌记录做个性化选歌。</div>
              <button className="btn-soft" style={{ width: '100%', justifyContent: 'center' }} onClick={onOpenAuth}>
                登录开启记忆
              </button>
            </div>
          )}
        </div>

        {user && (
          <div className="ai-taste-pill">
            <Sparkles size={13} />
            <span>已结合你的近期听歌偏好</span>
          </div>
        )}
      </aside>

      {/* 右侧沉浸对话与选歌主舞台 */}
      <div className="ai-main">
        <div className="ai-messages-scroll">
          {messages.length === 0 ? (
            <div className="ai-welcome">
              <div className="ai-welcome-head">
                <div className="ai-welcome-icon">
                  <Sparkles size={24} />
                </div>
                <h1 className="ai-welcome-title">今天想听点什么？</h1>
                <p className="ai-welcome-sub">
                  告诉我你的心情、正在做的事或喜欢的氛围，直接为你挑好可一秒播放的高清曲目。
                </p>
              </div>

              <div className="ai-scene-grid">
                {INSPIRATION_CARDS.map((card) => {
                  const Icon = card.icon;
                  return (
                    <button
                      key={card.title}
                      className="ai-scene-card"
                      onClick={() => sendMessage(card.prompt)}
                    >
                      <div className="ai-scene-icon">
                        <Icon size={18} />
                      </div>
                      <div className="ai-scene-title">{card.title}</div>
                      <div className="ai-scene-desc">{card.desc}</div>
                    </button>
                  );
                })}
              </div>
            </div>
          ) : (
            <div className="ai-thread">
              {messages.map((msg) => {
                const isUser = msg.role === 'user';
                const isThisStreaming = streaming && loadingTracksMsgId === msg.id;
                return (
                  <div key={msg.id} className={`ai-msg-row ${isUser ? 'user' : 'assistant'}`}>
                    <div className={`ai-avatar ${isUser ? 'user' : 'bot'}`}>
                      {isUser ? <User size={15} /> : <Sparkles size={15} />}
                    </div>

                    <div className="ai-msg-body">
                      <div className={`ai-bubble ${isUser ? 'user' : 'assistant'}`}>
                        {msg.content || (isThisStreaming ? '正在为你构思歌单...' : '')}
                        {isThisStreaming && <span className="ai-cursor" />}
                      </div>

                      {/* 正在召回高清曲目时的轻提示 */}
                      {!isUser && loadingTracksMsgId === msg.id && msg.content && (
                        <div className="ai-fetching-tracks">
                          <Loader2 size={13} className="spin" />
                          <span>正在匹配高解析曲目...</span>
                        </div>
                      )}

                      {/* 内嵌可立即播放的真实高清推荐曲目卡片组 */}
                      {!isUser && msg.tracks.length > 0 && (
                        <div className="ai-track-pack">
                          <div className="ai-pack-head">
                            <span className="ai-pack-title">为你挑选了 {msg.tracks.length} 首歌曲</span>
                            <div className="ai-pack-ops">
                              <button
                                className="btn-primary sm"
                                onClick={() => onPlayList(msg.tracks, 0)}
                              >
                                <Play size={13} fill="currentColor" />
                                播放全部
                              </button>
                              <button
                                className="btn-soft sm"
                                disabled={savingPlaylistMsgId === msg.id}
                                onClick={() => handleSaveAsPlaylist(msg)}
                              >
                                {savingPlaylistMsgId === msg.id ? (
                                  <Loader2 size={13} className="spin" />
                                ) : (
                                  <FolderPlus size={13} />
                                )}
                                存为新歌单
                              </button>
                            </div>
                          </div>

                          <div className="ai-pack-grid">
                            {msg.tracks.map((track, idx) => {
                              const isCur = currentTrackId === track.id;
                              const isFav = favIdSet.has(track.id);
                              return (
                                <div
                                  key={track.id}
                                  className={`quick-card ${isCur ? 'active' : ''}`}
                                  onClick={() => onPlayList(msg.tracks, idx)}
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
                                        <Play size={14} fill="currentColor" />
                                      )}
                                    </div>
                                  </div>

                                  <div className="quick-info">
                                    <div className="t-name">{track.title}</div>
                                    <div className="quick-meta">
                                      <span className={qualityInlineClass(track.quality_label)}>
                                        {track.quality_label}
                                      </span>
                                      <span className="t-sub">{track.artists}</span>
                                    </div>
                                  </div>

                                  <div className="quick-actions" onClick={(e) => e.stopPropagation()}>
                                    <button
                                      className="icon-btn"
                                      title="加入歌单"
                                      onClick={(e) => onOpenAddMenu(e, track)}
                                    >
                                      <Plus size={15} />
                                    </button>
                                    <button
                                      className={`icon-btn ${isFav ? 'faved' : ''}`}
                                      title={isFav ? '取消喜欢' : '喜欢'}
                                      onClick={() => onToggleFavorite(track)}
                                    >
                                      <Heart size={15} fill={isFav ? 'currentColor' : 'none'} />
                                    </button>
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        </div>
                      )}

                      {/* 灵感延伸检索胶囊 */}
                      {!isUser && msg.keywords.length > 0 && (
                        <div className="ai-kw-row">
                          <span className="ai-kw-label">延伸搜索：</span>
                          {msg.keywords.map((kw) => (
                            <button key={kw} className="ai-kw-chip" onClick={() => onSearchKeyword(kw)}>
                              {kw}
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
              <div ref={scrollBottomRef} />
            </div>
          )}
        </div>

        {/* 底部吸底对话输入栏 */}
        <form
          className="ai-composer"
          onSubmit={(e) => {
            e.preventDefault();
            sendMessage();
          }}
        >
          <input
            value={input}
            onChange={(e) => setInput(e.target.value)}
            placeholder="聊聊你此刻想听的音乐，或接着追问：再安静一点 / 换几首英文歌..."
            disabled={streaming}
          />
          {streaming ? (
            <button
              type="button"
              className="ai-send-btn stop"
              onClick={() => abortRef.current?.abort()}
              title="停止生成"
            >
              <Square size={14} fill="currentColor" />
            </button>
          ) : (
            <button type="submit" className="ai-send-btn" disabled={!input.trim()} title="发送">
              <Send size={15} />
            </button>
          )}
        </form>
      </div>
    </div>
  );
}
