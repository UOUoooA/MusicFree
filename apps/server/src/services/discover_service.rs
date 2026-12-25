// =============================================================================
// 发现页个性化推荐与多流派唱片画廊聚合引擎（discover_service）
// 核心升级：
//   1. 彻底告别写死首页：融合登录用户的「近 30 天播放统计 + 我喜欢/自建歌单曲库 + 近期 AI 对话兴趣」
//      （未登录游客也兼容读取本地收藏表），实时计算加权偏好歌手与 9 大流派亲和度；
//   2. 首排 5 张「为你推荐」竖版海报全动态编排：
//      - 卡 1：私人定制（锚定用户核心常听/收藏歌手，随日期与「换一换」动态轮换）
//      - 卡 2：口味延伸（基于流派亲和图谱推荐同频相似歌手，帮用户挖到对胃口的新声音）
//      - 卡 3：流派漫游（匹配次核心口味或近期 AI 聊过的流派，如说唱/独立/欧美）
//      - 卡 4：此刻氛围（按北京时间自动切换清晨/午后/黄昏/深夜主题池）
//      - 卡 5：新鲜发现（刻意跨出主偏好流派做破圈探索，避免信息茧房）
//   3. 精选唱片墙从原来的 3 组 18 张扩展到 8 批 48 张多流派精选大池，并结合用户画像做
//      个性化重排 + 每日种子洗牌，连点 8 次「换一批」都不重样；
//   4. 封面净化打分：自动压低电台节目/播客/翻唱杂乱封面权重，优先正版发行专辑高清封面；
//   5. 画像指纹二级缓存：缓存 Key 内嵌「用户画像指纹 + 日期 + 时段 + 双批次号」，平时毫秒级命中，
//      一旦用户收藏新歌、听完新歌手或聊完 AI 选歌，指纹立刻变化，首页马上跟着焕新！
// =============================================================================

use std::collections::{HashMap, HashSet};

use chrono::{Duration, Timelike, Utc};
use musicfree_types::{DiscoverAlbumShelf, DiscoverHeroCard, DiscoverPayload, MusicSource, Track};
use tokio::task::JoinSet;

use crate::repositories::{ai_repo, history_repo, playlist_repo};
use crate::state::AppState;

/// 精选唱片墙总批次数（48 张精选唱片 / 每批 6 张 = 8 批互不重复）
pub const TOTAL_SHELF_BATCHES: u8 = 8;

/// 九大音乐流派亲和簇，用于将用户的收藏/听歌记录精准映射到同好延伸推荐
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum GenreCluster {
    Mandopop,
    ChineseRnb,
    Indie,
    Cantopop,
    WesternPop,
    HipHop,
    Electronic,
    JpopOst,
    Instrumental,
}

impl GenreCluster {
    /// 流派面向用户的自然中文徽标
    fn badge(self) -> &'static str {
        match self {
            Self::Mandopop => "华语精选",
            Self::ChineseRnb => "灵魂律动",
            Self::Indie => "独立微醺",
            Self::Cantopop => "粤语黄金",
            Self::WesternPop => "欧美流行",
            Self::HipHop => "说唱律动",
            Self::Electronic => "复古电声",
            Self::JpopOst => "日系原声",
            Self::Instrumental => "深夜器乐",
        }
    }

    /// 流派对应卡片深色底调（在封面尚未加载或渐变溶底时保持视觉协调）
    fn accent(self) -> &'static str {
        match self {
            Self::Mandopop => "#2a2018",
            Self::ChineseRnb => "#202533",
            Self::Indie => "#2d1f28",
            Self::Cantopop => "#2c221b",
            Self::WesternPop => "#232132",
            Self::HipHop => "#2b1e1e",
            Self::Electronic => "#1a2634",
            Self::JpopOst => "#1e2732",
            Self::Instrumental => "#1e2624",
        }
    }

    /// 面向用户的温和风格短语
    fn mood_phrase(self) -> &'static str {
        match self {
            Self::Mandopop => "细腻旋律与隽永华语声线",
            Self::ChineseRnb => "松弛律动与温暖节奏布鲁斯",
            Self::Indie => "浪漫吉他与微醺合成器夜色",
            Self::Cantopop => "港乐叙事与历久弥新的情感张力",
            Self::WesternPop => "高质感编曲与叙事流行声场",
            Self::HipHop => "利落鼓点与极具张力的说唱韵脚",
            Self::Electronic => "通透脉冲与复古模拟合成器",
            Self::JpopOst => "电影感弦乐与辽阔动态叙事",
            Self::Instrumental => "克制钢琴与适合独处的器乐氛围",
        }
    }

    /// 全部流派顺序列表
    const ALL: [Self; 9] = [
        Self::Mandopop,
        Self::ChineseRnb,
        Self::Indie,
        Self::Cantopop,
        Self::WesternPop,
        Self::HipHop,
        Self::Electronic,
        Self::JpopOst,
        Self::Instrumental,
    ];
}

/// 精选唱片大池中的单条静态元数据（共 48 组，覆盖 9 大流派）
#[derive(Clone, Copy)]
struct CatalogEntry {
    id: &'static str,
    artist: &'static str,
    title: &'static str,
    subtitle: &'static str,
    tag: &'static str,
    genre: GenreCluster,
}

