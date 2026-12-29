//! Update checks against the GitHub releases API.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError};
use eframe::egui;
use serde::{Deserialize, Serialize};

pub const REPO: &str = "https://github.com/mokargas/liltmd";
const API_URL: &str = "https://api.github.com/repos/mokargas/liltmd/releases/latest";
const USER_AGENT: &str = "LiltMD";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BODY: u64 = 64 * 1024;
const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const RETRY_INTERVAL_SECS: u64 = 60 * 60;

/// Seconds since the Unix epoch, saturating at zero if the clock is earlier.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

static INSTALLED: std::sync::LazyLock<semver::Version> = std::sync::LazyLock::new(|| {
    semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version")
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: semver::Version,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub automatic: bool,
    pub last_checked: Option<u64>,
    pub last_failed: Option<u64>,
    pub skipped: Option<String>,
    #[serde(deserialize_with = "crate::config::default_if_invalid")]
    pub available: Option<Release>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            automatic: true,
            last_checked: None,
            last_failed: None,
            skipped: None,
            available: None,
        }
    }
}

impl Preferences {
    pub fn notification(&self) -> Option<&Release> {
        if !self.automatic {
            return None;
        }
        let release = self.available.as_ref()?;
        if release.version <= *INSTALLED {
            return None;
        }
        if let Some(skipped) = self.skipped.as_deref() {
            if skipped == release.version.to_string() {
                return None;
            }
        }
        Some(release)
    }

    pub fn due(&self, now: u64) -> bool {
        self.automatic
            && self
                .last_checked
                .is_none_or(|last| now.saturating_sub(last) >= CHECK_INTERVAL_SECS)
            && self
                .last_failed
                .is_none_or(|last| now.saturating_sub(last) >= RETRY_INTERVAL_SECS)
    }
}

pub struct Updates {
    tx: Sender<Result<Release, ()>>,
    rx: Receiver<Result<Release, ()>>,
    checking: bool,
}

impl Default for Updates {
    fn default() -> Self {
        let (tx, rx) = bounded(1);
        Self {
            tx,
            rx,
            checking: false,
        }
    }
}

