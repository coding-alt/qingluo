use crate::types::OsKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenResolution {
    App { key: String, display: String, names: Vec<String> },
    Folder { label: String, path: String },
    Url { url: String },
    Mailto { target: String },
    Search { site: String, url: String },
    Unknown { query: String },
}

#[derive(Debug, Clone, Copy)]
pub struct AppEntry {
    pub key: &'static str,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub mac: &'static [&'static str],
    pub win: &'static [&'static str],
}

macro_rules! app {
    ($key:expr, $name:expr, $aliases:expr, $mac:expr, $win:expr) => {
        AppEntry { key: $key, name: $name, aliases: $aliases, mac: $mac, win: $win }
    };
}

pub const APPS: &[AppEntry] = &[
    app!("wechat", "微信", &["微信", "wechat", "weixin", "vx"], &["WeChat", "微信"], &["WeChat.exe", "Weixin.exe", "微信.exe"]),
    app!("qq", "QQ", &["qq", "扣扣"], &["QQ"], &["QQ.exe", "QQNT.exe"]),
    app!("dingtalk", "钉钉", &["钉钉", "dingtalk", "ding"], &["DingTalk", "钉钉"], &["DingTalk.exe"]),
    app!("feishu", "飞书", &["飞书", "feishu", "lark"], &["Lark", "飞书"], &["Feishu.exe", "Lark.exe"]),
    app!("wecom", "企业微信", &["企业微信", "企微", "wecom", "wxwork"], &["企业微信", "WeCom"], &["WXWork.exe", "企业微信.exe"]),
    app!("wps", "WPS Office", &["wps", "wps office", "wps文字", "wps表格", "wps演示"], &["wpsoffice", "WPS Office"], &["wps.exe", "et.exe", "wpp.exe"]),
    app!("amap", "高德地图", &["高德", "高德地图", "amap"], &["高德地图", "Amap"], &["AMap.exe", "高德地图.exe"]),
    app!("baidumap", "百度地图", &["百度地图", "baidumap"], &["百度地图"], &["BaiduMap.exe", "百度地图.exe"]),
    app!("taobao", "淘宝", &["淘宝", "taobao", "淘宝网"], &["淘宝", "Taobao"], &["Taobao.exe", "淘宝.exe"]),
    app!("jd", "京东", &["京东", "jd", "jingdong"], &["京东", "JD"], &["JD.exe", "京东.exe"]),
    app!("pinduoduo", "拼多多", &["拼多多", "pdd", "pinduoduo"], &["拼多多", "Pinduoduo"], &["Pinduoduo.exe", "拼多多.exe"]),
    app!("bilibili", "哔哩哔哩", &["b站", "bilibili", "哔哩哔哩", "哔哩", "小破站"], &["bilibili", "哔哩哔哩"], &["bilibili.exe", "哔哩哔哩.exe"]),
    app!("douyin", "抖音", &["抖音", "douyin", "dy"], &["抖音", "Douyin"], &["douyin.exe", "抖音.exe"]),
    app!("xiaohongshu", "小红书", &["小红书", "xiaohongshu", "xhs", "红书"], &["小红书", "Xiaohongshu"], &["Xiaohongshu.exe", "小红书.exe"]),
    app!("netease_music", "网易云音乐", &["网易云音乐", "网易云", "netease music", "cloudmusic"], &["网易云音乐", "NeteaseMusic"], &["cloudmusic.exe", "网易云音乐.exe"]),
    app!("qqmusic", "QQ音乐", &["qq音乐", "qqmusic"], &["QQMusic", "QQ音乐"], &["QQMusic.exe", "QQ音乐.exe"]),
    app!("baidupan", "百度网盘", &["百度网盘", "百度云", "baidupan", "baiduyun"], &["百度网盘", "BaiduNetdisk"], &["BaiduNetdisk.exe", "百度网盘.exe"]),
    app!("quark", "夸克", &["夸克", "quark", "夸克网盘"], &["夸克", "Quark"], &["Quark.exe", "夸克.exe"]),
    app!("rail12306", "铁路12306", &["12306", "铁路12306", "铁路12306"], &["铁路12306", "12306"], &["12306.exe", "铁路12306.exe"]),
    app!("didi", "滴滴出行", &["滴滴", "滴滴出行", "didi"], &["滴滴出行", "Didi"], &["Didi.exe", "滴滴出行.exe"]),
    app!("meituan", "美团", &["美团", "meituan"], &["美团", "Meituan"], &["Meituan.exe", "美团.exe"]),
    app!("alipay", "支付宝", &["支付宝", "alipay", "zfb"], &["支付宝", "Alipay"], &["Alipay.exe", "支付宝.exe"]),
    app!("calculator", "计算器", &["计算器", "calculator", "calc"], &["Calculator"], &["calc.exe", "Calculator.exe"]),
    app!("notepad", "记事本", &["记事本", "notepad", "备忘录"], &["TextEdit", "备忘录", "Notes"], &["notepad.exe", "Notepad.exe"]),
    app!("paint", "画图", &["画图", "paint", "mspaint"], &["预览", "Preview"], &["mspaint.exe"]),
    app!("settings", "系统设置", &["系统设置", "设置", "settings", "控制面板"], &["System Settings", "系统设置", "System Preferences"], &["SystemSettings.exe", "control.exe"]),
    app!("browser", "默认浏览器", &["浏览器", "browser", "默认浏览器"], &["Safari", "Google Chrome", "Microsoft Edge"], &["msedge.exe", "chrome.exe", "firefox.exe"]),
    app!("mail", "默认邮件", &["邮件", "mail", "邮箱", "默认邮件"], &["Mail", "Microsoft Outlook"], &["outlook.exe"]),
];