const SHELF_CATALOG: [CatalogEntry; 48] = [
    // ---- 华语流行与金曲（8） ----
    CatalogEntry {
        id: "cat-jay",
        artist: "周杰伦",
        title: "周杰伦 · 华语经典档案",
        subtitle: "跨越二十年的旋律想象力",
        tag: "SQ 无损",
        genre: GenreCluster::Mandopop,
    },
    CatalogEntry {
        id: "cat-eason",
        artist: "陈奕迅",
        title: "陈奕迅 · 叙事黄金母带",
        subtitle: "剧场感男声与细腻情绪铺陈",
        tag: "SQ 无损",
        genre: GenreCluster::Mandopop,
    },
    CatalogEntry {
        id: "cat-jj",
        artist: "林俊杰",
        title: "林俊杰 · 行走的录音棚",
        subtitle: "高动态人声与精致流行编曲",
        tag: "Hi-Res",
        genre: GenreCluster::Mandopop,
    },
    CatalogEntry {
        id: "cat-stefanie",
        artist: "孙燕姿",
        title: "孙燕姿 · 清澈城市声线",
        subtitle: "青春里最通透的一抹明亮",
        tag: "SQ 无损",
        genre: GenreCluster::Mandopop,
    },
    CatalogEntry {
        id: "cat-gem",
        artist: "邓紫棋",
        title: "邓紫棋 · 高能声场精选",
        subtitle: "爆发力高音与现代电子摇滚",
        tag: "Hi-Res",
        genre: GenreCluster::Mandopop,
    },
    CatalogEntry {
        id: "cat-lironghao",
        artist: "李荣浩",
        title: "李荣浩 · 极简吉他哲学",
        subtitle: "松弛节拍与利落词曲线条",
        tag: "SQ 无损",
        genre: GenreCluster::Mandopop,
    },
    CatalogEntry {
        id: "cat-joker",
        artist: "薛之谦",
        title: "薛之谦 · 都市情感手记",
        subtitle: "深情钢琴与浓郁副歌张力",
        tag: "SQ 无损",
        genre: GenreCluster::Mandopop,
    },
    CatalogEntry {
        id: "cat-mao",
        artist: "毛不易",
        title: "毛不易 · 深夜低语集",
        subtitle: "克制编曲里的温柔日常",
        tag: "SQ 无损",
        genre: GenreCluster::Mandopop,
    },
    // ---- 华语 R&B 与灵魂乐（6） ----
    CatalogEntry {
        id: "cat-david",
        artist: "陶喆",
        title: "陶喆 · 节奏布鲁斯教科书",
        subtitle: "黑色柳丁与灵魂乐黄金声场",
        tag: "SQ 无损",
        genre: GenreCluster::ChineseRnb,
    },
    CatalogEntry {
        id: "cat-khalil",
        artist: "方大同",
        title: "方大同 · 灵魂律动漫游",
        subtitle: "温暖木吉他与 Neo-Soul 节拍",
        tag: "SQ 无损",
        genre: GenreCluster::ChineseRnb,
    },
    CatalogEntry {
        id: "cat-leehom",
        artist: "王力宏",
        title: "王力宏 · 东方节拍与流行",
        subtitle: "多元编曲融合的经典现场质感",
        tag: "SQ 无损",
        genre: GenreCluster::ChineseRnb,
    },
    CatalogEntry {
        id: "cat-yoga",
        artist: "林宥嘉",
        title: "林宥嘉 · 迷幻深情美学",
        subtitle: "慵懒声线与微醺剧场氛围",
        tag: "SQ 无损",
        genre: GenreCluster::ChineseRnb,
    },
    CatalogEntry {
        id: "cat-shanyichun",
        artist: "单依纯",
        title: "单依纯 · 丝绒人声特写",
        subtitle: "极细气声控制与现代 R&B 质感",
        tag: "Hi-Res",
        genre: GenreCluster::ChineseRnb,
    },
    CatalogEntry {
        id: "cat-tia",
        artist: "袁娅维",
        title: "袁娅维 · 爵士灵魂之夜",
        subtitle: "华语顶级转音与律动声场",
        tag: "Hi-Res",
        genre: GenreCluster::ChineseRnb,
    },
    // ---- 独立摇滚与微醺浪漫（6） ----
    CatalogEntry {
        id: "cat-sunset",
        artist: "落日飞车",
        title: "落日飞车 · 浪漫电子爵士",
        subtitle: "霓虹海风与复古合成器慢舞",
        tag: "SQ 无损",
        genre: GenreCluster::Indie,
    },
    CatalogEntry {
        id: "cat-accusefive",
        artist: "告五人",
        title: "告五人 · 城市夜行指南",
        subtitle: "轻盈吉他与温暖双声部合唱",
        tag: "SQ 无损",
        genre: GenreCluster::Indie,
    },
    CatalogEntry {
        id: "cat-guoding",
        artist: "郭顶",
        title: "郭顶 · 飞行器的执行周期",
        subtitle: "复古太空美学与私密独立流行",
        tag: "SQ 无损",
        genre: GenreCluster::Indie,
    },
    CatalogEntry {
        id: "cat-orange",
        artist: "橘子海",
        title: "橘子海 · 夏日浪潮电声",
        subtitle: "湿润英伦吉他与海风余晖",
        tag: "SQ 无损",
        genre: GenreCluster::Indie,
    },
    CatalogEntry {
        id: "cat-noparty",
        artist: "草东没有派对",
        title: "草东没有派对 · 失真呐喊",
        subtitle: "锋利吉他riff与赤诚情绪张力",
        tag: "SQ 无损",
        genre: GenreCluster::Indie,
    },
    CatalogEntry {
        id: "cat-fangdong",
        artist: "房东的猫",
        title: "房东的猫 · 干净民谣午后",
        subtitle: "清澈原声吉他与轻柔双人声",
        tag: "SQ 无损",
        genre: GenreCluster::Indie,
    },
    // ---- 粤语黄金时代（5） ----
    CatalogEntry {
        id: "cat-faye",
        artist: "王菲",
        title: "王菲 · 空灵独立时代",
        subtitle: "迷幻英伦摇滚与华语殿堂声线",
        tag: "SQ 无损",
        genre: GenreCluster::Cantopop,
    },
    CatalogEntry {
        id: "cat-leslie",
        artist: "张国荣",
        title: "张国荣 · 风华绝代港乐",
        subtitle: "温润醇厚男中音与鎏金岁月",
        tag: "SQ 无损",
        genre: GenreCluster::Cantopop,
    },
    CatalogEntry {
        id: "cat-beyond",
        artist: "Beyond",
        title: "Beyond · 滚烫摇滚赞歌",
        subtitle: "吉他英雄与永不过时的热血",
        tag: "SQ 无损",
        genre: GenreCluster::Cantopop,
    },
    CatalogEntry {
        id: "cat-miriam",
        artist: "杨千嬅",
        title: "杨千嬅 · 港岛微醺情书",
        subtitle: "勇敢与倔强交织的都市粤语",
        tag: "SQ 无损",
        genre: GenreCluster::Cantopop,
    },
    CatalogEntry {
        id: "cat-jacky",
        artist: "张学友",
        title: "张学友 · 殿堂级现场人声",
        subtitle: "教科书般的情感控制与厚重声场",
        tag: "SQ 无损",
        genre: GenreCluster::Cantopop,
    },
    // ---- 欧美流行与叙事民谣（7） ----
    CatalogEntry {
        id: "cat-taylor",
        artist: "Taylor Swift",
        title: "Taylor Swift · 叙事流行诗集",
        subtitle: "原声民谣与现代流行精良制作",
        tag: "Hi-Res",
        genre: GenreCluster::WesternPop,
    },
    CatalogEntry {
        id: "cat-lana",
        artist: "Lana Del Rey",
        title: "Lana Del Rey · 复古胶片梦境",
        subtitle: "慵懒管弦乐与加州黄昏氛围",
        tag: "Hi-Res",
        genre: GenreCluster::WesternPop,
    },
    CatalogEntry {
        id: "cat-billie",
        artist: "Billie Eilish",
        title: "Billie Eilish · 近场低频耳语",
        subtitle: "极简深邃贝斯与暗调人声质感",
        tag: "Hi-Res",
        genre: GenreCluster::WesternPop,
    },
    CatalogEntry {
        id: "cat-coldplay",
        artist: "Coldplay",
        title: "Coldplay · 英伦星空合唱",
        subtitle: "辽阔吉他混响与治愈系体育场摇滚",
        tag: "Hi-Res",
        genre: GenreCluster::WesternPop,
    },
    CatalogEntry {
        id: "cat-weeknd",
        artist: "The Weeknd",
        title: "The Weeknd · 午夜霓虹节拍",
        subtitle: "80 年代复古合成器与暗黑 R&B",
        tag: "Hi-Res",
        genre: GenreCluster::WesternPop,
    },
    CatalogEntry {
        id: "cat-adele",
        artist: "Adele",
        title: "Adele · 灵魂原声剧场",
        subtitle: "磅礴醇厚女声与古典钢琴叙事",
        tag: "Hi-Res",
        genre: GenreCluster::WesternPop,
    },
    CatalogEntry {
        id: "cat-cas",
        artist: "Cigarettes After Sex",
        title: "Cigarettes After Sex · 黑白慢镜",
        subtitle: "极致松弛的梦幻流行与深夜拥抱",
        tag: "SQ 无损",
        genre: GenreCluster::WesternPop,
    },
    // ---- 说唱与节奏律动（6） ----
    CatalogEntry {
        id: "cat-kendrick",
        artist: "Kendrick Lamar",
        title: "Kendrick Lamar · 西岸叙事史诗",
        subtitle: "爵士采样与顶级概念说唱制作",
        tag: "Hi-Res",
        genre: GenreCluster::HipHop,
    },
    CatalogEntry {
        id: "cat-drake",
        artist: "Drake",
        title: "Drake · 午夜旋律说唱",
        subtitle: "丝滑 R&B 氛围与多伦多冷调鼓组",
        tag: "Hi-Res",
        genre: GenreCluster::HipHop,
    },
    CatalogEntry {
        id: "cat-eminem",
        artist: "Eminem",
        title: "Eminem · 高密韵脚风暴",
        subtitle: "教科书级节奏切分与极致爆发力",
        tag: "SQ 无损",
        genre: GenreCluster::HipHop,
    },
    CatalogEntry {
        id: "cat-travis",
        artist: "Travis Scott",
        title: "Travis Scott · 迷幻暗夜 Trap",
        subtitle: "空间感声效与沉浸式重低音浪",
        tag: "Hi-Res",
        genre: GenreCluster::HipHop,
    },
    CatalogEntry {
        id: "cat-pact",
        artist: "派克特",
        title: "派克特 · 中文爵士说唱",
        subtitle: "丝滑腔调与细腻 Boom Bap 制作",
        tag: "SQ 无损",
        genre: GenreCluster::HipHop,
    },
    CatalogEntry {
        id: "cat-masiwei",
        artist: "马思唯",
        title: "马思唯 · 黑马律动现场",
        subtitle: "松弛旋律挂钩与国际质感编曲",
        tag: "SQ 无损",
        genre: GenreCluster::HipHop,
    },
    // ---- 电子舞曲与复古合成器（3） ----
    CatalogEntry {
        id: "cat-daft",
        artist: "Daft Punk",
        title: "Daft Punk · 太空复古电声",
        subtitle: "法式浩室与模拟合成器美学巅峰",
        tag: "Hi-Res",
        genre: GenreCluster::Electronic,
    },
    CatalogEntry {
        id: "cat-avicii",
        artist: "Avicii",
        title: "Avicii · 旋律电音纪念馆",
        subtitle: "明亮民谣吉他与振奋电子副歌",
        tag: "Hi-Res",
        genre: GenreCluster::Electronic,
    },
    CatalogEntry {
        id: "cat-disclosure",
        artist: "Disclosure",
        title: "Disclosure · 英伦车库节拍",
        subtitle: "灵动贝斯线与夜色舞池律动",
        tag: "Hi-Res",
        genre: GenreCluster::Electronic,
    },
    // ---- 日系原声与剧场映像（4） ----
    CatalogEntry {
        id: "cat-radwimps",
        artist: "RADWIMPS",
        title: "RADWIMPS · 电影原声剧场",
        subtitle: "清透钢琴与奔跑般的青春弦乐",
        tag: "Hi-Res",
        genre: GenreCluster::JpopOst,
    },
    CatalogEntry {
        id: "cat-hisaishi",
        artist: "久石让",
        title: "久石让 · 交响映像馆",
        subtitle: "温暖治愈的动画配乐与管弦诗意",
        tag: "Hi-Res",
        genre: GenreCluster::JpopOst,
    },
    CatalogEntry {
        id: "cat-kenshi",
        artist: "米津玄师",
        title: "米津玄师 · 现代日音鬼才",
        subtitle: "先锋节拍与极富画面感的编曲",
        tag: "Hi-Res",
        genre: GenreCluster::JpopOst,
    },
    CatalogEntry {
        id: "cat-fujiikaze",
        artist: "藤井风",
        title: "藤井风 · 都会灵动键盘",
        subtitle: "复古钢琴律动与自由松弛灵魂",
        tag: "Hi-Res",
        genre: GenreCluster::JpopOst,
    },
    // ---- 深夜专注与器乐美学（3） ----
    CatalogEntry {
        id: "cat-sakamoto",
        artist: "坂本龙一",
        title: "坂本龙一 · 极简钢琴独白",
        subtitle: "通透触键与静谧深邃的呼吸感",
        tag: "Hi-Res",
        genre: GenreCluster::Instrumental,
    },
    CatalogEntry {
        id: "cat-einaudi",
        artist: "Ludovico Einaudi",
        title: "Ludovico Einaudi · 新古典心流",
        subtitle: "如水流动的现代极简钢琴乐章",
        tag: "Hi-Res",
        genre: GenreCluster::Instrumental,
    },
    CatalogEntry {
        id: "cat-nujabes",
        artist: "Nujabes",
        title: "Nujabes · 爵士嘻哈深夜室",
        subtitle: "温暖黑胶采样与治愈 Lo-Fi 节拍",
        tag: "SQ 无损",
        genre: GenreCluster::Instrumental,
    },
];

