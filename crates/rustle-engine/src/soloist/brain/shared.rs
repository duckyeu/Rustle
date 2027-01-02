//! Listening together with others. Spotify leads then: anybody in the group may change the
//! song, and all of them see the same songs waiting. So nothing is timed, stopped or
//! started by itself here, and whatever song begins is the right one.

use super::*;

/// More waiting songs than these are not kept in mind.
const MOST: usize = 50;

#[derive(Default)]
pub(super) struct Shared {
    pub(super) role: Role,
    /// The songs that wait for everybody, the next one first.
    waiting: Vec<Uri>,
    /// The first one among them, if Rustle handed it over so that the music goes on.
    fed: Option<Uri>,
    /// Skipped on the way to another song.
    passing: Option<Uri>,
    /// The listener has left a group, and nobody knows what Soloist still holds.
    pub(super) is_uncertain: bool,
}

impl Brain {
    pub(super) fn is_shared(&self) -> bool {
        self.shared.role != Role::Alone
    }

    pub(super) fn is_first_waiting(&self, uri: Uri) -> bool {
        self.shared.fed == Some(uri) || self.shared.waiting.first() == Some(&uri)
    }

    pub(super) fn share(&mut self, role: Role, out: &mut Outputs) {
        let before = std::mem::replace(&mut self.shared.role, role);
        if before == role {
            return;
        }
        match role {
            Role::Alone => self.part(before, out),
            Role::Host | Role::Guest => self.meet(out),
        }
    }

    fn meet(&mut self, out: &mut Outputs) {
        (self.hold, self.quiet_until, self.intruder) = (false, 0, None);
        let queued: Vec<Uri> = std::mem::take(&mut self.queued).into();
        if self.shared.role == Role::Guest {
            (self.wanted, self.next, self.ending) = (None, None, Ending::No);
        } else {
            if self.ending != Ending::Finished {
                self.ending = Ending::No;
            }
            // What was handed over just before this now waits for everybody.
            self.next.take_if(|next| queued.contains(next));
            (self.shared.fed, self.shared.waiting) = (queued.first().copied(), queued);
        }
        self.ask_queue(out);
        self.top_up(out);
    }

    /// Rustle decides alone again and goes on with the songs that still wait.
    fn part(&mut self, before: Role, out: &mut Outputs) {
        let shared = std::mem::take(&mut self.shared);
        self.foreign = false;
        if before == Role::Host {
            self.queued = shared.waiting.into();
        } else {
            self.shared.is_uncertain = true;
        }
        if self.ready() {
            keep_order(out);
        }
    }

    pub(super) fn ask_queue(&self, out: &mut Outputs) {
        if self.is_shared() && self.ready() {
            send_with(out, "get_queue", "limit", 0);
        }
    }

    pub(super) fn hear_queue(&mut self, upcoming: &Value, out: &mut Outputs) {
        let Some(upcoming) = upcoming.as_array().filter(|_| self.is_shared()) else { return };
        // The host sees the rest of the list in Rustle. A guest only knows it from here.
        let is_guest = self.shared.role == Role::Guest;
        let waits = |entry: &&Value| match entry["source"].as_str() {
            Some("queue") => true,
            Some("context") => is_guest,
            _ => false,
        };
        let uri = |entry: &Value| entry["item"]["uri"].as_str()?.parse().ok();
        self.shared.waiting = upcoming.iter().filter(waits).filter_map(uri).take(MOST).collect();
        self.tell_waiting(out);
        self.top_up(out);
    }

    fn tell_waiting(&self, out: &mut Outputs) {
        tell(out, Event::Coming(self.shared.waiting.clone()));
    }

    /// Hands over the next song as soon as nothing else waits, so that the songs of the
    /// others never come after more than one of Rustle's.
    pub(super) fn top_up(&mut self, out: &mut Outputs) {
        let is_free = self.shared.role == Role::Host && self.shared.fed.is_none() && self.shared.waiting.is_empty();
        let plays = self.ready() && self.active && self.song.is_some() && self.ending != Ending::Finished;
        if !is_free || !plays || self.wanted.is_some() {
            return;
        }
        if let Some(next) = self.next.take() {
            self.shared.fed = Some(next);
            self.enqueue(next, out);
        }
    }

    /// What follows once the songs that wait are over.
    pub(super) fn plan(&mut self, next: Option<Uri>, out: &mut Outputs) {
        self.next = next.filter(|next| self.shared.fed != Some(*next));
        self.top_up(out);
    }

    pub(super) fn enqueue(&mut self, uri: Uri, out: &mut Outputs) {
        if self.is_shared() {
            send_with(out, "add_to_queue", "uri", uri.to_string());
            self.shared.waiting.push(uri);
            self.tell_waiting(out);
        }
    }

    pub(super) fn skip(&mut self, forward: bool, now: u64, out: &mut Outputs) {
        match self.shared.role {
            Role::Alone => {}
            Role::Host if forward && self.shared.waiting.is_empty() && self.next.is_some() => {
                let next = self.next.take();
                next.into_iter().for_each(|next| self.start_for_all(next, 0, true, now, out));
            }
            Role::Host | Role::Guest => send(out, if forward { "skip_next" } else { "skip_prev" }),
        }
    }

    /// Plays a song at once. The songs of the others go on waiting, but the one that Rustle
    /// handed over would only be in the way.
    pub(super) fn start_for_all(&mut self, uri: Uri, position: u64, playing: bool, now: u64, out: &mut Outputs) {
        self.ending = Ending::No;
        self.shared.passing = None;
        let until = self.ready().then_some(now + START_LIMIT);
        self.wanted = Some(Wanted { uri, position, playing, until, was_next: false });
        if !self.ready() {
            return;
        }
        if !self.active {
            send(out, "activate");
        }
        let first = self.shared.waiting.first().copied();
        if first == Some(uri) {
            send(out, "skip_next");
            return send(out, "play");
        }
        if first.is_some() && first == self.shared.fed {
            send(out, "skip_next");
            self.shared.passing = self.shared.fed.take();
            self.shared.waiting.remove(0);
        }
        send_with(out, "play", "uri", uri.to_string());
    }

    /// Whoever chose this song, all of them hear it.
    pub(super) fn follow(&mut self, uri: Uri, length: Option<u64>, now: u64, out: &mut Outputs) {
        if self.wanted.is_none() || self.shared.passing != Some(uri) {
            self.wanted = None;
            self.begin(uri, length, now, out);
        }
    }

    /// A song has begun, so it and those before it no longer wait.
    pub(super) fn passed(&mut self, uri: Uri, out: &mut Outputs) {
        (self.shared.is_uncertain, self.shared.passing) = (false, None);
        if !self.is_shared() {
            return;
        }
        if let Some(place) = self.shared.waiting.iter().position(|waiting| *waiting == uri) {
            self.shared.waiting.drain(..=place);
        }
        // This also forgets a song that was handed over but taken out by somebody.
        let waiting = &self.shared.waiting;
        self.shared.fed.take_if(|fed| !waiting.contains(fed));
        self.tell_waiting(out);
        self.top_up(out);
    }

    /// Soloist has ended, and its queue with it.
    pub(super) fn forget_waiting(&mut self) {
        self.shared.waiting.clear();
        (self.shared.fed, self.shared.passing) = (None, None);
    }
}
