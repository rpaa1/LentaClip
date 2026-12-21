//! Blocking calls for a worker thread. No clipboard access, browser cookies,
//! account or API key. Only the submitted search term goes to Wikimedia.
use image::{ImageFormat, ImageReader, Limits};
use serde_json::Value;
use std::{fmt::Write as _, io::Cursor, sync::OnceLock, time::Duration};

#[derive(Clone, Debug)]
pub struct Gif {
    pub title: String,
    pub url: String,
    /// The item's attribution and licensing page, not an image URL.
    pub source: String,
    pub thumb: String,
}

const API: &str = concat!(
    "https://commons.wikimedia.org/w/api.php?action=query&format=json&formatversion=2",
    "&generator=search&gsrnamespace=6&gsrlimit=",
);
const FILE: &str = "https://upload.wikimedia.org/wikipedia/commons/";
const THUMB: &str = "https://thumb.wikimedia.org/wikipedia/commons/thumb/";
const PAGE: &str = "https://commons.wikimedia.org/wiki/File:";
const NOTO: &str = "https://fonts.gstatic.com/s/e/notoemoji/latest/";
const NOTO_PAGE: &str = "https://googlefonts.github.io/noto-emoji-animation/";
const MAX_GIF: u64 = 10 * 1024 * 1024;
const MAX_THUMB: u64 = 2 * 1024 * 1024;
const MAX_JSON: u64 = 768 * 1024;

// Only codepoints whose animated 512.gif is available in the public Noto set.
pub const ANIMATED: &[&str] = &[
    "😀", "😄", "😁", "😆", "😅", "😂", "🤣", "😊", "😉", "🥰", "😘", "😎", "🤩", "🥳", "😏", "😴",
    "🤗", "😭", "😡", "😱", "🤯", "🥺", "🤭", "🙃", "😇", "😋", "😜", "🤪", "😤", "🥹", "🥲", "👍",
    "👋", "👏", "🎉", "🔥", "💯", "🚀", "❤️",
];

pub fn animated(emoji: &str) -> Option<Gif> {
    let key = emoji.trim_end_matches('\u{fe0f}');
    let title = ANIMATED
        .iter()
        .find(|s| s.trim_end_matches('\u{fe0f}') == key)?;
    let cp = key.chars().next()? as u32;
    Some(Gif {
        title: (*title).to_owned(),
        url: format!("{NOTO}{cp:x}/512.gif"),
        source: NOTO_PAGE.to_owned(),
        thumb: format!("{NOTO}{cp:x}/128.png"),
    })
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::config::Config::builder()
            .user_agent(
                "LentaClip/0.2 (https://github.com/rpaa1/LentaClip; Windows desktop GIF picker)",
            )
            .https_only(true)
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(16)))
            .timeout_connect(Some(Duration::from_secs(6)))
            .timeout_resolve(Some(Duration::from_secs(5)))
            .build()
            .new_agent()
    })
}

// Do not include the query or any response body in UI or logging errors.
fn message(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(429 | 503) => "Сервис занят. Повторите чуть позже.".into(),
        ureq::Error::StatusCode(code) => format!("Сервис вернул ошибку HTTP {code}."),
        ureq::Error::Timeout(_) => "Истекло время ожидания ответа.".into(),
        ureq::Error::BodyExceedsLimit(_) => "Слишком большой ответ от сервиса.".into(),
        _ => "Нет соединения с сервисом GIF.".into(),
    }
}

fn get(url: &str, max: u64, secs: u64) -> Result<Vec<u8>, String> {
    let mut response = agent()
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(secs)))
        .build()
        .call()
        .map_err(message)?;
    if response.status().as_u16() != 200 {
        return Err("Сервис не вернул запрошенные данные.".into());
    }
    if response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|n| n > max)
    {
        return Err("Превышен допустимый размер файла.".into());
    }
    response
        .body_mut()
        .with_config()
        .limit(max)
        .read_to_vec()
        .map_err(message)
}

