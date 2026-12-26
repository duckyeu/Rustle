//! Listening together: who is in the group, and what the player and Spotify are told when
//! that changes. The songs belong to everybody then, so anybody may change what plays.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rustle_core::engine::{Command, Role};
use rustle_core::{Track, Uri};
use rustle_spotify::{Group, Member, Together};

use super::App;
use crate::{demo, playback};

/// How often to see who is there.
const EVERY: Duration = Duration::from_secs(10);
/// The same after something went wrong.
const LATER: Duration = Duration::from_secs(30);
/// Asks once more before believing that the group is over.
const SOON: Duration = Duration::from_secs(2);

/// What Spotify is being asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Starting,
    Joining,
    Leaving,
}

/// A song that waits for everybody. Its name may still be on the way.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub uri: Uri,
    pub track: Option<Track>,
}

#[derive(Default)]
pub struct Party {
    pub group: Option<Group>,
    pub busy: Option<Busy>,
    pub failed: Option<Arc<str>>,
    /// The link of a friend, as far as it is typed or pasted.
    pub link: String,
    /// Whether the card for all of this is on screen.
    pub is_open: bool,
    /// The next one first.
    pub waiting: Vec<Waiting>,
    /// When the group began, for its entrance.
    pub since: Option<Instant>,
    /// What the player was told. The group itself may still be on its way.
    role: Role,
    look_at: Option<Instant>,
    /// Spotify knew nothing of the group when it was asked last.
    is_doubtful: bool,
}

fn role_of(group: Option<&Group>) -> Role {
    match group {
        None => Role::Alone,
        Some(group) if group.host => Role::Host,
        Some(_) => Role::Guest,
    }
}

/// What to tell the listener about a change in the group.
fn told(ask: &Together, before: Option<&Group>, now: Option<&Group>) -> Option<String> {
    let host = |group: &Group| group.members.iter().find(|member| member.host).map(|member| member.name.to_string());
    match (before, now) {
        (None, None) => None,
        (None, Some(now)) if now.host => None,
        (None, Some(now)) => Some(match host(now) {
            Some(name) => format!("You are listening together with {name}"),
            None => "You are listening together".into(),
        }),
        (Some(before), None) => Some(match ask {
            Together::Leave if before.host => "The group is over".into(),
            Together::Leave => "You left the group".into(),
            _ => "The group is over. Your own songs go on when you press play.".into(),
        }),
        (Some(before), Some(now)) => {
            let missing = |from: &Group, member: &&Member| !from.members.iter().any(|other| other.id == member.id);
            let count = |people: Vec<&Member>, what: &str| match &people[..] {
                [] => None,
                [one] => Some(format!("{} {what}", one.name)),
                more => Some(format!("{} people {what}", more.len())),
            };
            let came = now.members.iter().filter(|member| missing(before, member)).collect();
            let went = before.members.iter().filter(|member| missing(now, member)).collect();
            count(came, "joined").or_else(|| count(went, "left"))
        }
    }
}

impl App {
    pub fn is_shared(&self) -> bool {
        self.party.role != Role::Alone
    }

    pub fn is_guest(&self) -> bool {
        self.party.role == Role::Guest
    }

    pub(super) fn is_host(&self) -> bool {
        self.party.role == Role::Host
    }

    pub(super) fn look_in(&mut self, time: Duration) {
        self.party.look_at = Some(Instant::now() + time);
    }