#[derive(Debug, Clone, Copy)]
pub struct SearchSite {
    pub key: &'static str,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub template: &'static str,
}

pub const SEARCH_SITES: &[SearchSite] = &[
    SearchSite { key: "baidu", name: "百度", aliases: &["百度", "baidu"], template: "https://www.baidu.com/s?wd={}" },
    SearchSite { key: "bing", name: "必应", aliases: &["必应", "bing"], template: "https://cn.bing.com/search?q={}" },
    SearchSite { key: "bilibili", name: "哔哩哔哩", aliases: &["b站", "bilibili", "哔哩哔哩"], template: "https://search.bilibili.com/all?keyword={}" },
    SearchSite { key: "zhihu", name: "知乎", aliases: &["知乎", "zhihu"], template: "https://www.zhihu.com/search?type=content&q={}" },
    SearchSite { key: "weibo", name: "微博", aliases: &["微博", "weibo"], template: "https://s.weibo.com/weibo?q={}" },
    SearchSite { key: "douban", name: "豆瓣", aliases: &["豆瓣", "douban"], template: "https://www.douban.com/search?q={}" },
    SearchSite { key: "taobao", name: "淘宝", aliases: &["淘宝", "taobao"], template: "https://s.taobao.com/search?q={}" },
    SearchSite { key: "jd", name: "京东", aliases: &["京东", "jd"], template: "https://search.jd.com/Search?keyword={}" },
    SearchSite { key: "xiaohongshu", name: "小红书", aliases: &["小红书", "xiaohongshu", "xhs"], template: "https://www.xiaohongshu.com/search_result?keyword={}" },
];

pub fn search_site(name: &str) -> Option<&'static SearchSite> {
    let q = name.trim().to_ascii_lowercase();
    SEARCH_SITES.iter().find(|s| s.aliases.iter().any(|a| a.eq_ignore_ascii_case(&q) || *a == q))
}

pub fn search_url(site: &str, query: &str) -> Option<String> {
    let s = search_site(site)?;
    Some(s.template.replace("{}", &urlencoding::encode(query.trim())))
}

fn clean(query: &str) -> String {
    let mut q = query.trim().trim_matches(|c| c == '"' || c == '“' || c == '”' || c == '「' || c == '」').trim().to_string();
    for p in ["请帮我打开", "帮我打开", "请打开", "打开", "启动", "开一下", "进入", "切换到"] {
        if let Some(rest) = q.strip_prefix(p) {
            if !rest.trim().is_empty() { q = rest.trim().to_string(); break; }
        }
    }
    let _ = &q;
    q
}

fn folder_keyword(q: &str) -> Option<(&'static str, String)> {
    let ql = q.to_ascii_lowercase();
    let base = |f: fn() -> Option<std::path::PathBuf>| f().map(|p| p.to_string_lossy().to_string());
    let (label, path) = match ql.as_str() {
        "下载" | "下载文件夹" | "downloads" | "download" => ("下载", base(dirs::download_dir)),
        "桌面" | "desktop" => ("桌面", base(dirs::desktop_dir)),
        "文档" | "documents" | "我的文档" => ("文档", base(dirs::document_dir)),
        "图片" | "pictures" | "照片" => ("图片", base(dirs::picture_dir)),
        "应用" | "应用程序" | "applications" | "程序" => {
            if cfg!(target_os = "macos") { ("应用程序", Some("/Applications".to_string())) } else { ("应用", base(|| Some(std::path::PathBuf::from("shell:AppsFolder")))) }
        }
        _ => return None,
    };
    path.map(|p| (label, p))
}

fn looks_like_domain(q: &str) -> bool {
    if q.contains(char::is_whitespace) || q.contains('/') { return false; }
    let host = q.split(':').next().unwrap_or(q);
    let Some((_, tld)) = host.rsplit_once('.') else { return false };
    let tld = tld.to_ascii_lowercase();
    matches!(tld.as_str(), "com" | "cn" | "net" | "org" | "io" | "ai" | "dev" | "app" | "gov" | "edu" | "tv" | "cc" | "co" | "me" | "top" | "info" | "xyz" | "site" | "tech")
}