// All accepted prefixes contain the slash following a literal HTTPS host.
// No userinfo, alternative ports, redirects, fragments or query parameters.
fn allowed(url: &str, preview: bool) -> bool {
    if url.len() > 2048
        || !url.is_ascii()
        || url
            .bytes()
            .any(|b| b <= 32 || matches!(b, 127 | b'\\' | b'#' | b'?'))
    {
        return false;
    }
    if let Some(tail) = url.strip_prefix(NOTO) {
        let Some((key, name)) = tail.split_once('/') else {
            return false;
        };
        return (name == "512.gif" || (preview && name == "128.png"))
            && key.len() <= 6
            && !key.is_empty()
            && key.bytes().all(|b| b.is_ascii_hexdigit())
            && u32::from_str_radix(key, 16)
                .ok()
                .and_then(char::from_u32)
                .is_some_and(|c| ANIMATED.iter().any(|s| s.starts_with(c)));
    }
    let path = if let Some(p) = url.strip_prefix(FILE) {
        if !preview && p.starts_with("thumb/") {
            return false;
        }
        p
    } else if let Some(p) = url.strip_prefix(THUMB).filter(|_| preview) {
        p
    } else {
        return false;
    };
    let lower = path.to_ascii_lowercase();
    if lower.contains("%2f")
        || lower.contains("%5c")
        || lower.contains("%00")
        || lower.contains("%2e")
        || lower.split('/').any(|s| matches!(s, "" | "." | ".."))
    {
        return false;
    }
    lower.ends_with(".gif")
        || (preview
            && [".png", ".jpg", ".jpeg"]
                .iter()
                .any(|e| lower.ends_with(*e)))
}

fn untracked(value: &Value) -> Option<&str> {
    value.as_str()?.split('?').next()
}

fn item(page: &Value) -> Option<Gif> {
    let info = &page["imageinfo"][0];
    if info["mime"] != "image/gif"
        || !(1..=MAX_GIF).contains(&info["size"].as_u64()?)
        || !(1..=4096).contains(&info["width"].as_u64()?)
        || !(1..=4096).contains(&info["height"].as_u64()?)
    {
        return None;
    }
    let frames = &info["metadata"]
        .as_array()?
        .iter()
        .find(|v| v["name"] == "frameCount")?["value"];
    let count = frames.as_u64().or_else(|| frames.as_str()?.parse().ok())?;
    if !(2..=1500).contains(&count) {
        return None;
    }
    let url = untracked(&info["url"])?;
    let source = untracked(&info["descriptionurl"])?;
    if !allowed(url, false)
        || !url.starts_with(FILE)
        || !source.starts_with(PAGE)
        || source.len() > 2048
        || source.chars().any(char::is_control)
    {
        return None;
    }
    let title = page["title"].as_str()?.strip_prefix("File:")?;
    let title = title
        .get(..title.len().saturating_sub(4))
        .unwrap_or(title)
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    let thumb = untracked(&info["thumburl"])
        .filter(|v| allowed(v, true))
        .unwrap_or(url);
    Some(Gif {
        title,
        url: url.into(),
        source: source.into(),
        thumb: thumb.into(),
    })
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for byte in s.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn search_url(query: &str, count: usize) -> String {
    // Limit CirrusSearch to file MIME image/gif; filetype:gif is not a MIME filter.
    let terms = encode(&format!("{query} filemime:\"image/gif\""));
    format!("{API}{count}&prop=imageinfo&iiprop=url%7Csize%7Cmime%7Cmetadata&iiurlwidth=120&gsrsearch={terms}")
}

pub fn search(query: &str) -> Result<Vec<Gif>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(vec![]);
    }
    if query.chars().count() > 100 || query.chars().any(char::is_control) {
        return Err("Введите поисковую фразу до 100 знаков.".into());
    }
    // Common short Russian queries have far fewer matches on Commons.
    let term = match query.to_lowercase().as_str() {
        "кот" | "коты" | "кошка" | "кошки" | "котёнок" | "котик" => {
            "cat"
        }
        "собака" | "собаки" | "пёс" | "пес" | "щенок" => "dog",
        "любовь" => "love",
        "сердце" => "heart",
        "спасибо" => "thank you",
        "привет" => "hello",
        "огонь" => "fire",
        "смех" => "laugh",
        "танец" => "dance",
        "снег" => "snow",
        "космос" => "space",
        _ => query,
    };
    for limit in [12, 20] {
        let bytes = get(&search_url(term, limit), MAX_JSON, 8)?;
        let v: Value =
            serde_json::from_slice(&bytes).map_err(|_| "Не удалось прочитать ответ Wikimedia.")?;
        if !v["error"].is_null() {
            if limit == 12 && v["error"]["code"] == "cirrussearch-too-busy-error" {
                std::thread::sleep(Duration::from_millis(1100));
                continue;
            }
            return Err("Wikimedia не выполнила поиск. Попробуйте ещё раз.".into());
        }
        let Some(pages) = v["query"]["pages"].as_array() else {
            return Ok(vec![]);
        };
        let mut matches: Vec<_> = pages.iter().collect();
        matches.sort_by_key(|p| p["index"].as_u64().unwrap_or(u64::MAX));
        return Ok(matches.into_iter().filter_map(item).take(12).collect());
    }
    Err("Поиск временно недоступен.".into())
}

