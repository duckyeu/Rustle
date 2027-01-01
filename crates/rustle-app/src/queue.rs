//! What plays now and what plays next.

use std::collections::VecDeque;

use rustle_core::{Track, Uri};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Default)]
pub struct Queue {
    list: Vec<Track>,
    /// The playing order, as places in `list`.
    order: Vec<usize>,
    at: usize,
    /// Added by hand. Plays before the list goes on.
    added: VecDeque<Track>,
    current: Option<Track>,
    pub shuffle: bool,
    pub repeat: Repeat,
    seed: u64,
}

impl Queue {
    pub fn current(&self) -> Option<&Track> {
        self.current.as_ref()
    }

    /// Starts a list at one of its songs. Without `start`, shuffle picks the first one.
    pub fn play(&mut self, list: Vec<Track>, start: Option<usize>, seed: u64) -> Option<Track> {
        self.seed = seed;
        self.list = list;
        self.order = (0..self.list.len()).filter(|&i| self.list[i].playable).collect();
        self.at = 0;
        if self.shuffle {
            self.mix(start);
        } else if let Some(start) = start {
            self.at = self.order.iter().position(|&i| i >= start).unwrap_or(0);
        }
        self.current = self.order.get(self.at).map(|&i| self.list[i].clone());
        self.current.clone()
    }

    /// More songs of the list that plays, which was not here as a whole yet. They follow at
    /// its end, or get mixed into what is still to come.
    pub fn extend(&mut self, more: Vec<Track>) {
        let from = self.list.len();
        self.list.extend(more);
        let next = (self.at + 1).min(self.order.len());
        for i in from..self.list.len() {
            if !self.list[i].playable {
                continue;
            }
            let last = self.order.len();
            self.order.push(i);
            if self.shuffle {
                let place = next + self.random(last - next + 1);
                self.order.swap(place, last);
            }
        }
    }

    /// Something that started without this queue, for example from a phone.
    pub fn replace(&mut self, track: Track) {
        (self.list, self.order, self.at) = (vec![track.clone()], vec![0], 0);
        self.current = Some(track);
    }

    pub fn add(&mut self, track: Track) {
        self.added.push_back(track);
    }

    pub fn remove_added(&mut self, index: usize) {
        self.added.remove(index);
    }

