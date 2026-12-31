//! GitHub user avatars for commit authors, cached in memory and on disk.
//! Always falls back immediately to a circular monogram badge so rendering
//! never blocks on the network.
use super::*;
use std::{
    process::{Command, Stdio},
    time::Duration,
};

const AVATAR_PX: f32 = 24.;
const DISK_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_BYTES: usize = 500_000;
const MAX_CACHE: usize = 512;
const MAX_IN_FLIGHT: usize = 4;

enum Entry {
    Loading,
    Ready(platform::Picture),
    Missing,
}

#[derive(Default)]
pub struct Cache {
    by_key: HashMap<String, Entry>,
    in_flight: usize,
}

impl Cache {
    pub fn get(&self, email: &str) -> Option<&platform::Picture> {
        let key = normalize(email);
        match self.by_key.get(&key) {
            Some(Entry::Ready(pic)) => Some(pic),
            _ => None,
        }
    }

    pub fn needs_fetch(&self, email: &str) -> bool {
        let key = normalize(email);
        !key.is_empty()
            && self.by_key.len() < MAX_CACHE
            && self.in_flight < MAX_IN_FLIGHT
            && !self.by_key.contains_key(&key)
    }

    fn mark_loading(&mut self, key: String) {
        self.by_key.insert(key, Entry::Loading);
        self.in_flight += 1;
    }

    fn finish(&mut self, key: String, picture: Option<platform::Picture>) {
        self.in_flight = self.in_flight.saturating_sub(1);
        let entry = match picture {
            Some(pic) => Entry::Ready(pic),
            None => Entry::Missing,
        };
        self.by_key.insert(key, entry);
    }
}

fn normalize(email: &str) -> String {
    email.trim().to_ascii_lowercase()
}

/// Extract a direct GitHub avatar URL when the commit uses a GitHub noreply address.
pub(crate) fn noreply_avatar_url(email: &str) -> Option<String> {
    let lower = normalize(email);
    let local = lower.strip_suffix("@users.noreply.github.com")?;
    if let Some((id, _)) = local.split_once('+')
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
    {
        return Some(format!("https://avatars.githubusercontent.com/u/{id}?s=64"));
    }
    if !local.is_empty()
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Some(format!("https://github.com/{local}.png?size=64"));
    }
    None
}

