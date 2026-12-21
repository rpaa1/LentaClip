//! Clipboard history. There is no plaintext file, even during replacement.
//! The file is a single Windows DPAPI blob, protected for the current user.

use crate::clipboard::{sensitive_source, Payload};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const MAGIC_V1: &[u8] = b"LentaClip\x01";
const MAGIC_V2: &[u8] = b"LentaClip\x02";
const FOLDER_LIMITS: &[u8] = b"FLM1";
const MIB: usize = 1024 * 1024;
const DEFAULT_LIMIT: usize = 100;
const MAX_RECENT: usize = 1000;
const RECENT_BYTES: usize = 32 * MIB;
// V1 could contain 1024 pinned entries. Reserve space for all of them
// independently of the user's recent-history limit.
const MAX_PINNED: usize = 1024;
const ALL_LIMIT: usize = MAX_PINNED + MAX_RECENT;
const ALL_BYTES: usize = 96 * MIB;
const DISK_LIMIT: usize = ALL_BYTES + 8 * MIB;
const MAX_NAMES: usize = 512;
const MAX_NAME_BYTES: usize = 1024;
const MAX_FILES: usize = 16_384;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct Item {
    pub id: u64,
    pub data: Payload,
    pub pinned: bool,
    pub folder: String,
    pub source: String,
    pub time: u64,
}

#[derive(Default, Clone)]
pub struct History {
    pub items: Vec<Item>,
    pub folders: Vec<String>,
    pub excluded: Vec<String>,
    pub plain: bool,
    pub paused: bool,
    pub top: bool,
    pub win_v: bool,
    pub theme: u8,
    // New profiles and migrated v1 profiles start with the original limit.
    recent_limit: Option<usize>,
    // Only folders with an explicit, non-zero limit appear here.
    folder_limits: HashMap<String, usize>,
    /// Fail closed if the user's exclusion list cannot be read. Never
    /// overwrite an unreadable history with a freshly initialized one.
    pub load_failed: bool,
}

fn payload_bytes(p: &Payload) -> usize {
    p.text.len()
        + p.html.len()
        + p.rtf.len()
        + p.dib.len()
        + p.files.iter().map(|s| s.len() + 4).sum::<usize>()
}

fn app_key(s: &str) -> String {
    let base = s
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(s)
        .trim()
        .to_lowercase();
    base.strip_suffix(".exe").unwrap_or(&base).to_owned()
}

/// A heuristic in addition to clipboard exclusion formats and source-app
/// checks. A plain, unlabelled password cannot in general be distinguished
/// from other text.
pub fn sensitive_text(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }
    if s.contains("PRIVATE KEY-----") || s.starts_with("otpauth://") {
        return true;
    }
    let prefix: String = s.chars().take(4096).flat_map(char::to_lowercase).collect();
    if [
        "пароль:",
        "пароль =",
        "пароль=",
        "ваш пароль ",
        "одноразовый пароль",
        "password:",
        "password=",
        "password =",
        "passwd=",
        "пароль для входа",
        "authorization: bearer ",
        "authorization: basic ",
        "api_key=",
        "api_key =",
        "access_token=",
        "client_secret=",
        "secret_key=",
        "-----begin openssh private",
    ]
    .iter()
    .any(|marker| prefix.contains(marker))
    {
        return true;
    }
    if s.len() > 16
        && [
            "sk-",
            "ghp_",
            "gho_",
            "github_pat_",
            "xoxb-",
            "xoxp-",
            "akia",
            "aiza",
        ]
        .iter()
        .any(|key| prefix.starts_with(key))
    {
        return true;
    }
    if s.starts_with("eyJ")
        && s.len() >= 40
        && s.split('.').count() == 3
        && !s.chars().any(char::is_whitespace)
    {
        return true;
    }
    let digits = prefix.bytes().filter(u8::is_ascii_digit).count();
    if digits >= 4
        && [
            "код подтверждения",
            "код для входа",
            "одноразовый код",
            "код из смс",
            "код авторизации",
            "ваш код",
            "пин-код",
            "verification code",
            "security code",
            "one-time code",
            "passcode",
            "otp:",
            "otp ",
            "pin:",
        ]
        .iter()
        .any(|marker| prefix.contains(marker))
    {
        return true;
    }
    // Common six-digit codes with or without a space or hyphen in the middle.
    if digits == 6
        && matches!(s.len(), 6 | 7)
        && s.bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_digit() || (i == 3 && matches!(b, b' ' | b'-')))
    {
        return true;
    }
    // Likely generated passwords. Keep ordinary URLs, paths, code and prose.
    (12..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!@#$%^&*+-_=~?".contains(&b))
        && s.bytes().any(|b| b.is_ascii_lowercase())
        && s.bytes().any(|b| b.is_ascii_uppercase())
        && s.bytes().any(|b| b.is_ascii_digit())
        && s.bytes().any(|b| b"!@#$%^&*+=~?".contains(&b))
}

impl History {
    pub fn limit(&self) -> usize {
        self.recent_limit.unwrap_or(DEFAULT_LIMIT)
    }

