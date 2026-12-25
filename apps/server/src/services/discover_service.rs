// =============================================================================
// 发现页画廊聚合服务（discover_service）
// 职责：
//   - 通过多源异步引擎并发拉取真实高清专辑封面与可播曲目，组装首页三层唱片画廊：
//       1) 首排 5 张竖版高清氛围推荐卡（Hero Cards）；
//       2) 中排 6 张 1:1 唱片歌单墙（支持 batch 0/1/2「换一批」轮换）；
//       3) 下排 10 首高密度带封面热歌速听（Quick Picks）；
//   - 聚合结果写入 Redis/Moka 缓存 30 分钟，首屏开启即毫秒级秒出，零假数据。
// =============================================================================

use std::collections::{HashMap, HashSet};

use musicfree_types::{DiscoverAlbumShelf, DiscoverHeroCard, DiscoverPayload, MusicSource, Track};
use tokio::task::JoinSet;

use crate::state::AppState;

/// 发现页单个策展主题的静态种子配置
struct HeroSeed {
    id: &'static str,
    badge: &'static str,
    title: &'static str,
    subtitle: &'static str,
    query: &'static str,
    accent: &'static str,
}

/// 发现页唱片墙单张卡片的静态种子配置
struct ShelfSeed {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    tag: &'static str,
    query: &'static str,
}

const HERO_SEEDS: [HeroSeed; 5] = [
    HeroSeed {
        id: "daily-master",
        badge: "每日推荐",
        title: "今日无损精选",
        subtitle: "从华语高解析母带开启声场",
        query: "孙燕姿",
        accent: "#312416",
    },
    HeroSeed {
        id: "private-roam",
        badge: "私人漫游",
        title: "灵魂律动漫游",
        subtitle: "R&B 温暖质感与松弛节拍",
        query: "方大同",
        accent: "#212633",
    },
    HeroSeed {
        id: "midnight-focus",
        badge: "深夜专注",
        title: "极简钢琴与器乐",
        subtitle: "编码、阅读与深夜独处氛围",
        query: "坂本龙一",
        accent: "#1e2624",
    },
    HeroSeed {
        id: "city-drift",
        badge: "都市微醺",
        title: "独立浪漫夜行",
        subtitle: "微醺合成器与柔软吉他声线",
        query: "告五人",
        accent: "#2e1f27",
    },
    HeroSeed {
        id: "cinema-sound",
        badge: "原声剧场",
        title: "电影原声与电子",
        subtitle: "辽阔动态声像与沉浸叙事",
        query: "RADWIMPS",
        accent: "#1c2431",
    },
];