/// 按时段划分的氛围候选歌手池（北京时间：清晨 / 午后 / 黄昏 / 深夜）
const MORNING_POOL: [&str; 6] = ["Coldplay", "周杰伦", "孙燕姿", "藤井风", "Avicii", "林俊杰"];
const AFTERNOON_POOL: [&str; 6] = [
    "方大同",
    "陶喆",
    "落日飞车",
    "Taylor Swift",
    "房东的猫",
    "林宥嘉",
];
const EVENING_POOL: [&str; 6] = [
    "告五人",
    "橘子海",
    "郭顶",
    "The Weeknd",
    "Cigarettes After Sex",
    "陈奕迅",
];
const NIGHT_POOL: [&str; 6] = [
    "坂本龙一",
    "Nujabes",
    "Ludovico Einaudi",
    "Lana Del Rey",
    "毛不易",
    "久石让",
];

/// 冷启动（暂无播放或收藏记录时）的每日轮换展示池，保证新用户每天打开也会焕新
const COLD_DAILY_POOL: [&str; 10] = [
    "陈奕迅",
    "周杰伦",
    "Taylor Swift",
    "方大同",
    "孙燕姿",
    "陶喆",
    "落日飞车",
    "Coldplay",
    "王菲",
    "Kendrick Lamar",
];

/// 供本模块内部编排使用的首排海报任务描述
struct HeroPlan {
    id: String,
    badge: String,
    title: String,
    subtitle: String,
    query: String,
    accent: String,
}