impl Updates {
    pub fn start(&mut self, ctx: &egui::Context) {
        if self.checking {
            return;
        }
        self.checking = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("liltmd-update-check".into())
            .spawn(move || {
                let result = fetch_latest();
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        if spawned.is_err() {
            let _ = self.tx.try_send(Err(()));
        }
    }

    pub fn checking(&self) -> bool {
        self.checking
    }

    pub fn poll(&mut self, prefs: &mut Preferences) -> Option<Result<(), ()>> {
        if !self.checking {
            return None;
        }
        match self.rx.try_recv() {
            Ok(Ok(release)) => {
                self.checking = false;
                apply_release(prefs, release, now());
                Some(Ok(()))
            }
            Err(TryRecvError::Empty) => None,
            Ok(Err(())) | Err(TryRecvError::Disconnected) => {
                self.checking = false;
                prefs.last_failed = Some(now());
                Some(Err(()))
            }
        }
    }
}

fn apply_release(prefs: &mut Preferences, release: Release, now: u64) {
    prefs.last_checked = Some(now);
    prefs.last_failed = None;
    if release.version > *INSTALLED {
        prefs.available = Some(release);
    } else {
        prefs.available = None;
    }
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

fn parse_tag(tag: &str) -> Option<semver::Version> {
    let rest = tag.strip_prefix('v')?;
    let version = semver::Version::parse(rest).ok()?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return None;
    }
    Some(version)
}

fn parse_release(json: &str) -> Option<Release> {
    let raw: RawRelease = serde_json::from_str(json).ok()?;
    if raw.draft || raw.prerelease {
        return None;
    }
    let version = parse_tag(&raw.tag_name)?;
    Some(Release {
        version,
        notes: raw.body.unwrap_or_default(),
    })
}

fn fetch_latest() -> Result<Release, ()> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .max_redirects(0)
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();
    let mut response = agent
        .get(API_URL)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|_| ())?;
    if response.status().as_u16() != 200 {
        return Err(());
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string()
        .map_err(|_| ())?;
    parse_release(&body).ok_or(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(s: &str) -> semver::Version {
        semver::Version::parse(s).unwrap()
    }

    fn release(s: &str) -> Release {
        Release {
            version: version(s),
            notes: "notes".into(),
        }
    }

    fn newer_than_installed() -> semver::Version {
        let mut v = INSTALLED.clone();
        v.minor += 1;
        v.patch = 0;
        v.pre = semver::Prerelease::EMPTY;
        v.build = semver::BuildMetadata::EMPTY;
        v
    }

    #[test]
    fn defaults_are_automatic_and_empty() {
        let prefs = Preferences::default();
        assert!(prefs.automatic);
        assert_eq!(prefs.last_checked, None);
        assert_eq!(prefs.skipped, None);
        assert_eq!(prefs.available, None);
    }

    #[test]
    fn preferences_serde_defaults_and_round_trip() {
        let parsed: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed, Preferences::default());
        let parsed: Preferences =
            serde_json::from_str(r#"{"automatic":false,"last_checked":42}"#).unwrap();
        assert!(!parsed.automatic);
        assert_eq!(parsed.last_checked, Some(42));
        assert_eq!(parsed.skipped, None);
        assert_eq!(parsed.available, None);

        let mut prefs = Preferences::default();
        prefs.skipped = Some("9.9.9".into());
        let rel = release("9.9.9");
        prefs.available = Some(rel.clone());
        let json = serde_json::to_string(&prefs).unwrap();
        let back: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(back, prefs);
        assert_eq!(back.available, Some(rel));
    }

    #[test]
    fn config_defaults_updates_and_reads_old_config() {
        let cfg = crate::config::Config::default();
        assert_eq!(cfg.updates, Preferences::default());
        let old: crate::config::Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.updates, Preferences::default());
    }

    #[test]
    fn parsing_accepts_only_stable_v_tags() {
        assert_eq!(parse_tag("v1.2.3"), Some(version("1.2.3")));
        assert_eq!(parse_tag("1.2.3"), None);
        assert_eq!(parse_tag("v1.2"), None);
        assert_eq!(parse_tag("v1.2.3-rc.1"), None);
        assert_eq!(parse_tag("v1.2.3+build"), None);
        assert_eq!(parse_tag(" v1.2.3"), None);
        assert_eq!(parse_tag("v01.2.3"), None);

        let rel = parse_release(r#"{"tag_name":"v2.0.0","body":"changes","draft":false}"#).unwrap();
        assert_eq!(rel.version, version("2.0.0"));
        assert_eq!(rel.notes, "changes");
        let no_body = parse_release(r#"{"tag_name":"v2.0.0"}"#).unwrap();
        assert_eq!(no_body.notes, "");
        assert!(parse_release(r#"{"tag_name":"nightly"}"#).is_none());
        assert!(parse_release(r#"{"tag_name":"v1.2.3","draft":true}"#).is_none());
        assert!(parse_release(r#"{"tag_name":"v1.2.3","prerelease":true}"#).is_none());
        assert_eq!(
            parse_release(r#"{"tag_name":"v1.2.3","body":null}"#)
                .unwrap()
                .notes,
            ""
        );
        assert!(parse_release("not json").is_none());
    }

    #[test]
    fn due_enforces_24_hours_since_success() {
        let mut prefs = Preferences::default();
        assert!(prefs.due(1000));
        prefs.last_checked = Some(1000);
        assert!(!prefs.due(1000));
        assert!(!prefs.due(1000 + CHECK_INTERVAL_SECS - 1));
        assert!(prefs.due(1000 + CHECK_INTERVAL_SECS));
        assert!(prefs.due(1000 + CHECK_INTERVAL_SECS + 500));
        assert!(!prefs.due(999));
        prefs.automatic = false;
        assert!(!prefs.due(1000 + CHECK_INTERVAL_SECS));
    }

    #[test]
    fn notification_filters_disabled_installed_and_skipped() {
        let newer = newer_than_installed();
        let mut prefs = Preferences {
            available: Some(Release {
                version: newer.clone(),
                notes: "new".into(),
            }),
            ..Preferences::default()
        };
        assert_eq!(prefs.notification(), prefs.available.as_ref());

        prefs.automatic = false;
        assert_eq!(prefs.notification(), None);
        prefs.automatic = true;

        prefs.skipped = Some(newer.to_string());
        assert_eq!(prefs.notification(), None);
        prefs.skipped = Some("0.0.1".into());
        assert!(prefs.notification().is_some());

        prefs.skipped = None;
        prefs.available = Some(release(env!("CARGO_PKG_VERSION")));
        assert_eq!(prefs.notification(), None);
        prefs.available = Some(release("0.0.1"));
        assert_eq!(prefs.notification(), None);
        prefs.available = None;
        assert_eq!(prefs.notification(), None);
    }

    #[test]
    fn apply_release_caches_only_newer_and_stamps_last_checked() {
        let mut prefs = Preferences::default();
        let newer = newer_than_installed();
        apply_release(&mut prefs, release("0.0.1"), 5);
        assert_eq!(prefs.last_checked, Some(5));
        assert_eq!(prefs.available, None);

        let mut prefs = Preferences::default();
        apply_release(
            &mut prefs,
            Release {
                version: newer.clone(),
                notes: "new".into(),
            },
            10,
        );
        assert_eq!(prefs.last_checked, Some(10));
        assert_eq!(prefs.available.as_ref().unwrap().version, newer);
        assert_eq!(prefs.notification().unwrap().notes, "new");

        let mut prefs = Preferences {
            last_checked: Some(10),
            available: Some(release(&newer.to_string())),
            skipped: Some(newer.to_string()),
            ..Preferences::default()
        };
        apply_release(&mut prefs, release(&newer.to_string()), 20);
        assert_eq!(prefs.last_checked, Some(20));
        assert_eq!(prefs.available.as_ref().unwrap().version, newer);
        assert_eq!(prefs.skipped.as_deref(), Some(newer.to_string().as_str()));
        assert_eq!(prefs.notification(), None);
    }

    #[test]
    fn failed_check_delays_automatic_retry_across_restarts() {
        let mut prefs = Preferences::default();
        let mut updates = Updates {
            checking: true,
            ..Default::default()
        };
        updates.tx.try_send(Err(())).unwrap();
        let before = now();
        assert_eq!(updates.poll(&mut prefs), Some(Err(())));
        let restored: Preferences =
            serde_json::from_value(serde_json::to_value(prefs).unwrap()).unwrap();
        assert_eq!(restored.last_checked, None);
        assert!(!restored.due(before + 3599));
        assert!(restored.due(now() + 3600));
    }

    #[test]
    fn poll_success_failure_and_idle() {
        let mut updates = Updates::default();
        let mut prefs = Preferences::default();
        assert!(updates.poll(&mut prefs).is_none());
        assert!(!updates.checking());

        updates.checking = true;
        updates
            .tx
            .try_send(Ok(release(&newer_than_installed().to_string())))
            .unwrap();
        assert!(updates.checking());
        assert_eq!(updates.poll(&mut prefs), Some(Ok(())));
        assert!(!updates.checking());
        assert!(prefs.last_checked.is_some());
        assert_eq!(
            prefs.available.as_ref().unwrap().version,
            newer_than_installed()
        );
        assert!(updates.poll(&mut prefs).is_none());

        let cached = prefs.clone();
        updates.checking = true;
        updates.tx.try_send(Err(())).unwrap();
        assert_eq!(updates.poll(&mut prefs), Some(Err(())));
        assert!(!updates.checking());
        assert!(prefs.last_failed.take().is_some());
        assert_eq!(prefs, cached);
    }
}
