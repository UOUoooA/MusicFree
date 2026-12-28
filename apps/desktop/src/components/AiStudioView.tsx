/**
 * =============================================================================
 * Phase 3：真实大模型 BYOK 双栏 AI 音乐顾问工作室（AiStudioView）
 * 核心原则：
 *   - 彻底告别假装聪明的规则 Mock！未配置模型时清晰提示并一键引导前往配置；
 *   - 支持用户配置任意 OpenAI 兼容模型（DeepSeek / OpenAI / 通义千问 / Kimi / Ollama 等）；
 *   - 真实上游逐 Token SSE 流式渲染 + 多轮记忆落库 + 听歌画像注入 + 一键存歌单。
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
  KeyRound,
  Loader2,
  MessageSquare,
  Moon,
  Play,
  Plus,
  Send,
  Settings2,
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
  type AiServerStatus,
  type Track,
  type UserProfile,
} from '../lib/api';
import {
  getProviderDisplayName,
  isUserAiConfigReady,
  loadUserAiConfig,
  type UserAiConfig,
} from '../lib/aiConfig';
import { AiConfigModal } from './AiConfigModal';
import { AiMarkdown } from './AiMarkdown';
import { ArtistLinks } from './ArtistLinks';
import { DownloadTrackButton } from './DownloadTrackButton';

interface AiStudioViewProps {
  user: UserProfile | null;
  currentTrackId?: string;
  playing: boolean;
  favIdSet: Set<string>;
  downloadingIds: Set<string>;
  downloadedIds: Set<string>;
  onPlayList: (tracks: Track[], index: number) => void;
  onSearchKeyword: (keyword: string) => void;
  onOpenArtist: (name: string) => void;
  onToggleFavorite: (track: Track) => void;
  onOpenAddMenu: (e: React.MouseEvent, track: Track) => void;
  onDownloadTrack: (track: Track) => void;
  onRefreshPlaylists: () => Promise<void>;
  onOpenAuth: () => void;
  onNotify: (msg: string) => void;
}

/** 欢迎态 6 张场景灵感卡 */
const INSPIRATION_CARDS = [
  {
    icon: Sparkles,
    title: '按我的听歌口味推荐',
    desc: '结合我最近的播放记录与红心偏好',
    prompt: '根据我最近的听歌口味和常听风格，挑几首耐听的歌，并说说推荐理由',
  },
  {
    icon: Headphones,
    title: '我想听说唱',
    desc: '中文说唱、旋律说唱或欧美黄金 Hip-Hop',
    prompt: '我想听说唱，帮我推荐几首制作精良、氛围和韵脚都很顶的代表作',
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
  downloadingIds,
  downloadedIds,
  onPlayList,
  onSearchKeyword,
  onOpenArtist,
  onToggleFavorite,
  onOpenAddMenu,
  onDownloadTrack,
  onRefreshPlaylists,
  onOpenAuth,
  onNotify,
}: AiStudioViewProps) {
  const [conversations, setConversations] = useState<AiConversationSummary[]>([]);
  const [activeConvId, setActiveConvId] = useState<string | null>(null);
  const [messages, setMessages] = useState<AiChatMessage[]>([]);
  const [input, setInput] = useState('');

  // BYOK 本地配置 + 服务端默认模型状态
  const [userAiConfig, setUserAiConfig] = useState<UserAiConfig | null>(() => loadUserAiConfig());
  const [serverStatus, setServerStatus] = useState<AiServerStatus | null>(null);
  const [configOpen, setConfigOpen] = useState(false);

  const [streaming, setStreaming] = useState(false);
  const [streamingMsgId, setStreamingMsgId] = useState<number | null>(null);
  const [agentStatus, setAgentStatus] = useState<{ msgId: number; phase: string; label: string } | null>(null);
  const [savingPlaylistMsgId, setSavingPlaylistMsgId] = useState<number | null>(null);

  const abortRef = useRef<AbortController | null>(null);
  const scrollBottomRef = useRef<HTMLDivElement | null>(null);

  const hasLocalConfig = isUserAiConfigReady(userAiConfig);
  const hasAnyModelReady = hasLocalConfig || Boolean(serverStatus?.server_configured);

  /** 检测服务端是否预置了默认模型 */
  useEffect(() => {
    api.ai
      .status()
      .then((res) => {
        if (res.data) setServerStatus(res.data);
      })
      .catch(() => {
        /* 保持静默 */
      });
  }, []);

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
    if (!user) setActiveConvId(null);
  }, [user, loadConversations]);

  useEffect(() => {
    scrollBottomRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [messages, streaming]);

  useEffect(() => {
    return () => {
      abortRef.current?.abort();
    };
  }, []);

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

  const handleNewChat = () => {
    if (streaming) abortRef.current?.abort();
    setStreaming(false);
    setStreamingMsgId(null);
    setAgentStatus(null);
    setActiveConvId(null);
    setMessages([]);
  };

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

  /** 发送一轮真实大模型流式对话（未配置时直接引导弹出配置窗口，绝不发假回复） */
  const sendMessage = async (customPrompt?: string) => {
    const prompt = (customPrompt ?? input).trim();
    if (!prompt || streaming) return;

    if (!hasAnyModelReady) {
      onNotify('请先配置你的 AI 模型 API 后再开始真实对话');
      setConfigOpen(true);
      return;
    }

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
    setStreamingMsgId(tempAssistantId);
    setAgentStatus(null);

    const controller = new AbortController();
    abortRef.current = controller;
    let resolvedConvId = activeConvId;

    const llmPayload =
      hasLocalConfig && userAiConfig
        ? {
            base_url: userAiConfig.baseUrl,
            api_key: userAiConfig.apiKey,
            model: userAiConfig.model,
          }
        : undefined;

    try {
      await api.ai.chatStream(
        {
          prompt,
          conversation_id: activeConvId,
          llm_config: llmPayload,
        },
        {
          onMeta: (meta) => {
            if (meta.conversation_id) {
              resolvedConvId = meta.conversation_id;
              setActiveConvId(meta.conversation_id);
            }
          },
          onDelta: (chunk) => {
            setAgentStatus((cur) => (cur && cur.phase !== 'fetching_tracks' ? null : cur));
            setMessages((prev) =>
              prev.map((m) => (m.id === tempAssistantId ? { ...m, content: m.content + chunk } : m)),
            );
          },
          onStatus: (st) => {
            const fallbackLabel =
              st.phase === 'fetching_tracks'
                ? '正在为你匹配可播放的高清曲目…'
                : '正在检索真实曲库…';
            setAgentStatus({
              msgId: tempAssistantId,
              phase: st.phase,
              label: st.label || fallbackLabel,
            });
          },
          onTracks: (payload) => {
            setAgentStatus(null);
            setMessages((prev) =>
              prev.map((m) =>
                m.id === tempAssistantId
                  ? { ...m, keywords: payload.keywords || [], tracks: payload.tracks || [] }
                  : m,
              ),
            );
          },
          onError: (err) => {
            onNotify(err.message);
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
        if (err instanceof ApiError && err.code === 41201) {
          // 未配置模型：撤回空白占位消息并自动弹出配置面板
          setMessages((prev) => prev.filter((m) => m.id !== tempUserId && m.id !== tempAssistantId));
          onNotify('请先配置你的 AI 模型 API');
          setConfigOpen(true);
        } else {
          const msg = err instanceof ApiError ? err.message : '连接大模型服务失败，请检查网络或 API 配置';
          onNotify(msg);
          setMessages((prev) =>
            prev.map((m) =>
              m.id === tempAssistantId && !m.content ? { ...m, content: `请求未成功：${msg}` } : m,
            ),
          );
        }
      }
    } finally {
      setStreaming(false);
      setStreamingMsgId(null);
      setAgentStatus(null);
      abortRef.current = null;
    }
  };

  const activeModelLabel =
    hasLocalConfig && userAiConfig
      ? `${getProviderDisplayName(userAiConfig.providerId)} · ${userAiConfig.model}`
      : serverStatus?.server_configured
        ? `默认模型 · ${serverStatus.default_model || '已就绪'}`
        : null;

  return (
    <div className="ai-studio">
      {/* BYOK 模型配置弹窗 */}
      <AiConfigModal
        open={configOpen}
        initialConfig={userAiConfig}
        onClose={() => setConfigOpen(false)}
        onSaved={(cfg) => {
          setUserAiConfig(cfg);
          onNotify(cfg ? `已启用 ${getProviderDisplayName(cfg.providerId)} (${cfg.model})` : '已清除本机 AI 配置');
        }}
      />

      {/* 左侧历史对话栏 + 底部模型配置状态卡 */}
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
              <div className="ai-conv-empty">登录后可保存对话历史，并结合你的听歌记录进行个性化推荐。</div>
              <button className="btn-soft" style={{ width: '100%', justifyContent: 'center' }} onClick={onOpenAuth}>
                登录开启记忆
              </button>
            </div>
          )}
        </div>

        {/* 左侧底部：当前接入的真实模型卡片 / 去配置入口 */}
        <button
          className={`ai-model-card ${hasAnyModelReady ? 'ready' : 'unconfigured'}`}
          onClick={() => setConfigOpen(true)}
          title="配置或切换你的 AI 模型 API"
        >
          <div className="ai-model-row">
            <span className={`ai-model-dot ${hasAnyModelReady ? 'on' : ''}`} />
            <span className="ai-model-state">{hasAnyModelReady ? '模型已连接' : '未配置模型 API'}</span>
            <Settings2 size={14} className="muted-icon" style={{ marginLeft: 'auto' }} />
          </div>
          <div className="ai-model-sub">
            {activeModelLabel || '点击配置 DeepSeek / OpenAI 等'}
          </div>
        </button>
      </aside>

      {/* 右侧沉浸对话与选歌主舞台 */}
      <div className="ai-main">
        <div className="ai-messages-scroll">
          {messages.length === 0 ? (
            <div className="ai-welcome">
              {/* 未配置模型时，在顶部给出清晰醒目、零敷衍的引导条 */}
              {!hasAnyModelReady && (
                <div className="ai-setup-banner">
                  <div className="ai-setup-left">
                    <div className="ai-setup-icon">
                      <KeyRound size={18} />
                    </div>
                    <div>
                      <div className="ai-setup-title">先接入你自己的 AI 模型，再开启真实对话</div>
                      <div className="ai-setup-desc">
                        支持 DeepSeek、OpenAI、通义千问、Kimi、硅基流动及本机 Ollama，密钥仅保存在你本机。
                      </div>
                    </div>
                  </div>
                  <button className="btn-primary lg" onClick={() => setConfigOpen(true)}>
                    前往配置 API
                  </button>
                </div>
              )}

              <div className="ai-welcome-head">
                <div className="ai-welcome-icon">
                  <Sparkles size={24} />
                </div>
                <h1 className="ai-welcome-title">今天想听点什么？</h1>
                <p className="ai-welcome-sub">
                  聊心情、甩一句歌词找原曲、查歌手专辑，或让我直接为你挑好一组能立刻播放的无损歌单。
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
                const isThisStreaming = streaming && streamingMsgId === msg.id;
                const activeStatus = agentStatus && agentStatus.msgId === msg.id ? agentStatus : null;
                const isFetchingTracks = activeStatus?.phase === 'fetching_tracks';
                return (
                  <div key={msg.id} className={`ai-msg-row ${isUser ? 'user' : 'assistant'}`}>
                    <div className={`ai-avatar ${isUser ? 'user' : 'bot'}`}>
                      {isUser ? <User size={15} /> : <Sparkles size={15} />}
                    </div>

                    <div className="ai-msg-body">
                      {/* 若 Agent 正在执行工具检索且尚未输出正文，直接呈现优雅的实时行动状态 */}
                      {!isUser && activeStatus && !msg.content ? (
                        <div className="ai-agent-status-pill">
                          <Loader2 size={13} className="spin" />
                          <span>{activeStatus.label}</span>
                        </div>
                      ) : (
                        <div className={`ai-bubble ${isUser ? 'user' : 'assistant'}`}>
                          {isUser ? (
                            msg.content
                          ) : msg.content ? (
                            <AiMarkdown content={msg.content} streaming={isThisStreaming && !isFetchingTracks} />
                          ) : isThisStreaming ? (
                            <span className="ai-thinking">
                              正在思考
                              <span className="ai-cursor" />
                            </span>
                          ) : null}
                        </div>
                      )}

                      {!isUser && activeStatus && msg.content && (
                        <div className="ai-fetching-tracks">
                          <Loader2 size={13} className="spin" />
                          <span>{activeStatus.label}</span>
                        </div>
                      )}

                      {!isUser && msg.tracks.length > 0 && (
                        <div className="ai-track-pack">
                          <div className="ai-pack-head">
                            <span className="ai-pack-title">为你匹配了 {msg.tracks.length} 首歌曲</span>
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
            placeholder={
              hasAnyModelReady
                ? '聊聊想听的音乐、直接粘贴一句歌词找原曲，或接着追问...'
                : '请先点击左侧或上方「前往配置 API」接入你的大模型...'
            }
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