/// 供本模块内部编排使用的精选唱片任务描述（兼容静态精选池与用户动态生成唱片）
#[derive(Clone)]
struct ShelfPlan {
    id: String,
    artist: String,
    title: String,
    subtitle: String,
    tag: String,
}

/// 聚合后的发现页用户实时画像
#[derive(Debug, Default)]
struct DiscoverUserProfile {
    /// 按综合偏好权重降序排列的歌手列表（最多保留 10 位）
    ranked_artists: Vec<String>,
    /// 按亲和度降序排列的流派簇
    affinity_genres: Vec<GenreCluster>,
    /// 用户已知（最近听过或收藏过）的曲目 ID，用于推荐时优先呈现新鲜好歌
    known_track_ids: HashSet<String>,
    /// 供前端展示的一句温和推荐依据（例如：结合你常听的 Taylor Swift、落日飞车）
    profile_hint: Option<String>,
    /// 紧凑画像指纹，用于驱动缓存 Key 在用户行为变更后立刻失效刷新
    fingerprint: String,
}

impl DiscoverUserProfile {
    fn is_personalized(&self) -> bool {
        !self.ranked_artists.is_empty() || !self.affinity_genres.is_empty()
    }
}

/// 轻量 FNV-1a 64 位稳定哈希（跨进程、跨平台确定性一致，用于每日确定性洗牌与画像指纹）
fn fnv1a_64(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in input.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// 从拼接的歌手字符串（如 "Taylor Swift / Lana Del Rey"）拆分出干净的单个歌手名
fn split_artist_names(raw: &str) -> Vec<String> {
    raw.split(&['/', '、', ',', '，', ';', '&'][..])
        .map(str::trim)
        .filter(|s| {
            let len = s.chars().count();
            (2..=36).contains(&len) && !s.eq_ignore_ascii_case("unknown") && *s != "群星"
        })
        .map(ToString::to_string)
        .collect()
}

/// 将单个歌手名或话题词映射到所属音乐流派簇（先精确匹配 48 人大池，再用关键词兜底）
fn infer_genre_from_text(text: &str) -> Option<GenreCluster> {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return None;
    }

    // 1. 优先命中 48 位精选歌手目录
    for entry in &SHELF_CATALOG {
        let a_low = entry.artist.to_lowercase();
        if lower == a_low || lower.contains(&a_low) {
            return Some(entry.genre);
        }
    }

    // 2. 扩展常见歌手与流派关键词映射（含用户在 AI 聊天中提到的流派意图）
    if [
        "说唱",
        "嘻哈",
        "rap",
        "hip-hop",
        "hiphop",
        "trap",
        "boom bap",
        "法老",
        "艾热",
        "热狗",
        "顽童",
        "j. cole",
        "jid",
        "kanye",
        "drake",
        "kendrick",
        "2pac",
        "nas",
        "snoop",
        "迪诺哥",
        "kenrobb",
        "capper",
        "knowknow",
        "杨和苏",
        "谢帝",
        "王以太",
        "宝石gem",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::HipHop);
    }

    if [
        "r&b",
        "soul",
        "灵魂",
        "爵士",
        "jazz",
        "布鲁斯",
        "窦靖童",
        "吴青峰",
        "周兴哲",
        "frank ocean",
        "sza",
        "daniel caesar",
        "john mayer",
        "bruno mars",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::ChineseRnb);
    }

    if [
        "独立",
        "乐队",
        "摇滚",
        "indie",
        "rock",
        "万能青年旅店",
        "新裤子",
        "回春丹",
        "陈粒",
        "赵雷",
        "朴树",
        "逃跑计划",
        "麋先生",
        "康姆士",
        "deca joins",
        "声音玩具",
        "痛仰",
        "二手玫瑰",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::Indie);
    }

    if [
        "欧美",
        "英文",
        "ed sheeran",
        "olivia",
        "dua lipa",
        "ariana",
        "justin bieber",
        "post malone",
        "maroon 5",
        "imagine dragons",
        "lorde",
        "gracie",
        "sabrina",
        "charlie puth",
        "shawn mendes",
        "troye",
        "keshi",
        "lauv",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::WesternPop);
    }

    if [
        "粤语",
        "港乐",
        "林忆莲",
        "谢霆锋",
        "林家谦",
        "容祖儿",
        "李克勤",
        "古巨基",
        "陈慧娴",
        "梅艳芳",
        "谭咏麟",
        "twins",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::Cantopop);
    }

    if [
        "电子",
        "电音",
        "edm",
        "synth",
        "house",
        "techno",
        "alan walker",
        "calvin harris",
        "marshmello",
        "martin garrix",
        "fred again",
        "flume",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::Electronic);
    }

    if [
        "日系",
        "日文",
        "动漫",
        "acg",
        "原声",
        "ost",
        "yoasobi",
        "aimer",
        "宇多田光",
        "中岛美嘉",
        "official髭男dism",
        "king gnu",
        "泽野弘之",
        "椎名林檎",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::JpopOst);
    }

    if [
        "钢琴",
        "纯音乐",
        "器乐",
        "古典",
        "专注",
        "助眠",
        "lo-fi",
        "lofi",
        "hans zimmer",
        "max richter",
        "olafur",
        "yiruma",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::Instrumental);
    }

    if [
        "华语",
        "中文",
        "情歌",
        "梁静茹",
        "许嵩",
        "张惠妹",
        "五月天",
        "蔡依林",
        "张杰",
        "华晨宇",
        "汪苏泷",
        "胡彦斌",
        "莫文蔚",
        "刘若英",
        "田馥甄",
        "张碧晨",
        "周深",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(GenreCluster::Mandopop);
    }

    None
}