// Check GIF block boundaries without decompressing an animation or retaining
// decoded frames in memory. Reject truncated or single-frame responses.
fn is_animation(bytes: &[u8]) -> Option<bool> {
    if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let dimension = |i| -> Option<u32> {
        let x = u16::from_le_bytes(bytes.get(i..i + 2)?.try_into().ok()?);
        (1..=4096).contains(&x).then_some(x as u32)
    };
    let palette = |packed: u8| -> usize {
        if packed & 128 == 0 {
            0
        } else {
            6usize << (packed & 7)
        }
    };
    let (w, h) = (dimension(6)?, dimension(8)?);
    let mut cursor = 13 + palette(*bytes.get(10)?);
    let mut frames = 0;
    loop {
        match bytes.get(cursor)? {
            0x3b => return Some(frames > 1),
            0x21 => cursor += 2, // extension introducer and label
            0x2c => {
                let (fw, fh) = (dimension(cursor + 5)?, dimension(cursor + 7)?);
                frames += 1;
                if fw > w || fh > h || frames > 1500 {
                    return None;
                }
                cursor += 10 + palette(*bytes.get(cursor + 9)?);
                if !(2..=8).contains(bytes.get(cursor)?) {
                    return None;
                }
                cursor += 1; // LZW minimum code size
            }
            _ => return None,
        }
        loop {
            let n = *bytes.get(cursor)? as usize;
            cursor += n + 1;
            if n == 0 {
                break;
            }
        }
    }
}

pub fn download(url: &str) -> Result<Vec<u8>, String> {
    if !allowed(url, false) {
        return Err("Недопустимый адрес GIF.".into());
    }
    let data = get(url, MAX_GIF, 16)?;
    if is_animation(&data) != Some(true) {
        return Err("Не удалось получить анимированный GIF.".into());
    }
    Ok(data)
}