fn is_safe_segment(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn is_safe_hash(s: &str) -> bool {
    (4..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Extract `(owner, repo)` from a normalized GitHub remote URL like `https://github.com/owner/repo`.
pub(crate) fn github_repo(remote: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(remote).ok()?;
    let host = parsed.host_str()?;
    if !host.eq_ignore_ascii_case("github.com") {
        return None;
    }
    let mut segs = parsed.path_segments()?.filter(|s| !s.is_empty());
    let owner = segs.next()?;
    let repo = segs.next()?.trim_end_matches(".git");
    if !is_safe_segment(owner) || !is_safe_segment(repo) {
        return None;
    }
    Some((owner.to_owned(), repo.to_owned()))
}

fn fnv1a_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn disk_cache_path(key: &str) -> PathBuf {
    home()
        .join("Library/Caches/Found/avatars")
        .join(format!("{}.img", fnv1a_hex(key)))
}

fn read_cached_avatar(key: &str) -> Option<platform::Picture> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    let path = disk_cache_path(key);
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .ok()?;
    let meta = file.metadata().ok()?;
    let age = meta.modified().ok()?.elapsed().ok()?;
    if !meta.is_file() || age > DISK_TTL || meta.len() == 0 || meta.len() as usize > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return None;
    }
    platform::avatar(&bytes, AVATAR_PX)
}

fn write_cached_avatar(key: &str, bytes: &[u8]) {
    let path = disk_cache_path(key);
    let Some(parent) = path.parent() else { return };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let tmp = parent.join(format!(".{}.{}.tmp", fnv1a_hex(key), std::process::id()));
    if fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

fn curl_bytes(url: &str, headers: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args([
        "--disable",
        "--silent",
        "--fail",
        "--location",
        "--max-redirs",
        "5",
        "--connect-timeout",
        "6",
        "--max-time",
        "10",
        "--max-filesize",
        &MAX_BYTES.to_string(),
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
    ]);
    for header in headers {
        cmd.args(["-H", header]);
    }
    cmd.arg("--").arg(url).stdin(Stdio::null());
    let out = cmd.output().ok()?;
    if !out.status.success() || out.stdout.is_empty() || out.stdout.len() > MAX_BYTES {
        return None;
    }
    Some(out.stdout)
}

fn sized_avatar_url(raw: &str) -> Option<String> {
    let mut parsed = url::Url::parse(raw.trim()).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "avatars.githubusercontent.com" && host != "github.com" {
        return None;
    }
    if !parsed.query_pairs().any(|(k, _)| k == "s" || k == "size") {
        parsed.query_pairs_mut().append_pair("s", "64");
    }
    Some(parsed.into())
}

fn lookup_via_gh(owner: &str, repo: &str, hash: &str) -> Option<String> {
    if !is_safe_segment(owner) || !is_safe_segment(repo) || !is_safe_hash(hash) {
        return None;
    }
    let endpoint = format!("repos/{owner}/{repo}/commits/{hash}");
    let mut cmd = Command::new(github::find_gh()?);
    cmd.current_dir("/")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    for key in ["GH_DEBUG", "DEBUG", "GH_HOST", "GH_REPO", "CLICOLOR_FORCE"] {
        cmd.env_remove(key);
    }
    let out = cmd
        .args([
            "api",
            "--hostname",
            "github.com",
            &endpoint,
            "--jq",
            ".author.avatar_url // empty",
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    sized_avatar_url(&String::from_utf8_lossy(&out.stdout))
}

fn lookup_via_api(owner: &str, repo: &str, hash: &str) -> Option<String> {
    if !is_safe_segment(owner) || !is_safe_segment(repo) || !is_safe_hash(hash) {
        return None;
    }
    let url = format!("https://api.github.com/repos/{owner}/{repo}/commits/{hash}");
    let bytes = curl_bytes(
        &url,
        &[
            "Accept: application/vnd.github+json",
            "User-Agent: Found",
        ],
    )?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let raw = value.get("author")?.get("avatar_url")?.as_str()?;
    sized_avatar_url(raw)
}

fn resolve_and_fetch(
    email_key: &str,
    commit_hash: &str,
    remote: Option<&str>,
) -> Option<platform::Picture> {
    if cfg!(test) || cfg!(feature = "snapshots") {
        return None;
    }
    if let Some(cached) = read_cached_avatar(email_key) {
        return Some(cached);
    }
    let url = noreply_avatar_url(email_key).or_else(|| {
        let (owner, repo) = github_repo(remote?)?;
        lookup_via_gh(&owner, &repo, commit_hash)
            .or_else(|| lookup_via_api(&owner, &repo, commit_hash))
    })?;
    let bytes = curl_bytes(&url, &["User-Agent: Found"])?;
    let pic = platform::avatar(&bytes, AVATAR_PX)?;
    write_cached_avatar(email_key, &bytes);
    Some(pic)
}

/// Up to two uppercase initials from an author name or email.
pub(crate) fn initials(author: &str, email: &str) -> String {
    let words: Vec<_> = author
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let chars: Vec<char> = match words.as_slice() {
        [first, .., last] => first
            .chars()
            .next()
            .into_iter()
            .chain(last.chars().next())
            .collect(),
        [only] => only.chars().take(1).collect(),
        [] => email
            .chars()
            .find(|c| c.is_alphanumeric())
            .into_iter()
            .collect(),
    };
    let out: String = chars.into_iter().flat_map(char::to_uppercase).collect();
    if out.is_empty() { "?".into() } else { out }
}

pub(crate) fn tint_for(seed: &str, dark: bool) -> (Rgba, Rgba) {
    const PALETTE: [u32; 8] = [
        0x3B82F6, // blue
        0x10B981, // emerald
        0x8B5CF6, // violet
        0xF59E0B, // amber
        0xEC4899, // pink
        0x06B6D4, // cyan
        0xF97316, // orange
        0x6366F1, // indigo
    ];
    let mut h: usize = 5381;
    for b in seed.bytes() {
        h = h.wrapping_mul(33).wrapping_add(usize::from(b));
    }
    let base = rgb(PALETTE[h % PALETTE.len()]);
    let bg = theme::part(base, if dark { 0.28 } else { 0.16 });
    let fg = if dark {
        rgb(0xF3F4F6)
    } else {
        theme::readable(base, &[theme::over(bg, look().window)], 4.5)
    };
    (bg, fg)
}

impl Browser {
    /// Ensure GitHub avatars for the given commits are queued to load in the background.
    pub(crate) fn ensure_avatars<'a>(
        &mut self,
        remote: Option<String>,
        commits: impl IntoIterator<Item = &'a graph::Commit>,
        cx: &mut Cx,
    ) {
        let mut to_fetch: Vec<(String, String)> = vec![];
        for c in commits {
            let key = normalize(&c.email);
            if self.projects.avatars.needs_fetch(&key) {
                self.projects.avatars.mark_loading(key.clone());
                to_fetch.push((key, c.hash.to_string()));
            }
        }
        for (key, hash) in to_fetch {
            let remote = remote.clone();
            let task = cx.background_executor().spawn(async move {
                let pic = resolve_and_fetch(&key, &hash, remote.as_deref());
                (key, pic)
            });
            cx.spawn(async move |this, cx| {
                let (key, pic) = task.await;
                this.update(cx, |app, cx| {
                    app.projects.avatars.finish(key, pic);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Circular GitHub avatar for a commit author, with a crisp initials badge fallback.
    pub(crate) fn author_avatar(&self, c: &graph::Commit, side: f32) -> Div {
        let t = look();
        if let Some(pic) = self.projects.avatars.get(&c.email) {
            return div()
                .size(px(side))
                .flex_shrink_0()
                .rounded_full()
                .overflow_hidden()
                .border(px(0.5))
                .border_color(t.line)
                .child(pic.show_round(side));
        }
        let seed = if c.email.is_empty() {
            c.author.as_ref()
        } else {
            c.email.as_ref()
        };
        let (bg, fg) = tint_for(seed, t.dark);
        let letters = initials(&c.author, &c.email);
        row()
            .size(px(side))
            .flex_shrink_0()
            .justify_center()
            .rounded_full()
            .bg(bg)
            .border(px(0.5))
            .border_color(theme::part(fg, 0.22))
            .text_color(fg)
            .text_size(px((side * 0.44).max(7.5)))
            .font_weight(FontWeight::SEMIBOLD)
            .child(letters)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn noreply_emails_map_to_github_avatars() {
        assert_eq!(
            noreply_avatar_url("96883352+chescofishy@users.noreply.github.com").as_deref(),
            Some("https://avatars.githubusercontent.com/u/96883352?s=64")
        );
        assert_eq!(
            noreply_avatar_url("ChescoFishy@users.noreply.github.com").as_deref(),
            Some("https://github.com/chescofishy.png?size=64")
        );
        assert_eq!(noreply_avatar_url("someone@example.com"), None);
    }

    #[::core::prelude::v1::test]
    fn github_remote_parsing() {
        assert_eq!(
            github_repo("https://github.com/ChescoFishy/found"),
            Some(("ChescoFishy".into(), "found".into()))
        );
        assert_eq!(
            github_repo("https://github.com/ChescoFishy/found.git"),
            Some(("ChescoFishy".into(), "found".into()))
        );
        assert_eq!(github_repo("https://gitlab.com/a/b"), None);
    }

    #[::core::prelude::v1::test]
    fn author_initials_handle_single_and_multi_word_names() {
        assert_eq!(initials("ChescoFishy", ""), "C");
        assert_eq!(initials("Ada Lovelace", ""), "AL");
        assert_eq!(initials("", "dev@example.com"), "D");
    }
}