/// 根据用户 ID 并发聚合实时音乐画像（播放历史 + 全部歌单/喜欢 + 近期 AI 推荐兴趣）
async fn build_user_profile(state: &AppState, user_id: Option<&str>) -> DiscoverUserProfile {
    let mut artist_scores: HashMap<String, i64> = HashMap::new();
    let mut artist_canonical: HashMap<String, String> = HashMap::new();
    let mut genre_scores: HashMap<GenreCluster, i64> = HashMap::new();
    let mut known_track_ids: HashSet<String> = HashSet::new();

    let mut add_artist_weight = |raw_name: &str, weight: i64| {
        for name in split_artist_names(raw_name) {
            let key = name.to_lowercase();
            artist_canonical
                .entry(key.clone())
                .or_insert_with(|| name.clone());
            *artist_scores.entry(key).or_insert(0) += weight;
            if let Some(g) = infer_genre_from_text(&name) {
                *genre_scores.entry(g).or_insert(0) += weight;
            }
        }
    };

    if let Some(uid) = user_id {
        // 并发拉取近 30 天听歌统计、最近播放流水、全部歌单/收藏曲目以及近期 AI 对话兴趣
        let (stats_res, recent_res, lib_res, ai_res) = tokio::join!(
            history_repo::get_listening_stats(&state.db, uid, 30),
            history_repo::list_recent_history(&state.db, uid, 20, 0),
            playlist_repo::list_user_library_tracks(&state.db, uid, 60),
            ai_repo::list_recent_ai_taste_signals(&state.db, uid, 8),
        );

        if let Ok(stats) = stats_res {
            for item in stats.top_artists {
                let w = 12 * item.play_count.clamp(1, 8);
                add_artist_weight(&item.artist, w);
            }
            for t in stats.top_tracks {
                known_track_ids.insert(t.track_id);
            }
        }

        if let Ok(recent) = recent_res {
            for (idx, item) in recent.into_iter().enumerate() {
                known_track_ids.insert(item.track_id);
                // 越近听过的歌曲权重越高，确保刚听完一首歌就能立刻在首页有所体现
                let w = if idx < 5 { 14 } else { 7 };
                add_artist_weight(&item.artists, w);
            }
        }

        if let Ok(lib_tracks) = lib_res {
            let mut per_artist_cap: HashMap<String, usize> = HashMap::new();
            for (track_id, _title, artists, is_fav) in lib_tracks {
                known_track_ids.insert(track_id);
                let base_w = if is_fav { 16 } else { 10 };
                for name in split_artist_names(&artists) {
                    let cnt = per_artist_cap.entry(name.to_lowercase()).or_insert(0);
                    // 防止单个歌单里同一歌手 20 首歌把其他口味彻底淹没
                    if *cnt < 4 {
                        *cnt += 1;
                        add_artist_weight(&name, base_w);
                    }
                }
            }
        }

        if let Ok((topic_hints, ai_artists)) = ai_res {
            let mut ai_artist_cap: HashMap<String, usize> = HashMap::new();
            for artists in ai_artists {
                for name in split_artist_names(&artists) {
                    let cnt = ai_artist_cap.entry(name.to_lowercase()).or_insert(0);
                    if *cnt < 2 {
                        *cnt += 1;
                        add_artist_weight(&name, 8);
                    }
                }
            }
            // 先结束 add_artist_weight 闭包最后一次调用，再直接写入主题词流派权重（满足 Rust NLL 借用规则）
            for topic in topic_hints {
                if let Some(g) = infer_genre_from_text(&topic) {
                    *genre_scores.entry(g).or_insert(0) += 12;
                }
            }
        }
    } else if let Ok(guest_favs) = playlist_repo::list_guest_favorites(&state.db).await {
        // 未登录游客：读取本地收藏记录，同样给出贴心个性化体验
        for rec in guest_favs.into_iter().take(24) {
            known_track_ids.insert(rec.track_id);
            add_artist_weight(&rec.artists, 12);
        }
    }

    // 整理 Top 偏好歌手（分数降序，同分按名字确定性排序）
    let mut artist_pairs: Vec<(String, i64)> = artist_scores
        .into_iter()
        .filter_map(|(k, score)| artist_canonical.get(&k).cloned().map(|c| (c, score)))
        .collect();
    artist_pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let ranked_artists: Vec<String> = artist_pairs
        .into_iter()
        .take(10)
        .map(|(name, _)| name)
        .collect();

    // 整理 Top 亲和流派
    let mut genre_pairs: Vec<(GenreCluster, i64)> = genre_scores.into_iter().collect();
    genre_pairs.sort_by_key(|a| std::cmp::Reverse(a.1));
    let affinity_genres: Vec<GenreCluster> = genre_pairs.into_iter().map(|(g, _)| g).collect();

    // 拼出面向用户的克制副注（最多展示 2 位代表歌手，绝不啰嗦）
    let profile_hint = if ranked_artists.len() >= 2 {
        Some(format!(
            "结合你常听的 {}、{}",
            ranked_artists[0], ranked_artists[1]
        ))
    } else if let Some(first) = ranked_artists.first() {
        Some(format!("结合你喜欢的 {first} 定制"))
    } else {
        affinity_genres
            .first()
            .map(|g| format!("结合你关注的{}风格定制", g.badge()))
    };

    // 计算紧凑画像指纹：只要偏好歌手或流派顺序改变，缓存 Key 即刻切换
    let sig_raw = format!(
        "u={}|a={}|g={}",
        user_id.unwrap_or("guest"),
        ranked_artists
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join(","),
        affinity_genres
            .iter()
            .take(3)
            .map(|g| g.badge())
            .collect::<Vec<_>>()
            .join(","),
    );
    let fingerprint = format!("{:016x}", fnv1a_64(&sig_raw));

    DiscoverUserProfile {
        ranked_artists,
        affinity_genres,
        known_track_ids,
        profile_hint,
        fingerprint,
    }
}

/// 从指定流派簇中挑选一位未出现在 `exclude` 集合里的精选歌手（随 seed 轮换）
fn pick_genre_artist(
    genre: GenreCluster,
    seed: usize,
    exclude: &HashSet<String>,
) -> Option<&'static CatalogEntry> {
    let candidates: Vec<&'static CatalogEntry> = SHELF_CATALOG
        .iter()
        .filter(|e| e.genre == genre && !exclude.contains(&e.artist.to_lowercase()))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    Some(candidates[seed % candidates.len()])
}

