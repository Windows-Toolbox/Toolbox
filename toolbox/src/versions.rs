//! What the Toolbox knows about newer versions: `data\updates.json` (DESIGN.md 9). A file of its own – no setting, and not
//! part of an export. It outlives the agent, so that a restart neither forgets what was found nor asks GitHub again.

use std::collections::BTreeMap;
use std::time::Duration;

use kit::t;
use kit::update::compare_versions;
use serde::{Deserialize, Serialize};

/// After a day without one, a look is due again …
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// … and between two of them there is at least this much time, whatever happens: GitHub answers 60 times an hour only.
const GAP: Duration = Duration::from_secs(15 * 60);
/// After a look that failed – the PC has just started and has no network yet – the next ones come this soon, then every hour.
const AGAIN: [Duration; 3] = [Duration::from_secs(60), Duration::from_secs(5 * 60), Duration::from_secs(15 * 60)];
const HOUR: Duration = Duration::from_secs(60 * 60);

/// "1 update available", "3 updates available".
pub fn updates_text(count: usize) -> String {
    if count == 1 { t!("updates.one") } else { t!("updates.many", count = count) }
}

/// `data\updates.json`, held by `kit::settings::Settings`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct File {
    /// The last look that worked, in seconds since 1970; 0 = never …
    pub looked: u64,
    /// … and as it is shown, `2026-12-22 19:31`.
    pub at: String,
    /// What it found, by program id (`library::OWN_ID`: the Toolbox).
    pub newer: BTreeMap<String, Version>,
    /// What was new in the version that came with an update, until the user has seen it.
    pub news: BTreeMap<String, Version>,
}

/// A version and what is new in it, in plain words ("" = the release does not say).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Version {
    pub version: String,
    pub notes: String,
}

impl File {
    /// How long until GitHub is to be asked, `Duration::ZERO` = now. `wanted`: the Toolbox has started or its window came
    /// back; without that only the day counts. `failed`: how many looks in a row have failed, the last one `since` ago.
    pub fn wait(&self, now: u64, wanted: bool, failed: Option<(usize, Duration)>) -> Duration {
        if let Some((times, since)) = failed.filter(|(times, _)| *times > 0) {
            return AGAIN.get(times - 1).copied().unwrap_or(HOUR).saturating_sub(since);
        }
        // Never, or in the future: somebody has set the clock back.
        if self.looked == 0 || self.looked > now {
            return Duration::ZERO;
        }
        let since = Duration::from_secs(now - self.looked);
        (if wanted { GAP } else { DAY }).saturating_sub(since)
    }

    /// What is newer than the version that is installed, for these programs (id, installed version).
    pub fn newer_than<'a>(&self, installed: impl Iterator<Item = (&'a str, &'a str)>) -> BTreeMap<String, Version> {
        let newer = |(id, version): (&str, &str)| self.newer.get(id).filter(|v| compare_versions(&v.version, version).is_gt()).map(|v| (id.to_string(), v.clone()));
        installed.filter_map(newer).collect()
    }

    /// The news about exactly the versions that are installed.
    pub fn news_of<'a>(&self, installed: impl Iterator<Item = (&'a str, &'a str)>) -> BTreeMap<String, Version> {
        installed.filter_map(|(id, version)| self.news.get(id).filter(|v| v.version == version).map(|v| (id.to_string(), v.clone()))).collect()
    }

    /// `id` was updated to this version. Without a word about it there is no news.
    pub fn updated(&mut self, id: &str, version: Version) {
        self.newer.remove(id);
        self.news.remove(id);
        if !version.notes.is_empty() {
            self.news.insert(id.to_string(), version);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(version: &str, notes: &str) -> Version {
        Version { version: version.into(), notes: notes.into() }
    }

    #[test]
    fn when_to_look() {
        let file = File { looked: 1_000_000, ..Default::default() };
        let minutes = |n: u64| Duration::from_secs(n * 60);
        let at = |later: u64, wanted| file.wait(1_000_000 + later * 60, wanted, None);
        // The Toolbox has started, or its window came back.
        assert_eq!([at(0, true), at(5, true), at(15, true), at(600, true)], [minutes(15), minutes(10), Duration::ZERO, Duration::ZERO]);
        // Nothing happened: once a day.
        assert_eq!([at(15, false), at(24 * 60 - 1, false), at(24 * 60, false), at(100_000, false)], [minutes(24 * 60 - 15), minutes(1), Duration::ZERO, Duration::ZERO]);
        for wanted in [true, false] {
            assert_eq!(File::default().wait(5, wanted, None), Duration::ZERO, "never yet");
            assert_eq!(file.wait(999_999, wanted, None), Duration::ZERO, "the clock was set back");
        }
        // It failed: soon again, then less often – also if the window comes back meanwhile.
        for wanted in [true, false] {
            let after = |times, since: u64| file.wait(1_000_000, wanted, Some((times, minutes(since))));
            assert_eq!([after(1, 0), after(1, 1), after(2, 0), after(3, 5), after(4, 0), after(40, 30)], [minutes(1), Duration::ZERO, minutes(5), minutes(10), minutes(60), minutes(30)]);
        }
        assert_eq!(file.wait(1_000_000, true, Some((0, minutes(9)))), minutes(15), "the last one worked");
    }

    #[test]
    fn what_was_found_counts_until_it_is_installed() {
        let newer = [("a".to_string(), version("1.10", "Notes")), ("b".to_string(), version("2.0", "")), ("gone".to_string(), version("9", ""))].into();
        let mut file = File { newer, ..Default::default() };
        let found = |file: &File, a: &str| file.newer_than([("a", a), ("b", "2.0"), ("c", "1")].into_iter()).into_iter().map(|(id, v)| format!("{id} {}", v.version)).collect::<Vec<_>>();
        assert_eq!(found(&file, "1.9"), ["a 1.10"]);
        assert!(found(&file, "1.10").is_empty() && found(&file, "2").is_empty(), "installed by hand meanwhile");

        file.updated("a", version("1.10", "Notes"));
        file.updated("b", version("2.0", ""));
        assert_eq!(file.newer.keys().collect::<Vec<_>>(), ["gone"]);
        let news = |a: &str| file.news_of([("a", a), ("b", "2.0")].into_iter()).len();
        assert_eq!((news("1.10"), news("1.11")), (1, 0), "only about the version that is there");
    }
}