const SHELF_BATCHES: [[ShelfSeed; 6]; 3] = [
    [
        ShelfSeed {
            id: "s0-eason",
            title: "陈奕迅 · 粤语黄金母带",
            subtitle: "叙事感男声与剧场弦乐",
            tag: "SQ 无损",
            query: "陈奕迅",
        },
        ShelfSeed {
            id: "s0-jj",
            title: "林俊杰 · 行走的录音棚",
            subtitle: "高动态流行人声典范",
            tag: "Hi-Res",
            query: "林俊杰",
        },
        ShelfSeed {
            id: "s0-faye",
            title: "王菲 · 空灵独立时代",
            subtitle: "迷幻英伦摇滚与华语殿堂",
            tag: "SQ 无损",
            query: "王菲",
        },
        ShelfSeed {
            id: "s0-david",
            title: "陶喆 · 黑色柳丁 R&B",
            subtitle: "华语节奏布鲁斯教科书",
            tag: "SQ 无损",
            query: "陶喆",
        },
        ShelfSeed {
            id: "s0-mao",
            title: "毛不易 · 深夜低语集",
            subtitle: "克制编曲里的细腻日常",
            tag: "SQ 无损",
            query: "毛不易",
        },
        ShelfSeed {
            id: "s0-daft",
            title: "Daft Punk · 太空电声",
            subtitle: "法国复古合成器与模拟律动",
            tag: "Hi-Res",
            query: "Daft Punk",
        },
    ],
    [
        ShelfSeed {
            id: "s1-jay",
            title: "周杰伦 · 经典时代精选",
            subtitle: "跨越二十年的华语流行记忆",
            tag: "SQ 无损",
            query: "周杰伦",
        },
        ShelfSeed {
            id: "s1-stefanie",
            title: "孙燕姿 · 清澈城市声线",
            subtitle: "青春里最通透的一抹明亮",
            tag: "SQ 无损",
            query: "孙燕姿",
        },
        ShelfSeed {
            id: "s1-coldplay",
            title: "Coldplay · 英伦星空",
            subtitle: "辽阔吉他混响与大合唱",
            tag: "Hi-Res",
            query: "Coldplay",
        },
        ShelfSeed {
            id: "s1-joker",
            title: "薛之谦 · 都市情感档案",
            subtitle: "深情钢琴与浓郁副歌张力",
            tag: "SQ 无损",
            query: "薛之谦",
        },
        ShelfSeed {
            id: "s1-hisashi",
            title: "久石让 · 交响映像馆",
            subtitle: "宫崎骏动画里的温暖弦乐",
            tag: "Hi-Res",
            query: "久石让",
        },
        ShelfSeed {
            id: "s1-sunset",
            title: "落日飞车 · 浪漫电子爵士",
            subtitle: "霓虹海风与复古合成器",
            tag: "SQ 无损",
            query: "落日飞车",
        },
    ],
    [
        ShelfSeed {
            id: "s2-lironghao",
            title: "李荣浩 · 极简吉他哲学",
            subtitle: "松弛节奏与一气呵成的编曲",
            tag: "SQ 无损",
            query: "李荣浩",
        },
        ShelfSeed {
            id: "s2-gem",
            title: "邓紫棋 · 高能现场原声",
            subtitle: "澎湃高音与现代电子摇滚",
            tag: "Hi-Res",
            query: "邓紫棋",
        },
        ShelfSeed {
            id: "s2-fish",
            title: "梁静茹 · 暖声陪伴精选",
            subtitle: "温柔叙事与治愈系华语情歌",
            tag: "SQ 无损",
            query: "梁静茹",
        },
        ShelfSeed {
            id: "s2-vae",
            title: "许嵩 · 词境与东方韵律",
            subtitle: "独立创作人的细腻词曲世界",
            tag: "SQ 无损",
            query: "许嵩",
        },
        ShelfSeed {
            id: "s2-billie",
            title: "Billie Eilish · 暗调低频",
            subtitle: "近场耳语人声与深邃贝斯",
            tag: "Hi-Res",
            query: "Billie Eilish",
        },
        ShelfSeed {
            id: "s2-taylor",
            title: "Taylor Swift · 叙事流行",
            subtitle: "民谣原声与现代流行制作",
            tag: "Hi-Res",
            query: "Taylor Swift",
        },
    ],
];

/// 判断曲目是否拥有有效高清封面 URL
fn has_valid_cover(track: &Track) -> bool {
    track
        .cover_url
        .as_deref()
        .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
}

/// 选取列表中最适合做展示封面的 URL（优先过滤掉空封面，且尽量避开已被前面卡片用过的封面）
fn pick_distinct_cover(tracks: &[Track], used_covers: &mut HashSet<String>) -> Option<String> {
    for track in tracks {
        if let Some(url) = track.cover_url.as_deref() {
            if (url.starts_with("http://") || url.starts_with("https://"))
                && !used_covers.contains(url)
            {
                used_covers.insert(url.to_string());
                return Some(url.to_string());
            }
        }
    }
    tracks
        .iter()
        .find(|t| has_valid_cover(t))
        .and_then(|t| t.cover_url.clone())
}