    /// A number below another one (xorshift).
    fn random(&mut self, below: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % below as u64) as usize
    }

    /// Fisher-Yates. `first` keeps its song at the front.
    fn mix(&mut self, first: Option<usize>) {
        for i in (1..self.order.len()).rev() {
            let place = self.random(i + 1);
            self.order.swap(i, place);
        }
        if let Some(place) = first.and_then(|first| self.order.iter().position(|&i| i == first)) {
            self.order.swap(0, place);
        }
        self.at = 0;
    }

    pub fn set_shuffle(&mut self, shuffle: bool, seed: u64) {
        if self.shuffle == shuffle {
            return;
        }
        (self.shuffle, self.seed) = (shuffle, seed | 1);
        let Some(&now) = self.order.get(self.at) else { return };
        if shuffle {
            self.mix(Some(now));
        } else {
            self.order.sort_unstable();
            self.at = self.order.iter().position(|&i| i == now).unwrap_or(0);
        }
    }

    /// What follows by itself when the current song ends.
    pub fn next(&self) -> Option<&Track> {
        if self.repeat == Repeat::One {
            return self.current.as_ref();
        }
        self.after()
    }

    fn after(&self) -> Option<&Track> {
        let wrapped = || (self.repeat != Repeat::Off).then(|| self.order.first()).flatten();
        let place = || self.order.get(self.at + 1).or_else(wrapped);
        self.added.front().or_else(|| Some(&self.list[*place()?]))
    }

    /// Moves on: `by_hand` when the listener skips, which leaves a repeated song.
    pub fn advance(&mut self, by_hand: bool) -> Option<Track> {
        if self.repeat == Repeat::One && !by_hand {
            return self.current.clone();
        }
        let next = self.after()?.clone();
        if self.added.pop_front().is_none() {
            self.at = if self.at + 1 < self.order.len() { self.at + 1 } else { 0 };
        }
        self.current = Some(next.clone());
        Some(next)
    }

    /// Goes straight to one of the songs that come next, counted over [`Self::added`] and
    /// then [`Self::upcoming`].
    pub fn jump(&mut self, index: usize) -> Option<Track> {
        if index < self.added.len() {
            self.added.drain(..index);
            self.current = self.added.pop_front();
        } else {
            let at = self.at + 1 + index - self.added.len();
            self.current = Some(self.list[*self.order.get(at)?].clone());
            self.at = at;
        }
        self.current.clone()
    }

    pub fn back(&mut self) -> Option<Track> {
        let here = self.order.get(self.at).map(|&i| &self.list[i]);
        // After a song that is not from the list, the one before it is where the list was.
        if here.map(|track| track.uri) == self.current.as_ref().map(|track| track.uri) {
            self.at = self.at.checked_sub(1)?;
        }
        self.current = self.order.get(self.at).map(|&i| self.list[i].clone());
        self.current.clone()
    }

    /// Something from outside that plays now. The list goes on after it.
    pub fn visit(&mut self, track: Track) {
        self.current = Some(track);
    }

    /// Moves to a song that somebody else started, if it is one of the songs here. It is
    /// taken out of its place, so that it is not played again later.
    pub fn follow(&mut self, uri: Uri) -> bool {
        if self.current.as_ref().is_some_and(|track| track.uri == uri) {
            return true;
        }
        if let Some(index) = self.added.iter().position(|track| track.uri == uri) {
            self.current = self.added.remove(index);
            return true;
        }
        let is_it = |place: usize| self.order.get(place).is_some_and(|&i| self.list[i].uri == uri);
        let later = (self.at + 1..self.order.len()).find(|&place| is_it(place));
        if let Some(place) = later {
            self.at += 1;
            self.order[self.at..=place].rotate_right(1);
        } else if self.after().is_some_and(|track| track.uri == uri) {
            self.at = 0; // The list begins again.
        } else if self.at > 0 && is_it(self.at - 1) {
            self.at -= 1;
        } else if !is_it(self.at) {
            return false;
        }
        self.current = self.order.get(self.at).map(|&i| self.list[i].clone());
        true
    }

    /// Puts the songs that still wait for a group in front of everything else. One of them
    /// may be the next of the list, which moves on then.
    pub fn settle(&mut self, mut waiting: Vec<Track>) {
        if self.repeat == Repeat::One {
            let now = self.current.as_ref().map(|track| track.uri);
            waiting.retain(|track| Some(track.uri) != now);
        }
        if self.after().is_some_and(|next| waiting.iter().any(|track| track.uri == next.uri))
            && self.added.pop_front().is_none()
        {
            self.at = if self.at + 1 < self.order.len() { self.at + 1 } else { 0 };
        }
        waiting.into_iter().rev().for_each(|track| self.added.push_front(track));
    }

    pub fn added(&self) -> impl ExactSizeIterator<Item = &Track> {
        self.added.iter()
    }

    pub fn upcoming(&self) -> impl ExactSizeIterator<Item = &Track> {
        self.order.iter().skip(self.at + 1).map(|&i| &self.list[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::track;

    fn list(count: usize) -> Vec<Track> {
        (0..count).map(track).collect()
    }

    fn rest(queue: &mut Queue) -> Vec<String> {
        std::iter::from_fn(|| queue.advance(false)).take(50).map(|track| track.name.to_string()).collect()
    }

    #[test]
    fn jumps_to_a_song_that_comes_later() {
        let songs: Vec<Track> = (0..8).map(crate::demo::track).collect();
        let mut queue = Queue::default();
        queue.play(songs[..5].to_vec(), Some(0), 1);
        (5..8).for_each(|i| queue.add(songs[i].clone()));
        assert_eq!(queue.jump(1).unwrap().uri, songs[6].uri);
        assert_eq!((queue.added().len(), queue.upcoming().len()), (1, 4), "what was passed over is gone");
        assert_eq!(queue.jump(3).unwrap().uri, songs[3].uri);
        assert_eq!((queue.added().len(), queue.upcoming().len()), (1, 1), "songs added by hand still wait");
        assert!(queue.jump(9).is_none());
        assert_eq!(queue.current().unwrap().uri, songs[3].uri);
    }

    #[test]
    fn songs_that_arrive_later_join_the_list() {
        let mut songs = list(40);
        songs[12].playable = false;
        let mut queue = Queue::default();
        queue.play(songs[..10].to_vec(), Some(8), 1);
        queue.extend(songs[10..20].to_vec());
        let expected: Vec<&str> = [9, 10, 11].into_iter().chain(13..20).map(|i| &*songs[i].name).collect();
        assert_eq!(rest(&mut queue), expected);

        // Shuffled, they are mixed into what is still to come.
        let mut early = 0;
        for seed in 1..=60 {
            queue = Queue { shuffle: true, ..Queue::default() };
            queue.play(songs[..10].to_vec(), Some(3), seed);
            let now = queue.advance(true).unwrap();
            queue.extend(songs[20..30].to_vec());
            assert_eq!(queue.current(), Some(&now));
            let rest = rest(&mut queue);
            let all: std::collections::HashSet<&String> = rest.iter().collect();
            assert_eq!((rest.len(), all.len()), (18, 18), "every song comes once");
            let is_new = |name: &&String| songs[20..30].iter().any(|song| *song.name == ***name);
            early += rest[..9].iter().filter(is_new).count();
        }
        // 5 of the 10 would be in the first half on average.
        assert!((240..360).contains(&early), "{early} of 600");
    }

    #[test]
    fn plays_in_order_and_skips_what_cannot_be_played() {
        let mut songs = list(5);
        songs[3].playable = false;
        let mut queue = Queue::default();
        assert_eq!(queue.play(songs.clone(), Some(1), 1), Some(songs[1].clone()));
        assert_eq!(rest(&mut queue), [&*songs[2].name, &*songs[4].name]);
        assert!(queue.next().is_none());
        assert_eq!(queue.play(songs.clone(), Some(3), 1), Some(songs[4].clone()));
        assert!(queue.play(Vec::new(), None, 1).is_none() && queue.advance(true).is_none() && queue.back().is_none());
    }

    #[test]
    fn songs_added_by_hand_come_first_and_the_list_goes_on() {
        let songs = list(9);
        let mut queue = Queue::default();
        queue.play(songs[..3].to_vec(), Some(0), 1);
        queue.add(songs[7].clone());
        assert_eq!(rest(&mut queue), [&*songs[7].name, &*songs[1].name, &*songs[2].name]);
        assert_eq!(queue.back(), Some(songs[1].clone()));
        queue.add(songs[8].clone());
        queue.advance(true);
        assert_eq!(queue.back(), Some(songs[1].clone()), "the one that played before");
    }

    #[test]
    fn follows_a_song_that_somebody_else_chose() {
        let songs = list(8);
        let mut queue = Queue::default();
        queue.play(songs[..5].to_vec(), Some(1), 1);
        queue.add(songs[7].clone());
        assert!(queue.follow(songs[1].uri) && queue.follow(songs[7].uri), "the current one, and one added by hand");
        assert!(queue.follow(songs[3].uri));
        assert_eq!(rest(&mut queue), [&*songs[2].name, &*songs[4].name], "each song only once");
        assert!(queue.follow(songs[2].uri), "one back");
        assert!(!queue.follow(songs[6].uri), "never heard of it");
        queue.visit(songs[6].clone());
        assert_eq!((queue.current(), queue.next()), (Some(&songs[6]), Some(&songs[4])));
        assert!(queue.follow(songs[2].uri), "back to the list");
        queue.follow(songs[4].uri);
        assert!(!queue.follow(songs[1].uri), "the list is over");
        queue.repeat = Repeat::All;
        assert!(queue.follow(songs[0].uri) && queue.upcoming().len() == 4, "it begins again");
    }

    #[test]
    fn takes_over_what_a_group_still_waited_for() {
        let songs = list(9);
        let mut queue = Queue::default();
        queue.play(songs[..4].to_vec(), Some(0), 1);
        // Rustle's own next song and one of a friend.
        queue.settle(vec![songs[1].clone(), songs[8].clone()]);
        let names = |places: &[usize]| places.iter().map(|&i| songs[i].name.to_string()).collect::<Vec<_>>();
        assert_eq!(rest(&mut queue), names(&[1, 8, 2, 3]));
        queue.play(songs[..3].to_vec(), Some(0), 1);
        queue.add(songs[5].clone());
        queue.settle(vec![songs[7].clone(), songs[5].clone()]);
        assert_eq!(rest(&mut queue), names(&[7, 5, 1, 2]));
        queue.settle(Vec::new());
        assert!(queue.next().is_none());
    }

    #[test]
    fn shuffle_plays_everything_once_and_can_be_undone() {
        let songs = list(20);
        let mut queue = Queue::default();
        queue.play(songs.clone(), Some(4), 1);
        queue.set_shuffle(true, 99);
        assert_eq!(queue.current(), Some(&songs[4]));
        let mut names: Vec<String> = queue.upcoming().map(|track| track.name.to_string()).collect();
        assert_ne!(names, songs[5..].iter().map(|track| track.name.to_string()).collect::<Vec<_>>());
        assert_eq!(names.len(), 19);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 19);
        queue.set_shuffle(false, 1);
        assert_eq!(queue.next(), Some(&songs[5]));
    }

    #[test]
    fn repeats() {
        let songs = list(2);
        let mut queue = Queue { repeat: Repeat::One, ..Queue::default() };
        queue.play(songs.clone(), Some(0), 1);
        assert_eq!(queue.advance(false), Some(songs[0].clone()));
        assert_eq!(queue.advance(true), Some(songs[1].clone()));
        queue.repeat = Repeat::All;
        assert_eq!(queue.advance(false), Some(songs[0].clone()));
    }
}