/// Resolve a Chinese "open X" target into an app, folder, URL, mailto or site search.
pub fn resolve_open(raw: &str, os: OsKind) -> OpenResolution {
    let original = raw.trim().trim_matches(|c| c == '"' || c == '“' || c == '”').trim();
    let q = clean(original);
    if q.is_empty() { return OpenResolution::Unknown { query: raw.to_string() }; }
    let lower = q.to_ascii_lowercase();

    if lower.starts_with("http://") || lower.starts_with("https://") {
        return OpenResolution::Url { url: q };
    }
    if lower.starts_with("mailto:") {
        return OpenResolution::Mailto { target: q };
    }
    if looks_like_domain(&q) {
        return OpenResolution::Url { url: format!("https://{q}") };
    }
    if let Some((label, path)) = folder_keyword(&q) {
        return OpenResolution::Folder { label: label.to_string(), path };
    }

    // "<site>搜索/搜 <query>" or "在<site>上搜 <query>"
    let stripped = q.strip_prefix('在').unwrap_or(&q);
    let stripped_lower = stripped.to_ascii_lowercase();
    for site in SEARCH_SITES {
        for a in site.aliases {
            let al = a.to_ascii_lowercase();
            if let Some(rest_lower) = stripped_lower.strip_prefix(&al) {
                let rest = &stripped[stripped.len() - rest_lower.len()..];
                let rest = rest.trim_start_matches('上').trim();
                for kw in ["搜索", "搜一下", "搜一搜", "查一下", "查查", "搜", "找"] {
                    if let Some(term) = rest.strip_prefix(kw) {
                        let term = term.trim();
                        if !term.is_empty() {
                            return OpenResolution::Search { site: site.key.to_string(), url: site.template.replace("{}", &urlencoding::encode(term)) };
                        }
                    }
                }
            }
        }
    }

    for e in APPS {
        if e.aliases.iter().any(|a| a.eq_ignore_ascii_case(&lower)) || e.name.to_ascii_lowercase() == lower {
            let mut names: Vec<String> = Vec::new();
            names.push(e.name.to_string());
            match os {
                OsKind::MacOs => names.extend(e.mac.iter().map(|s| s.to_string())),
                OsKind::Windows => names.extend(e.win.iter().map(|s| s.to_string())),
            }
            return OpenResolution::App { key: e.key.to_string(), display: e.name.to_string(), names };
        }
    }
    OpenResolution::Unknown { query: q }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_key(r: OpenResolution) -> String {
        match r { OpenResolution::App { key, .. } => key, other => panic!("expected app, got {other:?}") }
    }

    #[test]
    fn resolves_chinese_app_aliases_on_both_platforms() {
        assert_eq!(app_key(resolve_open("打开微信", OsKind::Windows)), "wechat");
        assert_eq!(app_key(resolve_open("微信", OsKind::MacOs)), "wechat");
        assert_eq!(app_key(resolve_open("打开B站", OsKind::Windows)), "bilibili");
        assert_eq!(app_key(resolve_open("bilibili", OsKind::MacOs)), "bilibili");
        assert_eq!(app_key(resolve_open("打开 WPS", OsKind::Windows)), "wps");
        assert_eq!(app_key(resolve_open("打开企业微信", OsKind::Windows)), "wecom");
    }

    #[test]
    fn resolves_folders_domains_and_mailto() {
        assert!(matches!(resolve_open("打开下载文件夹", OsKind::MacOs), OpenResolution::Folder { .. }));
        assert_eq!(resolve_open("打开 example.com", OsKind::MacOs), OpenResolution::Url { url: "https://example.com".into() });
        assert_eq!(resolve_open("https://github.com/trending", OsKind::Windows), OpenResolution::Url { url: "https://github.com/trending".into() });
        assert!(matches!(resolve_open("mailto:a@b.com", OsKind::MacOs), OpenResolution::Mailto { .. }));
    }

    #[test]
    fn resolves_chinese_site_search() {
        match resolve_open("B站搜索 猫", OsKind::MacOs) {
            OpenResolution::Search { site, url } => {
                assert_eq!(site, "bilibili");
                assert!(url.starts_with("https://search.bilibili.com/all?keyword="));
                assert!(url.contains("%E7%8C%AB"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(resolve_open("淘宝 机械键盘", OsKind::Windows), OpenResolution::Unknown { .. }));
        assert!(search_url("淘宝", "机械键盘").unwrap().contains("s.taobao.com"));
        assert!(matches!(resolve_open("打开不存在的东西", OsKind::MacOs), OpenResolution::Unknown { .. }));
    }

    #[test]
    fn all_app_entries_have_windows_and_macos_names() {
        for e in APPS {
            assert!(!e.name.is_empty());
            assert!(!e.aliases.is_empty());
            assert!(!e.mac.is_empty() || !e.win.is_empty());
        }
        assert!(APPS.iter().any(|e| e.key == "wechat"));
        assert!(APPS.iter().any(|e| e.key == "alipay"));
    }
}