/// 构造首排 5 张全动态「为你推荐」海报方案（结合用户画像 + 当日种子 + 北京时段 + hero_batch）
fn plan_hero_cards(
    profile: &DiscoverUserProfile,
    day_seed: usize,
    bj_hour: u32,
    hero_batch: u8,
) -> Vec<HeroPlan> {
    let mut used_artists: HashSet<String> = HashSet::new();
    let mut plans: Vec<HeroPlan> = Vec::with_capacity(5);
    let hb = usize::from(hero_batch);

    // ---- 卡 1：私人定制 / 今日推荐 ----
    if !profile.ranked_artists.is_empty() {
        let top_pool_len = profile.ranked_artists.len().min(4);
        let anchor = &profile.ranked_artists[(day_seed + hb) % top_pool_len];
        used_artists.insert(anchor.to_lowercase());
        let accent = infer_genre_from_text(anchor)
            .map(GenreCluster::accent)
            .unwrap_or("#2b211a");
        plans.push(HeroPlan {
            id: format!("hero-personal-{hb}"),
            badge: "为你定制".to_string(),
            title: format!("{anchor} · 私人雷达"),
            subtitle: format!("根据你常听的 {anchor} 精选曲目"),
            query: anchor.clone(),
            accent: accent.to_string(),
        });
    } else {
        let pick = COLD_DAILY_POOL[(day_seed + hb) % COLD_DAILY_POOL.len()];
        used_artists.insert(pick.to_lowercase());
        let g = infer_genre_from_text(pick).unwrap_or(GenreCluster::Mandopop);
        plans.push(HeroPlan {
            id: format!("hero-daily-{hb}"),
            badge: "每日推荐".to_string(),
            title: format!("{pick} · 今日精选"),
            subtitle: g.mood_phrase().to_string(),
            query: pick.to_string(),
            accent: g.accent().to_string(),
        });
    }

    // ---- 卡 2：口味延伸（与卡 1 同流派的相似宝藏歌手，帮助发现新爱） ----
    let primary_genre = profile
        .affinity_genres
        .first()
        .copied()
        .unwrap_or(GenreCluster::ChineseRnb);
    let anchor_label = profile.ranked_artists.first().map(String::as_str);

    if let Some(related) = pick_genre_artist(primary_genre, day_seed + hb * 3 + 1, &used_artists) {
        used_artists.insert(related.artist.to_lowercase());
        let sub = match anchor_label {
            Some(a) => format!("喜欢 {a} 的人常听 · {}", related.subtitle),
            None => related.subtitle.to_string(),
        };
        plans.push(HeroPlan {
            id: format!("hero-taste-ext-{hb}"),
            badge: if profile.is_personalized() {
                "口味延伸".to_string()
            } else {
                "私人漫游".to_string()
            },
            title: format!("{} · 同频漫游", related.artist),
            subtitle: sub,
            query: related.artist.to_string(),
            accent: primary_genre.accent().to_string(),
        });
    }

    // ---- 卡 3：次核心口味或流派漫游（例如用户还收藏了落日飞车，或在 AI 聊过说唱） ----
    let secondary_artist = profile
        .ranked_artists
        .iter()
        .find(|a| !used_artists.contains(&a.to_lowercase()))
        .cloned();
    if let (true, Some(sec_artist)) = (hb % 2 == 0, secondary_artist) {
        used_artists.insert(sec_artist.to_lowercase());
        let g = infer_genre_from_text(&sec_artist).unwrap_or(GenreCluster::Indie);
        plans.push(HeroPlan {
            id: format!("hero-second-fav-{hb}"),
            badge: g.badge().to_string(),
            title: format!("{sec_artist} · 风格私藏"),
            subtitle: format!("延展你的听歌偏爱 · {}", g.mood_phrase()),
            query: sec_artist,
            accent: g.accent().to_string(),
        });
    } else {
        let second_genre = profile.affinity_genres.get(1).copied().unwrap_or_else(|| {
            let idx = (day_seed + hb + 2) % GenreCluster::ALL.len();
            GenreCluster::ALL[idx]
        });
        if let Some(entry) = pick_genre_artist(second_genre, day_seed + hb * 5 + 2, &used_artists) {
            used_artists.insert(entry.artist.to_lowercase());
            plans.push(HeroPlan {
                id: format!("hero-genre-roam-{hb}"),
                badge: second_genre.badge().to_string(),
                title: entry.title.to_string(),
                subtitle: entry.subtitle.to_string(),
                query: entry.artist.to_string(),
                accent: second_genre.accent().to_string(),
            });
        }
    }

    // ---- 卡 4：此刻氛围（按北京时间自动切换清晨/午后/黄昏/深夜） ----
    let (time_badge, time_title_suffix, time_sub, time_pool, time_accent) = match bj_hour {
        5..=10 => (
            "清晨唤醒",
            "早安声场",
            "清透节拍开启利落的一天",
            &MORNING_POOL[..],
            "#1f2933",
        ),
        11..=16 => (
            "午后漫游",
            "松弛时光",
            "温和律动陪伴工作与午后小憩",
            &AFTERNOON_POOL[..],
            "#27241c",
        ),
        17..=21 => (
            "黄昏微醺",
            "晚风夜行",
            "柔和合成器与日落后的浪漫声线",
            &EVENING_POOL[..],
            "#2e1f27",
        ),
        _ => (
            "深夜专注",
            "静谧独处",
            "克制器乐与不打扰思绪的晚安曲",
            &NIGHT_POOL[..],
            "#1c2422",
        ),
    };
    let time_artist = (0..time_pool.len())
        .map(|off| time_pool[(day_seed + hb + off) % time_pool.len()])
        .find(|a| !used_artists.contains(&a.to_lowercase()))
        .unwrap_or(time_pool[0]);
    used_artists.insert(time_artist.to_lowercase());
    plans.push(HeroPlan {
        id: format!("hero-time-{hb}"),
        badge: time_badge.to_string(),
        title: format!("{time_artist} · {time_title_suffix}"),
        subtitle: time_sub.to_string(),
        query: time_artist.to_string(),
        accent: time_accent.to_string(),
    });

    // ---- 卡 5：新鲜发现（破圈探索，刻意避开用户已有主偏好，避免信息茧房） ----
    let top_genres: HashSet<GenreCluster> =
        profile.affinity_genres.iter().take(2).copied().collect();
    let fresh_genres: Vec<GenreCluster> = GenreCluster::ALL
        .iter()
        .copied()
        .filter(|g| !top_genres.contains(g))
        .collect();
    let target_fresh_genre = if fresh_genres.is_empty() {
        GenreCluster::JpopOst
    } else {
        fresh_genres[(day_seed + hb * 2) % fresh_genres.len()]
    };
    if let Some(fresh) = pick_genre_artist(target_fresh_genre, day_seed + hb * 7 + 3, &used_artists)
    {
        used_artists.insert(fresh.artist.to_lowercase());
        plans.push(HeroPlan {
            id: format!("hero-serendipity-{hb}"),
            badge: "新鲜发现".to_string(),
            title: format!("{} · 换换口味", fresh.artist),
            subtitle: fresh.subtitle.to_string(),
            query: fresh.artist.to_string(),
            accent: target_fresh_genre.accent().to_string(),
        });
    }

    // 兜底补齐 5 张（极端情况下从全池挑未出现歌手）
    for entry in &SHELF_CATALOG {
        if plans.len() >= 5 {
            break;
        }
        if used_artists.insert(entry.artist.to_lowercase()) {
            plans.push(HeroPlan {
                id: format!("hero-fill-{}", entry.id),
                badge: entry.genre.badge().to_string(),
                title: entry.title.to_string(),
                subtitle: entry.subtitle.to_string(),
                query: entry.artist.to_string(),
                accent: entry.genre.accent().to_string(),
            });
        }
    }

    plans
}