    /// Only unpinned entries count. Changing the count never increases the
    /// number of bytes retained, so an existing history already fits the byte caps.
    pub fn count_to_trim(&self, new_limit: usize) -> usize {
        self.items
            .iter()
            .filter(|item| !item.pinned)
            .count()
            .saturating_sub(new_limit.clamp(1, MAX_RECENT))
    }

    pub fn set_limit(&mut self, new_limit: usize) {
        self.recent_limit = Some(new_limit.clamp(1, MAX_RECENT));
        self.trim();
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn add(&mut self, data: Payload, source: String) -> bool {
        let size = payload_bytes(&data);
        if self.paused
            || self.load_failed
            || size == 0
            || size > RECENT_BYTES
            || data.files.len() > MAX_FILES
            || source.len() > MAX_NAME_BYTES
            || (data.text.is_empty() && data.dib.is_empty() && data.files.is_empty())
            || sensitive_source(&source)
            || sensitive_text(&data.text)
        {
            return false;
        }
        let key = app_key(&source);
        if !key.is_empty() && self.excluded.iter().any(|app| app_key(app) == key) {
            return false;
        }
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let item = if let Some(pos) = self.items.iter().position(|i| i.data == data) {
            // Keep the original identity, pin and folder. Only promote on copy,
            // never on paste, so click targets stay put during repeated insertion.
            let mut item = self.items.remove(pos);
            item.time = time;
            item.source = source;
            item
        } else {
            if self.pinned_bytes() + size > ALL_BYTES {
                return false;
            }
            Item {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                data,
                pinned: false,
                folder: String::new(),
                source,
                time,
            }
        };
        self.items.insert(0, item);
        self.trim();
        true
    }

    fn pinned_bytes(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.pinned)
            .map(|i| payload_bytes(&i.data))
            .sum()
    }

    fn can_pin(&self, id: u64) -> bool {
        // At capacity an existing favourite can still move folders or be unpinned.
        self.items.iter().filter(|i| i.pinned && i.id != id).count() < MAX_PINNED
    }

    fn trim(&mut self) {
        let mut left = self.limit();
        let mut bytes = RECENT_BYTES.min(ALL_BYTES.saturating_sub(self.pinned_bytes()));
        self.items.retain(|i| {
            if i.pinned {
                return true;
            }
            let size = payload_bytes(&i.data);
            if left == 0 || size > bytes {
                return false;
            }
            left -= 1;
            bytes -= size;
            true
        });
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
    }

    pub fn clear_unpinned(&mut self) {
        self.items.retain(|i| i.pinned);
    }