/// Decode just the first frame to a small bottom-up BI_RGB 24-bit CF_DIB.
fn dib(bytes: &[u8]) -> Option<Vec<u8>> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Gif | ImageFormat::Png | ImageFormat::Jpeg
    ) {
        return None;
    }
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    decoder.limits(limits);
    let image = decoder.decode().ok()?;
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let small = image.thumbnail(112, 88).into_rgba8();
    let (w, h) = small.dimensions();
    let stride = (w * 3).div_ceil(4) * 4;
    let mut out = vec![0; 40 + (stride * h) as usize];
    out[0..4].copy_from_slice(&40u32.to_le_bytes());
    out[4..8].copy_from_slice(&w.to_le_bytes());
    out[8..12].copy_from_slice(&h.to_le_bytes());
    out[12] = 1;
    out[14] = 24;
    out[20..24].copy_from_slice(&(stride * h).to_le_bytes());
    for (x, y, pixel) in small.enumerate_pixels() {
        let i = 40 + ((h - 1 - y) * stride + x * 3) as usize;
        let [r, g, b, a] = pixel.0;
        let alpha = a as u16;
        for (dst, ch) in out[i..i + 3].iter_mut().zip([b, g, r]) {
            *dst = ((ch as u16 * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
        }
    }
    Some(out)
}

pub fn thumbnail(g: &Gif) -> Option<Vec<u8>> {
    if !allowed(&g.thumb, true) {
        return None;
    }
    dib(&get(&g.thumb, MAX_THUMB, 6).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_hosts_and_emoji_are_restricted() {
        for &e in ANIMATED {
            let g = animated(e).unwrap();
            assert!(allowed(&g.url, false));
            assert!(allowed(&g.thumb, true));
        }
        assert!(animated("x").is_none());
        assert!(!allowed(
            "https://upload.wikimedia.org@foo.invalid/a.gif",
            false
        ));
        assert!(!allowed(
            "https://upload.wikimedia.org/wikipedia/commons/../a.gif",
            false
        ));
        assert!(!allowed(
            "http://fonts.gstatic.com/s/e/notoemoji/latest/1f600/512.gif",
            false
        ));
        assert!(allowed(
            "https://upload.wikimedia.org/wikipedia/commons/8/81/Cat_funny_gif.gif",
            false
        ));
        assert!(allowed("https://thumb.wikimedia.org/wikipedia/commons/thumb/8/81/Cat_funny_gif.gif/120px-Cat_funny_gif.gif", true));
        assert_eq!(encode("я a&"), "%D1%8F%20a%26");
    }

    #[test]
    fn commons_filters_stills_and_drops_tracking_parameters() {
        let mut page = serde_json::json!({
            "title": "File:Яблоко.gif",
            "imageinfo": [{
                "metadata": [{"name":"frameCount", "value":4}],
                "mime":"image/gif", "size":42, "width":120, "height":90,
                "url":format!("{FILE}a/ae/Apple.gif?utm_campaign=imageinfo"),
                "descriptionurl":format!("{PAGE}Apple.gif")
            }]
        });
        let gif = item(&page).unwrap();
        assert_eq!(gif.title, "Яблоко");
        assert_eq!(gif.url, format!("{FILE}a/ae/Apple.gif"));
        assert_eq!(gif.thumb, gif.url);
        page["imageinfo"][0]["metadata"][0]["value"] = 1.into();
        assert!(item(&page).is_none());
    }

    #[test]
    fn gif_structure_and_dib() {
        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            for color in [[255, 0, 0, 255], [0, 0, 255, 255]] {
                let frame = image::RgbaImage::from_pixel(4, 4, image::Rgba(color));
                encoder.encode_frame(image::Frame::new(frame)).unwrap();
            }
        }
        assert_eq!(is_animation(&gif), Some(true));
        assert!(is_animation(&gif[..gif.len() - 1]).is_none());
        let preview = dib(&gif).unwrap();
        assert_eq!(&preview[40..43], &[0, 0, 255]);
        assert_eq!(preview[14], 24);
        assert!(dib(b"GIF89a").is_none());
    }

    #[test]
    #[ignore = "explicit external connectivity check using public sample data"]
    fn public_sample() {
        let e = animated("👍").unwrap();
        let preview = get(&e.thumb, MAX_THUMB, 6).expect("Noto preview unavailable");
        assert!(dib(&preview).is_some());
        assert!(!download(&e.url).unwrap().is_empty());
        let list = search("cat").unwrap();
        assert!(!list.is_empty());
        assert!(thumbnail(&list[0]).is_some());
        assert!(!download(&list[0].url).unwrap().is_empty());
    }
}