/// 拉取发现页三层真实唱片画廊数据（命中缓存直接返回，否则并发拉取并缓存 30 分钟）
pub async fn get_discover_feed(state: &AppState, raw_batch: u8) -> (DiscoverPayload, bool) {
    let batch = raw_batch % 3;
    let cache_key = format!("mf:discover:v1:b{batch}");

    // 1. 优先命中 Redis / Moka 缓存（<1ms 秒开）
    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(payload) = serde_json::from_str::<DiscoverPayload>(&cached) {
            return (payload, true);
        }
    }

    // 2. 缓存未命中：使用网易云 + QQ 音乐并发拉取真实曲目与高清封面（两源封面最稳定）
    let preferred_sources = [MusicSource::Netease, MusicSource::Qq];
    let shelf_seeds = &SHELF_BATCHES[batch as usize];

    // 收集去重后的全部查询词，合并为同一批并发请求，最大化压低首屏冷启动延迟
    let mut unique_queries: Vec<String> = Vec::new();
    for h in &HERO_SEEDS {
        if !unique_queries.iter().any(|q| q == h.query) {
            unique_queries.push(h.query.to_string());
        }
    }
    for s in shelf_seeds {
        if !unique_queries.iter().any(|q| q == s.query) {
            unique_queries.push(s.query.to_string());
        }
    }

    let mut join_set = JoinSet::new();
    for kw in unique_queries {
        let engine = state.engine.clone();
        join_set.spawn(async move {
            let res = engine.search(&kw, &preferred_sources, 6).await;
            (kw, res.tracks)
        });
    }

    let mut query_map: HashMap<String, Vec<Track>> = HashMap::new();
    while let Some(res) = join_set.join_next().await {
        if let Ok((kw, mut tracks)) = res {
            // 把带高清封面的曲目排在前面，提升视觉饱满度与播放成功率
            tracks.sort_by_key(|t| !has_valid_cover(t));
            query_map.insert(kw, tracks);
        }
    }

    let mut used_covers: HashSet<String> = HashSet::new();

    // 3. 组装首排 5 张竖版高清海报卡
    let hero_cards: Vec<DiscoverHeroCard> = HERO_SEEDS
        .iter()
        .map(|seed| {
            let tracks = query_map.get(seed.query).cloned().unwrap_or_default();
            let cover_url = pick_distinct_cover(&tracks, &mut used_covers);
            let dynamic_sub = tracks
                .first()
                .map(|t| format!("从《{}》开启 · {}", t.title, seed.subtitle))
                .unwrap_or_else(|| seed.subtitle.to_string());
            DiscoverHeroCard {
                id: seed.id.to_string(),
                badge: seed.badge.to_string(),
                title: seed.title.to_string(),
                subtitle: dynamic_sub,
                query: seed.query.to_string(),
                cover_url,
                accent: seed.accent.to_string(),
                tracks,
            }
        })
        .collect();

    // 4. 组装第二排 6 张 1:1 唱片歌单墙
    let shelves: Vec<DiscoverAlbumShelf> = shelf_seeds
        .iter()
        .map(|seed| {
            let tracks = query_map.get(seed.query).cloned().unwrap_or_default();
            let cover_url = pick_distinct_cover(&tracks, &mut used_covers);
            DiscoverAlbumShelf {
                id: seed.id.to_string(),
                title: seed.title.to_string(),
                subtitle: seed.subtitle.to_string(),
                tag: seed.tag.to_string(),
                query: seed.query.to_string(),
                cover_url,
                tracks,
            }
        })
        .collect();

    // 5. 组装第三排 10 首高密度热歌速听（跨主题轮询抽样 + 曲目去重 + 必须带高清封面）
    let mut quick_picks: Vec<Track> = Vec::with_capacity(10);
    let mut seen_track_ids: HashSet<String> = HashSet::new();
    let mut seen_titles: HashSet<String> = HashSet::new();

    for round in 0..4 {
        for shelf in &shelves {
            if quick_picks.len() >= 10 {
                break;
            }
            if let Some(track) = shelf.tracks.get(round) {
                let title_key = format!("{}|{}", track.title, track.artists);
                if has_valid_cover(track)
                    && seen_track_ids.insert(track.id.clone())
                    && seen_titles.insert(title_key)
                {
                    quick_picks.push(track.clone());
                }
            }
        }
        for hero in &hero_cards {
            if quick_picks.len() >= 10 {
                break;
            }
            if let Some(track) = hero.tracks.get(round) {
                let title_key = format!("{}|{}", track.title, track.artists);
                if has_valid_cover(track)
                    && seen_track_ids.insert(track.id.clone())
                    && seen_titles.insert(title_key)
                {
                    quick_picks.push(track.clone());
                }
            }
        }
    }

    let payload = DiscoverPayload {
        batch,
        hero_cards,
        shelves,
        quick_picks,
    };

    // 仅当确实拉到有效曲目时写入 30 分钟长缓存，避免短暂网络抖动把空结果缓存很久
    if !payload.quick_picks.is_empty() {
        if let Ok(serialized) = serde_json::to_string(&payload) {
            state.cache.set(&cache_key, &serialized, Some(1800)).await;
        }
    }

    (payload, false)
}