    pub fn toggle_pin(&mut self, id: u64) {
        if !self.can_pin(id) {
            return;
        }
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.pinned = !item.pinned;
            if !item.pinned {
                item.folder.clear();
                self.trim();
            }
        }
    }

    // Retain the user's original spelling while resolving names case-insensitively.
    fn folder_name(&self, folder: &str) -> Option<&String> {
        let folder = folder.trim();
        self.folders.iter().find(|f| *f == folder).or_else(|| {
            let key = folder.to_lowercase();
            self.folders.iter().find(|f| f.to_lowercase() == key)
        })
    }

    pub fn create_folder(&mut self, name: String) -> bool {
        let name = name.trim();
        if name.is_empty()
            || name.len() > MAX_NAME_BYTES
            || name.chars().any(char::is_control)
            || self.folders.len() >= MAX_NAMES
            || self.folder_name(name).is_some()
        {
            return false;
        }
        self.folders.push(name.to_owned());
        true
    }

    pub fn folder_count(&self, folder: &str) -> usize {
        if folder.trim().is_empty() {
            return self.items.iter().filter(|i| i.pinned).count();
        }
        let Some(name) = self.folder_name(folder) else {
            return 0;
        };
        self.items
            .iter()
            .filter(|i| i.pinned && i.folder == *name)
            .count()
    }

    pub fn folder_limit(&self, folder: &str) -> usize {
        self.folder_name(folder)
            .and_then(|name| self.folder_limits.get(name))
            .copied()
            .unwrap_or(0)
    }

    pub fn count_folder_trim(&self, folder: &str, n: usize) -> usize {
        if n == 0 || folder.trim().is_empty() {
            return 0;
        }
        self.folder_count(folder).saturating_sub(n.min(MAX_RECENT))
    }

    pub fn set_folder_limit(&mut self, folder: &str, n: usize) {
        let Some(name) = self.folder_name(folder).cloned() else {
            return;
        };
        if n == 0 {
            self.folder_limits.remove(&name);
        } else {
            let limit = n.min(MAX_RECENT);
            self.folder_limits.insert(name.clone(), limit);
            self.enforce_folder_limit(&name, limit);
        }
    }

    fn enforce_folder_limit(&mut self, folder: &str, limit: usize) {
        // Entries are newest first. Removing a star lets the ordinary history
        // policy apply to that item, without disturbing the other folders.
        for item in self
            .items
            .iter_mut()
            .filter(|i| i.pinned && i.folder == folder)
            .skip(limit)
        {
            item.pinned = false;
            item.folder.clear();
        }
        self.trim();
    }

    pub fn drop_folder(&mut self, folder: &str) {
        let Some(name) = self.folder_name(folder).cloned() else {
            return;
        };
        self.folders.retain(|f| *f != name);
        self.folder_limits.remove(&name);
        for item in self.items.iter_mut().filter(|i| i.folder == name) {
            item.folder.clear();
        }
    }

    /// Predict both lost stars and actual removals before changing any item.
    /// An empty selection previews a folder limit change. Unpinning an individual
    /// item passes its ID as the selection and no destination.
    pub fn impact(
        &self,
        ids: &[u64],
        dest: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<u64>, Vec<u64>), &'static str> {
        let chosen: HashSet<_> = ids.iter().copied().collect();
        if limit != 0 && ids.len() > limit {
            return Err("В папке не хватит места. Увеличьте лимит");
        }
        if chosen.len() != ids.len()
            || self.items.iter().filter(|i| chosen.contains(&i.id)).count() != ids.len()
        {
            return Err("Список изменился. Выберите записи заново");
        }
        let mut spare = if limit == 0 {
            usize::MAX
        } else {
            limit - ids.len()
        };
        let mut unpinned = Vec::new();
        let mut pinned = 0;
        let mut pinned_bytes = 0;
        let mut ordinary = Vec::new();
        for i in &self.items {
            let stays_pinned = if chosen.contains(&i.id) {
                dest.is_some()
            } else if i.pinned && dest == Some(i.folder.as_str()) && limit != 0 {
                let keep = spare > 0;
                spare = spare.saturating_sub(1);
                keep
            } else {
                i.pinned
            };
            if stays_pinned {
                pinned += 1;
                pinned_bytes += payload_bytes(&i.data);
            } else {
                if i.pinned {
                    unpinned.push(i.id)
                }
                ordinary.push(i);
            }
        }
        if pinned > MAX_PINNED {
            return Err("В избранном можно хранить до 1024 записей");
        }
        let mut left = self.limit();
        let mut bytes = RECENT_BYTES.min(ALL_BYTES.saturating_sub(pinned_bytes));
        let mut deleted = Vec::new();
        for i in ordinary {
            let size = payload_bytes(&i.data);
            if left == 0 || size > bytes {
                deleted.push(i.id);
            } else {
                left -= 1;
                bytes -= size;
            }
        }
        Ok((unpinned, deleted))
    }

    /// Move all selected records before applying quota rules. A partial move
    /// can otherwise remove a later selected record before its turn.
    pub fn assign_many(&mut self, ids: &[u64], folder: &str) -> Result<(), &'static str> {
        let folder = folder.trim();
        let name = self
            .folder_name(folder)
            .cloned()
            .unwrap_or_else(|| folder.to_owned());
        let limit = self.folder_limit(&name);
        self.impact(ids, Some(&name), limit)?;
        if !name.is_empty() && !self.folders.contains(&name) && !self.create_folder(name.clone()) {
            return Err("Не удалось создать папку");
        }
        let order: HashMap<_, _> = ids
            .iter()
            .copied()
            .enumerate()
            .map(|(n, id)| (id, n))
            .collect();
        for item in self.items.iter_mut().filter(|i| order.contains_key(&i.id)) {
            item.pinned = true;
            item.folder.clone_from(&name);
        }
        if !name.is_empty() {
            self.items
                .sort_by_cached_key(|item| order.get(&item.id).copied().unwrap_or(usize::MAX));
        }
        if limit != 0 {
            self.enforce_folder_limit(&name, limit);
        }
        Ok(())
    }

    pub fn assign(&mut self, id: u64, folder: String) {
        let _ = self.assign_many(&[id], &folder);
    }

    pub fn filtered(&self, query: &str, pinned_only: bool, folder: &str) -> Vec<u64> {
        let query = query.trim().to_lowercase();
        let folder = folder.trim().to_lowercase();
        let matches = |s: &str| s.contains(&query) || s.to_lowercase().contains(&query);
        self.items
            .iter()
            .filter(|i| {
                (!pinned_only || i.pinned)
                    && (folder.is_empty() || i.folder.to_lowercase() == folder)
                    && (query.is_empty()
                        || matches(&i.source)
                        || matches(&i.folder)
                        || matches(&i.data.text)
                        || i.data.files.iter().any(|f| matches(f)))
            })
            .map(|i| i.id)
            .collect()
    }

    fn path() -> io::Result<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(invalid)?;
        Ok(base.join("LentaClip").join("history.dat"))
    }

    pub fn load() -> Self {
        Self::try_load().unwrap_or_else(|_| Self {
            load_failed: true,
            paused: true,
            ..Self::default()
        })
    }

    pub fn try_load() -> io::Result<Self> {
        Self::load_from(&Self::path()?)
    }

    fn load_from(path: &Path) -> io::Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let size = file.metadata()?.len();
        if size == 0 || size > DISK_LIMIT as u64 {
            return Err(invalid());
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.take((DISK_LIMIT + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size {
            return Err(invalid());
        }
        let clear = dpapi(&mut bytes, false)?;
        Self::decode(clear.bytes())
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&Self::path()?)
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        if self.load_failed {
            return Err(invalid());
        }
        let mut clear = self.encode()?;
        let encrypted = dpapi(&mut clear, true);
        wipe(&mut clear);
        drop(clear);
        let encrypted = encrypted?;
        let dir = path.parent().ok_or_else(invalid)?;
        fs::create_dir_all(dir)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp = dir.join(format!("history-{}-{stamp}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (move || {
            file.write_all(encrypted.bytes())?;
            file.sync_all()?;
            drop(file);
            Ok::<_, io::Error>(())
        })()
        .and_then(|_| fs::rename(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    // V2 adds the little-endian u32 recent limit after the theme and an
    // optional table of (folder index, limit) u32 pairs after the records.
    // Strings and byte vectors have a u32 byte length, arrays have a u32 count.
    fn encode(&self) -> io::Result<Vec<u8>> {
        if self.items.len() > ALL_LIMIT
            || self.items.iter().filter(|i| i.pinned).count() > MAX_PINNED
            || self.folders.len() > MAX_NAMES
            || self.excluded.len() > MAX_NAMES
            || self
                .folders
                .iter()
                .chain(&self.excluded)
                .any(|s| s.len() > MAX_NAME_BYTES)
            || self.items.iter().any(|i| {
                i.folder.len() > MAX_NAME_BYTES
                    || i.source.len() > MAX_NAME_BYTES
                    || i.data.files.len() > MAX_FILES
            })
        {
            return Err(invalid());
        }
        let bytes: usize = self.items.iter().map(|i| payload_bytes(&i.data)).sum();
        if bytes > ALL_BYTES {
            return Err(invalid());
        }
        let mut buf = Vec::with_capacity(bytes + 64 * self.items.len() + 1024);
        buf.extend_from_slice(MAGIC_V2);
        buf.extend([
            self.plain as u8,
            self.paused as u8,
            self.top as u8,
            self.win_v as u8,
            self.theme,
        ]);
        buf.extend((self.limit() as u32).to_le_bytes());
        put_strings(&mut buf, &self.folders);
        put_strings(&mut buf, &self.excluded);
        buf.extend((self.items.len() as u32).to_le_bytes());
        for item in &self.items {
            buf.extend(item.id.to_le_bytes());
            buf.extend(item.time.to_le_bytes());
            buf.push(item.pinned as u8);
            put(&mut buf, item.folder.as_bytes());
            put(&mut buf, item.source.as_bytes());
            let p = &item.data;
            put(&mut buf, p.text.as_bytes());
            put(&mut buf, &p.html);
            put(&mut buf, &p.rtf);
            put(&mut buf, &p.dib);
            put_strings(&mut buf, &p.files);
        }
        let quotas = self
            .folders
            .iter()
            .enumerate()
            .filter_map(|(index, name)| self.folder_limits.get(name).map(|&n| (index, n)))
            .collect::<Vec<_>>();
        if !quotas.is_empty() {
            buf.extend_from_slice(FOLDER_LIMITS);
            buf.extend((quotas.len() as u32).to_le_bytes());
            for (index, n) in quotas {
                buf.extend((index as u32).to_le_bytes());
                buf.extend((n as u32).to_le_bytes());
            }
        }
        Ok(buf)
    }

    fn decode(clear: &[u8]) -> io::Result<Self> {
        let mut r = Reader(clear);
        let has_limit = match r.take(MAGIC_V2.len())? {
            MAGIC_V1 => false,
            MAGIC_V2 => true,
            _ => return Err(invalid()),
        };
        let mut h = Self {
            plain: r.boolean()?,
            paused: r.boolean()?,
            top: r.boolean()?,
            win_v: r.boolean()?,
            theme: match r.take(1)?[0] {
                v @ 0..=2 => v,
                _ => return Err(invalid()),
            },
            recent_limit: if has_limit {
                match r.count(MAX_RECENT)? {
                    0 => return Err(invalid()),
                    n => Some(n),
                }
            } else {
                None
            },
            folders: r.strings(MAX_NAMES, MAX_NAME_BYTES)?,
            excluded: r.strings(MAX_NAMES, MAX_NAME_BYTES)?,
            ..Self::default()
        };
        let mut seen = HashSet::new();
        let mut remaining = ALL_BYTES;
        for _ in 0..r.count(if has_limit { ALL_LIMIT } else { MAX_PINNED })? {
            let id = r.u64()?;
            if id == 0 || id >= i64::MAX as u64 || !seen.insert(id) {
                return Err(invalid());
            }
            let item = Item {
                id,
                time: r.u64()?,
                pinned: r.boolean()?,
                folder: r.string(MAX_NAME_BYTES)?,
                source: r.string(MAX_NAME_BYTES)?,
                data: Payload {
                    text: r.string(RECENT_BYTES)?,
                    html: r.field(RECENT_BYTES)?.to_owned(),
                    rtf: r.field(RECENT_BYTES)?.to_owned(),
                    dib: r.field(RECENT_BYTES)?.to_owned(),
                    files: r.strings(MAX_FILES, RECENT_BYTES)?,
                },
            };
            let size = payload_bytes(&item.data);
            if size == 0 || size > RECENT_BYTES || size > remaining {
                return Err(invalid());
            }
            remaining -= size;
            h.items.push(item);
        }
        // Old v2 and v1 files have no folder table. Never apply a malformed
        // persisted limit that could implicitly unpin or erase records.
        if has_limit && !r.0.is_empty() {
            if r.take(FOLDER_LIMITS.len())? != FOLDER_LIMITS {
                return Err(invalid());
            }
            for _ in 0..r.count(h.folders.len())? {
                let index = r.count(MAX_NAMES)?;
                let name = h.folders.get(index).ok_or_else(invalid)?;
                let n = r.count(MAX_RECENT)?;
                if n == 0
                    || h.folder_count(name) > n
                    || h.folder_limits.insert(name.clone(), n).is_some()
                {
                    return Err(invalid());
                }
            }
        }
        if !r.0.is_empty() || h.items.iter().filter(|i| i.pinned).count() > MAX_PINNED {
            return Err(invalid());
        }
        NEXT_ID.fetch_max(seen.into_iter().max().unwrap_or(0) + 1, Ordering::Relaxed);
        h.trim();
        Ok(h)
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid LentaClip history")
}

fn put(dst: &mut Vec<u8>, bytes: &[u8]) {
    dst.extend((bytes.len() as u32).to_le_bytes());
    dst.extend_from_slice(bytes);
}

fn put_strings(dst: &mut Vec<u8>, values: &[String]) {
    dst.extend((values.len() as u32).to_le_bytes());
    for s in values {
        put(dst, s.as_bytes());
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.0.len() {
            return Err(invalid());
        }
        let (field, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(field)
    }

    fn boolean(&mut self) -> io::Result<bool> {
        match self.take(1)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid()),
        }
    }

    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn count(&mut self, limit: usize) -> io::Result<usize> {
        let n = u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize;
        if n > limit {
            Err(invalid())
        } else {
            Ok(n)
        }
    }

    fn field(&mut self, max_bytes: usize) -> io::Result<&'a [u8]> {
        let n = self.count(max_bytes)?;
        self.take(n)
    }

    fn string(&mut self, max_bytes: usize) -> io::Result<String> {
        std::str::from_utf8(self.field(max_bytes)?)
            .map(str::to_owned)
            .map_err(|_| invalid())
    }

    fn strings(&mut self, limit: usize, max_bytes: usize) -> io::Result<Vec<String>> {
        (0..self.count(limit)?)
            .map(|_| self.string(max_bytes))
            .collect()
    }
}

fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

struct LocalBlob(CRYPT_INTEGER_BLOB, bool);

impl LocalBlob {
    fn bytes(&self) -> &[u8] {
        // Constructed only after a successful DPAPI call. The slice stays
        // borrowed until its owning LocalBlob is dropped.
        unsafe { std::slice::from_raw_parts(self.0.pbData, self.0.cbData as usize) }
    }
}

impl Drop for LocalBlob {
    fn drop(&mut self) {
        unsafe {
            if self.1 {
                wipe(std::slice::from_raw_parts_mut(
                    self.0.pbData,
                    self.0.cbData as usize,
                ));
            }
            LocalFree(self.0.pbData.cast());
        }
    }
}

fn dpapi(bytes: &mut [u8], encrypt: bool) -> io::Result<LocalBlob> {
    if bytes.is_empty() || bytes.len() > DISK_LIMIT {
        return Err(invalid());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // The OS owns the encryption keys. Never specify CRYPTPROTECT_LOCAL_MACHINE.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if out.pbData.is_null() {
        return Err(invalid());
    }
    let blob = LocalBlob(out, !encrypt);
    if blob.0.cbData == 0 || blob.0.cbData as usize > DISK_LIMIT {
        return Err(invalid());
    }
    Ok(blob)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Payload {
        Payload {
            text: s.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn search_promote_pin_and_clear() {
        let mut h = History::default();
        assert!(h.add(text("Первый фрагмент"), "editor.exe".into()));
        let a = h.items[0].id;
        h.assign(a, " Адреса ".into());
        let file = Payload {
            files: vec![r"C:\Пример\Документ.PDF".into()],
            ..Default::default()
        };
        assert!(h.add(file, "Arke.exe".into()));
        let b = h.items[0].id;
        assert_eq!(h.filtered("", false, ""), vec![b, a]);
        assert_eq!(h.filtered("ПЕРвый", true, "адреса"), vec![a]);
        assert_eq!(h.filtered("документ.pdf", false, ""), vec![b]);
        assert_eq!(h.filtered("ARKE", false, ""), vec![b]);
        assert!(h.add(text("Первый фрагмент"), "app.exe".into()));
        assert_eq!(h.filtered("", false, ""), vec![a, b]);
        assert!(h.get(a).unwrap().pinned);
        assert_eq!(h.get(a).unwrap().folder, "Адреса");
        h.assign(b, "адреса".into());
        assert_eq!(h.folders, ["Адреса"]);
        h.toggle_pin(b);
        assert_eq!(h.get(b).unwrap().folder, "");
        h.clear_unpinned();
        assert_eq!(h.filtered("", true, ""), vec![a]);
        h.remove(a);
        assert!(h.items.is_empty());
    }

    #[test]
    fn empty_folders_and_limits_survive_index_changes() {
        let mut h = History::default();
        assert!(!h.create_folder("   ".into()));
        assert!(!h.create_folder("bad\nname".into()));
        assert!(h.create_folder(" Проекты ".into()));
        assert!(!h.create_folder("пРОеКтЫ".into()));
        assert!(h.create_folder("Шаблоны".into()));
        assert_eq!(h.folder_count("проекты"), 0);
        assert_eq!(h.folder_limit("проекты"), 0);
        h.set_folder_limit("проекты", 5);
        h.set_folder_limit("ШАБЛОНЫ", 11);
        let mut h = History::decode(&h.encode().unwrap()).unwrap();
        assert_eq!(h.folders, ["Проекты", "Шаблоны"]);
        assert_eq!(h.folder_limit("Проекты"), 5);
        h.drop_folder("проекты");
        assert_eq!(h.folder_limit("Проекты"), 0);
        let mut h = History::decode(&h.encode().unwrap()).unwrap();
        assert_eq!(h.folders, ["Шаблоны"]);
        assert_eq!(h.folder_limit("шаблоны"), 11);
        h.set_folder_limit("Шаблоны", 0);
        assert_eq!(
            History::decode(&h.encode().unwrap())
                .unwrap()
                .folder_limit("Шаблоны"),
            0
        );
    }

    #[test]
    fn assigned_item_is_newest_and_folder_overflow_loses_only_oldest_star() {
        let mut h = History::default();
        for value in ["old copy", "a", "b", "c", "other folder"] {
            assert!(h.add(text(value), String::new()));
        }
        let ids = h.filtered("", false, "");
        h.assign(ids[0], "Отдельно".into());
        h.create_folder("Работа".into());
        h.set_folder_limit("работа", 3);
        for &id in &ids[1..] {
            h.assign(id, "Работа".into());
        }
        assert_eq!(h.folder_count("РАБОТА"), 3);
        assert_eq!(h.filtered("", true, "Работа"), [ids[4], ids[3], ids[2]]);
        let old = h.get(ids[1]).unwrap();
        assert!(!old.pinned && old.folder.is_empty());
        assert_eq!(h.count_folder_trim("работа", 1), 2);
        assert_eq!(h.count_folder_trim("работа", 0), 0);
        h.set_folder_limit("работа", 1);
        assert_eq!(h.filtered("", true, "Работа"), [ids[4]]);
        assert_eq!(h.filtered("", true, "Отдельно"), [ids[0]]);
        for &id in &ids[1..4] {
            assert!(!h.get(id).unwrap().pinned);
        }
        h.drop_folder("Работа");
        assert_eq!(h.items.len(), 5);
        assert!(h.get(ids[4]).unwrap().pinned);
        assert!(h.get(ids[4]).unwrap().folder.is_empty());
        assert_eq!(h.filtered("", true, "Отдельно"), [ids[0]]);
    }

    #[test]
    fn preview_predicts_evicted_records_and_oversized_batch_does_nothing() {
        let mut h = History::default();
        h.set_limit(1);
        h.add(text("old"), String::new());
        let a = h.items[0].id;
        h.assign(a, "Dest".into());
        h.set_folder_limit("Dest", 1);
        h.add(text("from other folder"), String::new());
        let b = h.items[0].id;
        h.assign(b, "Source".into());
        h.add(text("recent"), String::new());
        let c = h.items[0].id;
        let before = h.encode().unwrap();
        assert_eq!(h.impact(&[b], Some("Dest"), 1), Ok((vec![a], vec![a])));
        assert_eq!(h.impact(&[a], None, 0), Ok((vec![a], vec![a])));
        assert!(h.assign_many(&[c, b], "Dest").is_err());
        assert!(h.assign_many(&[c, c], "Source").is_err());
        assert!(h.assign_many(&[b, 0], "Source").is_err());
        assert_eq!(h.encode().unwrap(), before);
        h.assign_many(&[b], "Dest").unwrap();
        assert_eq!(h.filtered("", false, ""), [b, c]);
        assert_eq!(h.filtered("", true, "Dest"), [b]);
    }

    #[test]
    fn batch_promotes_all_selected_before_demoting_old_entries() {
        let mut h = History::default();
        h.set_limit(1);
        for s in ["keep oldest", "demote middle", "move newest"] {
            h.add(text(s), String::new());
            h.assign(h.items[0].id, "A".into());
        }
        let ids = h.filtered("", true, "A");
        h.assign(ids[0], "B".into());
        h.set_folder_limit("A", 2);
        let batch = [ids[2], ids[0]];
        assert_eq!(h.impact(&batch, Some("A"), 2), Ok((vec![ids[1]], vec![])));
        h.assign_many(&batch, "A").unwrap();
        assert_eq!(h.filtered("", true, "A"), batch);
        assert!(!h.get(ids[1]).unwrap().pinned);
        assert_eq!(h.items.len(), 3);
    }

    #[test]
    fn pins_survive_eviction() {
        let mut h = History::default();
        assert_eq!(h.limit(), 100);
        h.add(text("шаблон"), String::new());
        let id = h.items[0].id;
        h.toggle_pin(id);
        for n in 0..125 {
            h.add(text(&format!("фрагмент {n}")), String::new());
        }
        assert_eq!(h.items.len(), 101);
        assert_eq!(h.items[0].data.text, "фрагмент 124");
        assert_eq!(h.items[99].data.text, "фрагмент 25");
        assert_eq!(h.items[100].id, id);
    }

    #[test]
    fn reducing_limit_preserves_interleaved_favourites_and_newest_items() {
        let mut h = History::default();
        for name in ["old pin", "oldest", "older", "second", "new pin", "first"] {
            assert!(h.add(text(name), String::new()));
            if name.ends_with("pin") {
                h.assign(h.items[0].id, "Примеры".into());
            }
        }
        let original = h.filtered("", false, "");
        let pins = h.filtered("", true, "Примеры");
        assert_eq!(h.count_to_trim(2), 2);
        assert_eq!(h.count_to_trim(0), 3);
        assert_eq!(h.count_to_trim(1000), 0);
        assert_eq!(h.filtered("", false, ""), original);
        h.set_limit(2);
        assert_eq!(h.limit(), 2);
        assert_eq!(
            h.filtered("", false, ""),
            [original[0], original[1], original[2], original[5]]
        );
        assert_eq!(h.filtered("", true, "Примеры"), pins);
        assert!(h.add(text("newest"), String::new()));
        assert_eq!(h.items[0].data.text, "newest");
        assert_eq!(h.items[1].id, original[0]);
        assert!(h.get(original[2]).is_none());
        h.set_limit(0);
        assert_eq!(h.limit(), 1);
        assert_eq!(h.items.len(), 3);
        assert_eq!(h.filtered("", true, "Примеры"), pins);
        let after = h.filtered("", false, "");
        h.set_limit(usize::MAX);
        assert_eq!(h.limit(), 1000);
        assert_eq!(h.filtered("", false, ""), after);
    }

    #[test]
    fn full_favourites_do_not_reduce_thousand_record_capacity() {
        let mut h = History::default();
        h.set_limit(1000);
        for n in 0..1024 {
            assert!(h.add(text(&format!("pin {n}")), String::new()));
            h.toggle_pin(h.items[0].id);
        }
        let pins = h.filtered("", true, "");
        assert_eq!(pins.len(), 1024);
        for n in 0..1001 {
            assert!(h.add(text(&format!("item {n}")), String::new()));
        }
        assert_eq!(h.items.len(), 2024);
        assert_eq!(h.items[0].data.text, "item 1000");
        assert_eq!(h.items[999].data.text, "item 1");
        assert_eq!(h.count_to_trim(999), 1);
        h.toggle_pin(h.items[0].id);
        assert!(!h.items[0].pinned);
        h.assign(pins[0], "Раздел".into());
        let saved = History::decode(&h.encode().unwrap()).unwrap();
        assert_eq!(saved.limit(), 1000);
        assert_eq!(saved.filtered("", true, ""), pins);
        assert_eq!(saved.filtered("", false, ""), h.filtered("", false, ""));
        assert_eq!(saved.get(pins[0]).unwrap().folder, "Раздел");
    }

    #[test]
    fn encrypted_v1_migration_preserves_records_and_preferences() -> io::Result<()> {
        // Build a fixture in the exact old layout, without the current encoder.
        // Version 1 has four booleans, one theme byte, then the folder array.
        let mut v1 = b"LentaClip\x01\x01\x00\x01\x01\x02".to_vec();
        put_strings(&mut v1, &["Работа".into()]);
        put_strings(&mut v1, &["private.exe".into()]);
        v1.extend(2u32.to_le_bytes());
        for (id, pinned, group, value) in [(2u64, 0u8, "", "Текст"), (1, 1, "Работа", "Шаблон")]
        {
            v1.extend(id.to_le_bytes());
            v1.extend(1_765_000_000u64.to_le_bytes());
            v1.push(pinned);
            put(&mut v1, group.as_bytes());
            put(&mut v1, b"app.exe");
            put(&mut v1, value.as_bytes());
            put(&mut v1, b"<b>example</b>");
            put(&mut v1, b"{rtf}");
            put(&mut v1, &[]);
            put_strings(&mut v1, &[]);
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("LentaClip-v1-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("mock-v1.dat");
        let encrypted = dpapi(&mut v1, true)?;
        fs::write(&path, encrypted.bytes())?;
        let mut h = History::load_from(&path)?;
        assert_eq!(fs::read(&path)?, encrypted.bytes());
        assert_eq!(h.limit(), 100);
        assert!(h.plain && !h.paused && h.top && h.win_v);
        assert_eq!(h.theme, 2);
        assert_eq!(h.folders, ["Работа"]);
        assert_eq!(h.folder_limit("Работа"), 0);
        assert_eq!(h.excluded, ["private.exe"]);
        assert_eq!(h.filtered("", false, ""), [2, 1]);
        assert_eq!(h.filtered("", true, "Работа"), [1]);
        h.set_limit(731);
        h.save_to(&path)?;
        let restored = History::load_from(&path)?;
        assert_eq!(restored.limit(), 731);
        let v2 = restored.encode()?;
        assert_eq!(&v2[..10], b"LentaClip\x02");
        assert_eq!(&v2[10..15], &v1[10..15]);
        assert_eq!(&v2[15..19], &731u32.to_le_bytes());
        assert_eq!(&v2[19..], &v1[15..]);
        h.set_folder_limit("Работа", 3);
        h.save_to(&path)?;
        let with_quota = History::load_from(&path)?;
        assert_eq!(with_quota.folder_limit("Работа"), 3);
        assert_eq!(with_quota.limit(), 731);
        assert_eq!(with_quota.filtered("", false, ""), [2, 1]);
        assert_eq!(with_quota.filtered("", true, "Работа"), [1]);
        fs::remove_file(path)?;
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn invalid_stored_limit_is_rejected_instead_of_silently_removing_history() {
        let mut v2 = History::default().encode().unwrap();
        let field = MAGIC_V2.len() + 5;
        for value in [0u32, 1001, u32::MAX] {
            v2[field..field + 4].copy_from_slice(&value.to_le_bytes());
            assert!(History::decode(&v2).is_err());
        }
    }

    #[test]
    fn exclusions_and_sensitive_values() {
        let mut h = History::default();
        h.excluded.push("Editor".into());
        assert!(!h.add(text("example"), r"C:\Apps\EDITOR.EXE".into()));
        assert!(!h.add(text("ordinary string"), "KeePassXC.exe".into()));
        h.paused = true;
        assert!(!h.add(text("example"), "other.exe".into()));
        h.paused = false;
        for secret in [
            "349 730",
            "128304",
            "Код подтверждения 4121",
            "Пароль: пример",
            "Gh6+9qeL9AxmP",
            "authorization: Bearer sample",
        ] {
            assert!(sensitive_text(secret));
            assert!(!h.add(text(secret), String::new()));
        }
        assert!(h.items.is_empty());
        for ordinary in [
            "Вставить сюда",
            "Текст с номером 123456",
            "2026",
            "1",
            "a@b.test",
        ] {
            assert!(!sensitive_text(ordinary));
        }
    }

    #[test]
    fn raw_round_trip_rejects_truncation_and_extra_data() {
        let mut h = History {
            top: true,
            plain: true,
            theme: 2,
            ..Default::default()
        };
        let rich = Payload {
            text: "Строка 🌲".to_owned(),
            html: b"<b>x</b>\0".to_vec(),
            rtf: b"{rtf}".to_vec(),
            ..Default::default()
        };
        h.add(rich.clone(), "browser.exe".into());
        h.assign(h.items[0].id, "Работа".into());
        h.add(
            Payload {
                dib: vec![0, 1, 2, 0],
                ..Default::default()
            },
            String::new(),
        );
        h.excluded = vec!["private.exe".into()];
        let mut bytes = h.encode().unwrap();
        let decoded = History::decode(&bytes).unwrap();
        assert!(decoded.top && decoded.plain && !decoded.win_v);
        assert_eq!(decoded.theme, 2);
        assert_eq!(decoded.excluded, h.excluded);
        assert_eq!(decoded.items[0].data.dib, [0, 1, 2, 0]);
        assert_eq!(decoded.items[1].data, rich);
        assert_eq!(decoded.encode().unwrap(), bytes);
        for n in 0..bytes.len() {
            assert!(History::decode(&bytes[..n]).is_err());
        }
        bytes.push(1);
        assert!(History::decode(&bytes).is_err());
        bytes.pop();
        bytes[MAGIC_V2.len() + 9..MAGIC_V2.len() + 13].fill(0xff);
        assert!(History::decode(&bytes).is_err());
    }

    #[test]
    fn dpapi_round_trip_and_atomic_replace_without_real_history() -> io::Result<()> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("LentaClip-test-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("test.dat");
        let mut h = History::load_from(&path)?;
        let marker = "Mock item for local DPAPI test";
        h.add(text(marker), String::new());
        h.save_to(&path)?;
        let file = fs::read(&path)?;
        assert!(!file.windows(marker.len()).any(|w| w == marker.as_bytes()));
        let restored = History::load_from(&path)?;
        assert_eq!(restored.items[0].data.text, marker);
        h.clear_unpinned();
        h.save_to(&path)?;
        assert!(History::load_from(&path)?.items.is_empty());
        fs::remove_file(path)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