    /// Sees who is there when it is time for that.
    pub(super) fn look_around(&mut self) {
        let Some(at) = self.party.look_at else { return };
        match at.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
            Some(left) => self.post.ctx.request_repaint_after(left + Duration::from_millis(20)),
            None => {
                self.party.look_at = None;
                self.gather(Together::Look);
            }
        }
    }

    fn device(&self) -> Option<String> {
        if self.is_demo { Some("demo".into()) } else { playback::device(self.folder.join("soloist")) }
    }

    /// Opens or closes the card, which shows the group as it is right now.
    pub(super) fn show_friends(&mut self, open: bool) {
        self.party.is_open = open;
        self.party.failed = None;
        if open && self.party.busy.is_none() {
            self.look_in(Duration::ZERO);
        }
    }

    pub(super) fn gather(&mut self, ask: Together) {
        let Some(device) = self.device() else {
            if ask != Together::Look {
                self.party.failed = Some("The player is not ready yet. Play a song here first.".into());
            }
            return;
        };
        let busy = match &ask {
            Together::Start => Some((Busy::Starting, Role::Host)),
            Together::Join(_) => Some((Busy::Joining, Role::Guest)),
            Together::Leave => Some((Busy::Leaving, self.party.role)),
            Together::Look | Together::Remove(_) | Together::Add(_) => None,
        };
        if let Some((busy, role)) = busy {
            (self.party.busy, self.party.failed) = (Some(busy), None);
            if busy == Busy::Starting {
                self.command(Command::Activate);
            }
            self.share(role);
        }
        if self.is_demo {
            let answer = demo::together(&ask, self.party.group.as_ref());
            if let Together::Add(song) = ask {
                self.command(Command::Enqueue(song));
            }
            self.gathered(ask, answer);
        } else {
            self.ask(|library| library.together(ask, device));
        }
    }

    pub(super) fn gathered(&mut self, ask: Together, answer: Result<Option<Group>, Arc<str>>) {
        match (&ask, answer) {
            (Together::Add(_), Ok(_)) => self.say("Added for everybody"),
            (Together::Add(_), Err(reason)) => self.say(format!("That did not work. {reason}")),
            (Together::Look, Err(_)) => self.look_in(LATER),
            // Something newer has been asked meanwhile.
            (Together::Look, Ok(_)) if self.party.busy.is_some() => {}
            (Together::Look, Ok(None)) if self.party.group.is_some() && !self.party.is_doubtful => {
                self.party.is_doubtful = true;
                self.look_in(SOON);
            }
            (_, Ok(group)) => {
                self.party.busy = None;
                self.meet(&ask, group);
            }
            (_, Err(reason)) => {
                (self.party.busy, self.party.failed) = (None, Some(reason));
                self.share(role_of(self.party.group.as_ref()));
                if self.party.group.is_some() {
                    self.look_in(EVERY);
                }
            }
        }
    }

    /// Takes in the group as it is now.
    fn meet(&mut self, ask: &Together, group: Option<Group>) {
        self.party.is_doubtful = false;
        let role = role_of(group.as_ref());
        let before = std::mem::replace(&mut self.party.group, group);
        if let Some(text) = told(ask, before.as_ref(), self.party.group.as_ref()) {
            self.say(text);
        }
        if before.is_none() && self.party.group.is_some() {
            self.party.since = Some(Instant::now());
            self.party.link.clear();
        }
        self.share(role);
        if self.party.group.is_some() {
            self.look_in(EVERY);
        }
    }

    /// Tells the player who decides about the music from now on.
    fn share(&mut self, role: Role) {
        let before = std::mem::replace(&mut self.party.role, role);
        if before == role {
            return;
        }
        if self.dj.on {
            self.dj_off();
            self.dj.line = "I'll take a break while you listen together.".into();
        }
        self.command(Command::Share(role));
        let waiting = std::mem::take(&mut self.party.waiting);
        if before == Role::Host && role == Role::Alone {
            // What was still waiting belongs to the listener again.
            self.queue.settle(waiting.into_iter().filter_map(|song| song.track).collect());
        }
        self.announce_next();
    }

    /// A player that was started again knows nothing of the group.
    pub(super) fn share_again(&self) {
        if self.is_shared() {
            self.command(Command::Share(self.party.role));
        }
    }

    pub(super) fn disband(&mut self) {
        self.share(Role::Alone);
        self.party = Party::default();
        self.named.clear();
    }

    /// The songs that wait for everybody have changed.
    pub(super) fn coming(&mut self, songs: Vec<Uri>) {
        let old = std::mem::take(&mut self.party.waiting);
        let name = |uri: Uri| {
            let track = old.iter().find(|song| song.uri == uri).and_then(|song| song.track.clone());
            Waiting { uri, track: track.or_else(|| self.known(uri).cloned()) }
        };
        let waiting: Vec<Waiting> = songs.into_iter().map(name).collect();
        let unknown = waiting.iter().filter(|song| song.track.is_none()).map(|song| song.uri).collect();
        self.party.waiting = waiting;
        self.look_up(unknown);
    }

    /// Adds a song for everybody.
    pub(super) fn add_for_all(&mut self, track: Track) {
        let song = track.uri;
        self.named.insert(song, Some(track));
        if self.is_guest() {
            self.gather(Together::Add(song));
        } else {
            self.command(Command::Enqueue(song));
            self.say("Added for everybody");
        }
    }

    /// Whether the first of the listener's own next songs waits for everybody already.
    pub fn is_first_shared(&self) -> bool {
        let first = self.queue.added().next().or_else(|| self.queue.upcoming().next());
        first.is_some_and(|track| self.party.waiting.iter().any(|song| song.uri == track.uri))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(host: bool, names: &[&str]) -> Group {
        let member = |(i, name): (usize, &&str)| Member {
            id: (*name).into(),
            name: (*name).into(),
            images: Arc::default(),
            host: i == 0,
            you: (i == 0) == host,
        };
        let members = names.iter().enumerate().map(member).collect();
        Group { id: "g".into(), host, link: None, members, most: 32 }
    }

    #[test]
    fn tells_who_comes_and_goes() {
        let told = |ask: Together, before: Option<&[&str]>, now: Option<&[&str]>, host| {
            let of = |names: Option<&[&str]>| names.map(|names| group(host, names));
            told(&ask, of(before).as_ref(), of(now).as_ref()).unwrap_or_default()
        };
        assert_eq!(told(Together::Start, None, Some(&["Me"]), true), "", "the card shows it");
        let joined = told(Together::Join(String::new()), None, Some(&["Ann", "Me"]), false);
        assert_eq!(joined, "You are listening together with Ann");
        assert_eq!(told(Together::Look, Some(&["Me"]), Some(&["Me", "Bo"]), true), "Bo joined");
        assert_eq!(told(Together::Look, Some(&["Me"]), Some(&["Me", "Bo", "Cy"]), true), "2 people joined");
        assert_eq!(told(Together::Look, Some(&["Me", "Bo"]), Some(&["Me"]), true), "Bo left");
        assert_eq!(told(Together::Look, Some(&["Me", "Bo"]), Some(&["Me", "Bo"]), true), "");
        assert_eq!(told(Together::Leave, Some(&["Ann", "Me"]), None, false), "You left the group");
        assert!(told(Together::Look, Some(&["Ann", "Me"]), None, false).starts_with("The group is over"));
    }
}