/// 构造 48 张个性化重排后的精选唱片队列，并切出当前 `shelf_batch` 对应的 6 张
fn plan_shelf_batch(
    profile: &DiscoverUserProfile,
    day_key: &str,
    shelf_batch: u8,
    hero_artists: &HashSet<String>,
) -> Vec<ShelfPlan> {
    let salt = format!("{}|{}", day_key, profile.fingerprint);
    let affinity_set: HashSet<GenreCluster> =
        profile.affinity_genres.iter().take(3).copied().collect();
    let favorite_artist_set: HashSet<String> = profile
        .ranked_artists
        .iter()
        .map(|a| a.to_lowercase())
        .collect();

    let mut preferred: Vec<&'static CatalogEntry> = Vec::new();
    let mut discovery: Vec<&'static CatalogEntry> = Vec::new();

    for entry in &SHELF_CATALOG {
        let is_fav_artist = favorite_artist_set.contains(&entry.artist.to_lowercase());
        let is_fav_genre = affinity_set.contains(&entry.genre);
        if is_fav_artist || is_fav_genre {
            preferred.push(entry);
        } else {
            discovery.push(entry);
        }
    }

    // 按当日 + 画像指纹做确定性洗牌，每天都有新排布，同日内翻页绝对不重复
    preferred.sort_by_key(|e| {
        let boost = if favorite_artist_set.contains(&e.artist.to_lowercase()) {
            0u8
        } else {
            1u8
        };
        (boost, fnv1a_64(&format!("pref|{}|{}", salt, e.id)))
    });
    discovery.sort_by_key(|e| fnv1a_64(&format!("disc|{}|{}", salt, e.id)));

    // 将「契合口味」与「多元探索」按 4:2 交错混排，保证前期批次高度对胃口又不单调
    let mut ordered: Vec<ShelfPlan> = Vec::with_capacity(SHELF_CATALOG.len() + 2);

    // 如果用户最爱的歌手不在 48 人静态池中（如独立小众歌手或特定说唱歌手），也动态注入精选墙！
    let catalog_artist_set: HashSet<String> = SHELF_CATALOG
        .iter()
        .map(|e| e.artist.to_lowercase())
        .collect();
    for custom_artist in profile.ranked_artists.iter().take(4) {
        let low = custom_artist.to_lowercase();
        if !catalog_artist_set.contains(&low) && !hero_artists.contains(&low) {
            let g = infer_genre_from_text(custom_artist).unwrap_or(GenreCluster::Mandopop);
            ordered.push(ShelfPlan {
                id: format!("dyn-{}", fnv1a_64(&low)),
                artist: custom_artist.clone(),
                title: format!("{custom_artist} · 为你收录"),
                subtitle: g.mood_phrase().to_string(),
                tag: "SQ 无损".to_string(),
            });
            if ordered.len() >= 2 {
                break;
            }
        }
    }

    let mut pi = 0;
    let mut di = 0;
    while pi < preferred.len() || di < discovery.len() {
        for _ in 0..4 {
            if pi < preferred.len() {
                let e = preferred[pi];
                pi += 1;
                ordered.push(ShelfPlan {
                    id: e.id.to_string(),
                    artist: e.artist.to_string(),
                    title: e.title.to_string(),
                    subtitle: e.subtitle.to_string(),
                    tag: e.tag.to_string(),
                });
            }
        }
        for _ in 0..2 {
            if di < discovery.len() {
                let e = discovery[di];
                di += 1;
                ordered.push(ShelfPlan {
                    id: e.id.to_string(),
                    artist: e.artist.to_string(),
                    title: e.title.to_string(),
                    subtitle: e.subtitle.to_string(),
                    tag: e.tag.to_string(),
                });
            }
        }
    }

    // 截断为 48 项（8 整批），并将与本页首排海报撞车的歌手向后微调，保证同屏 11 张封面各不相同
    ordered.truncate(usize::from(TOTAL_SHELF_BATCHES) * 6);
    let batch_idx = usize::from(shelf_batch % TOTAL_SHELF_BATCHES);
    let start = batch_idx * 6;
    let mut page: Vec<ShelfPlan> = ordered.iter().skip(start).take(6).cloned().collect();

    // 若当前页恰好有歌手和首排海报重复，从池子尾部未展示项里顺滑替换，进一步提升同屏丰富度
    let mut page_artists: HashSet<String> = page.iter().map(|s| s.artist.to_lowercase()).collect();
    for slot in &mut page {
        if hero_artists.contains(&slot.artist.to_lowercase()) {
            if let Some(alt) = ordered.iter().rev().find(|cand| {
                let low = cand.artist.to_lowercase();
                !hero_artists.contains(&low) && !page_artists.contains(&low)
            }) {
                page_artists.insert(alt.artist.to_lowercase());
                *slot = alt.clone();
            }
        }
    }

    page
}

/// 判断曲目是否拥有有效高清封面 URL
fn has_valid_cover(track: &Track) -> bool {
    track
        .cover_url
        .as_deref()
        .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
}

/// 为指定目标歌手对搜索回来的曲目打分排序：
///   - 强优先原唱匹配 + 正版发行专辑封面；
///   - 主动压低电台播客期数、杂锦合集、伴奏、翻唱等低审美封面权重。
fn score_track_for_artist(
    track: &Track,
    target_artist: &str,
    known_track_ids: &HashSet<String>,
) -> i32 {
    let mut score = 0;
    let target_low = target_artist.to_lowercase();
    let artists_low = track.artists.to_lowercase();
    let title_low = track.title.to_lowercase();
    let album_low = track.album.to_lowercase();

    if has_valid_cover(track) {
        score += 30;
    }
    if artists_low == target_low {
        score += 45;
    } else if artists_low.contains(&target_low) {
        score += 35;
    }
    if !known_track_ids.contains(&track.id) {
        score += 6;
    }

    // 过滤电台节目、DJ 串烧、伴奏与翻唱，防止首页出现「第X期」等杂乱封面
    for noisy in [
        "电台", "播客", "翻唱", "伴奏", "dj版", "dj舞曲", "合集", "串烧",
    ] {
        if album_low.contains(noisy) || title_low.contains(noisy) {
            score -= 40;
        }
    }
    if album_low.contains('第') && album_low.contains('期') {
        score -= 45;
    }
    if track.album.trim().is_empty() {
        score -= 10;
    }

    score
}

/// 选取列表中最适合做展示封面的 URL（优先已按审美排序靠前的正版封面，且尽量不与前面卡片撞图）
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

/// 拉取发现页三层真实唱片画廊（融合用户画像 + 日期时段 + 双区独立换一批）
pub async fn get_discover_feed(
    state: &AppState,
    user_id: Option<&str>,
    raw_batch: u8,
    raw_hero_batch: u8,
) -> (DiscoverPayload, bool) {
    let shelf_batch = raw_batch % TOTAL_SHELF_BATCHES;
    let hero_batch = raw_hero_batch % 6;

    // 1. 计算北京时间（UTC+8）的日期键与时段槽，实现每天与早中晚自动焕新
    let bj_now = Utc::now() + Duration::hours(8);
    let day_key = bj_now.format("%Y-%m-%d").to_string();
    let bj_hour = bj_now.hour();
    let time_slot = match bj_hour {
        5..=10 => 0u8,
        11..=16 => 1u8,
        17..=21 => 2u8,
        _ => 3u8,
    };
    let day_seed = (fnv1a_64(&day_key) % 10_000) as usize;

    // 2. 加载用户实时听歌画像（本地 SQLite/PG 并发查询仅 ~1ms）
    let profile = build_user_profile(state, user_id).await;

    // 3. 拼装带画像指纹的二级缓存 Key：画像未变毫秒命中，画像一变自动刷新
    let cache_key = format!(
        "mf:discover:v2:{}:{}:t{}:h{}:s{}",
        profile.fingerprint, day_key, time_slot, hero_batch, shelf_batch
    );
    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(payload) = serde_json::from_str::<DiscoverPayload>(&cached) {
            return (payload, true);
        }
    }

    // 4. 动态编排首排 5 张「为你推荐」与中排 6 张「精选唱片」
    let hero_plans = plan_hero_cards(&profile, day_seed, bj_hour, hero_batch);
    let hero_artist_set: HashSet<String> =
        hero_plans.iter().map(|h| h.query.to_lowercase()).collect();
    let shelf_plans = plan_shelf_batch(&profile, &day_key, shelf_batch, &hero_artist_set);

    // 5. 收集去重后的全部歌手查询词，单轮并发拉取真实高清曲目与封面
    let preferred_sources = [MusicSource::Netease, MusicSource::Qq];
    let mut unique_queries: Vec<String> = Vec::new();
    for h in &hero_plans {
        if !unique_queries
            .iter()
            .any(|q| q.eq_ignore_ascii_case(&h.query))
        {
            unique_queries.push(h.query.clone());
        }
    }
    for s in &shelf_plans {
        if !unique_queries
            .iter()
            .any(|q| q.eq_ignore_ascii_case(&s.artist))
        {
            unique_queries.push(s.artist.clone());
        }
    }

    let mut join_set = JoinSet::new();
    for kw in unique_queries {
        let engine = state.engine.clone();
        join_set.spawn(async move {
            let res = engine.search(&kw, &preferred_sources, 8).await;
            (kw, res.tracks)
        });
    }

    let mut query_map: HashMap<String, Vec<Track>> = HashMap::new();
    while let Some(res) = join_set.join_next().await {
        if let Ok((kw, mut tracks)) = res {
            tracks.sort_by(|a, b| {
                let sa = score_track_for_artist(a, &kw, &profile.known_track_ids);
                let sb = score_track_for_artist(b, &kw, &profile.known_track_ids);
                sb.cmp(&sa)
            });
            tracks.truncate(6);
            query_map.insert(kw.to_lowercase(), tracks);
        }
    }

    let mut used_covers: HashSet<String> = HashSet::new();

    // 6. 组装首排 5 张竖版高清海报卡
    let hero_cards: Vec<DiscoverHeroCard> = hero_plans
        .into_iter()
        .map(|plan| {
            let tracks = query_map
                .get(&plan.query.to_lowercase())
                .cloned()
                .unwrap_or_default();
            let cover_url = pick_distinct_cover(&tracks, &mut used_covers);
            let dynamic_sub = tracks
                .first()
                .map(|t| format!("从《{}》开启 · {}", t.title, plan.subtitle))
                .unwrap_or(plan.subtitle);
            DiscoverHeroCard {
                id: plan.id,
                badge: plan.badge,
                title: plan.title,
                subtitle: dynamic_sub,
                query: plan.query,
                cover_url,
                accent: plan.accent,
                tracks,
            }
        })
        .collect();

    // 7. 组装第二排 6 张 1:1 精选唱片墙
    let shelves: Vec<DiscoverAlbumShelf> = shelf_plans
        .into_iter()
        .map(|plan| {
            let tracks = query_map
                .get(&plan.artist.to_lowercase())
                .cloned()
                .unwrap_or_default();
            let cover_url = pick_distinct_cover(&tracks, &mut used_covers);
            DiscoverAlbumShelf {
                id: plan.id,
                title: plan.title,
                subtitle: plan.subtitle,
                tag: plan.tag,
                query: plan.artist,
                cover_url,
                tracks,
            }
        })
        .collect();

    // 8. 组装第三排 10 首热歌速听（优先交错抽样，按标准化歌名去重，保证每首都带高清封面）
    let mut quick_picks: Vec<Track> = Vec::with_capacity(10);
    let mut seen_track_ids: HashSet<String> = HashSet::new();
    let mut seen_titles: HashSet<String> = HashSet::new();

    for round in 0..4 {
        for hero in &hero_cards {
            if quick_picks.len() >= 10 {
                break;
            }
            if let Some(track) = hero.tracks.get(round) {
                let title_key = format!(
                    "{}|{}",
                    track.title.to_lowercase(),
                    track.artists.to_lowercase()
                );
                if has_valid_cover(track)
                    && seen_track_ids.insert(track.id.clone())
                    && seen_titles.insert(title_key)
                {
                    quick_picks.push(track.clone());
                }
            }
        }
        for shelf in &shelves {
            if quick_picks.len() >= 10 {
                break;
            }
            if let Some(track) = shelf.tracks.get(round) {
                let title_key = format!(
                    "{}|{}",
                    track.title.to_lowercase(),
                    track.artists.to_lowercase()
                );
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
        batch: shelf_batch,
        hero_batch,
        total_batches: TOTAL_SHELF_BATCHES,
        personalized: profile.is_personalized(),
        profile_hint: profile.profile_hint,
        hero_cards,
        shelves,
        quick_picks,
    };

    // 拉取到有效内容时缓存 20 分钟（画像改变会自动换新 Key，无需担心数据陈旧）
    if !payload.quick_picks.is_empty() {
        if let Ok(serialized) = serde_json::to_string(&payload) {
            state.cache.set(&cache_key, &serialized, Some(1200)).await;
        }
    }

    (payload, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use musicfree_types::AudioQuality;

    #[test]
    fn test_personalized_hero_and_eight_distinct_shelf_batches() {
        let profile = DiscoverUserProfile {
            ranked_artists: vec!["Taylor Swift".to_string(), "落日飞车".to_string()],
            affinity_genres: vec![GenreCluster::WesternPop, GenreCluster::Indie],
            known_track_ids: HashSet::new(),
            profile_hint: Some("结合你常听的 Taylor Swift、落日飞车".to_string()),
            fingerprint: "test_profile_sig".to_string(),
        };

        let hero_b0 = plan_hero_cards(&profile, 100, 21, 0);
        let hero_b1 = plan_hero_cards(&profile, 100, 21, 1);
        assert_eq!(hero_b0.len(), 5);
        assert_eq!(hero_b1.len(), 5);
        assert_ne!(hero_b0[0].query, hero_b1[0].query);
        assert!(
            hero_b0[0].query == "Taylor Swift" || hero_b0[0].query == "落日飞车",
            "首张推荐卡应直接锚定用户偏好歌手"
        );

        // 验证 8 批精选唱片共 48 张全部有效且批间互不重复
        let empty_hero = HashSet::new();
        let mut all_artists = HashSet::new();
        for b in 0..TOTAL_SHELF_BATCHES {
            let page = plan_shelf_batch(&profile, "2026-12-25", b, &empty_hero);
            assert_eq!(page.len(), 6);
            for item in page {
                all_artists.insert(item.artist.to_lowercase());
            }
        }
        assert_eq!(all_artists.len(), 48);
    }

    #[test]
    fn test_score_track_deprioritizes_radio_covers() {
        let official = Track {
            id: "netease:1".to_string(),
            source: MusicSource::Netease,
            source_id: "1".to_string(),
            title: "消愁".to_string(),
            artists: "毛不易".to_string(),
            album: "平凡的一天".to_string(),
            duration_ms: 260_000,
            cover_url: Some("https://img.example/official.jpg".to_string()),
            stream_url: None,
            quality: AudioQuality::Lossless,
            quality_label: "SQ 无损".to_string(),
            bitrate_kbps: None,
            ext: "flac".to_string(),
        };
        let radio = Track {
            id: "netease:2".to_string(),
            album: "天涯共此时 第6期".to_string(),
            ..official.clone()
        };
        let known = HashSet::new();
        assert!(
            score_track_for_artist(&official, "毛不易", &known)
                > score_track_for_artist(&radio, "毛不易", &known)
        );
    }
}
