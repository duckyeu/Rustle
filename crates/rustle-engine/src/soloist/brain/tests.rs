use super::*;

/// Made-up songs, told apart by one letter.
fn song(letter: char) -> Uri {
    format!("spotify:track:{}", String::from(letter).repeat(22)).parse().unwrap()
}

/// Plays the part of Soloist and the app, with a clock moved by hand.
struct Table {
    brain: Brain,
    now: u64,
    log: Vec<Output>,
}

const LENGTH: u64 = 100_000;

impl Table {
    fn new() -> Self {
        let mut table = Self { brain: Brain::default(), now: 1_000_000, log: Vec::new() };
        table.hear(json!({ "type": "auth_state", "logged_in": true, "is_active": true }));
        table.log.clear();
        table
    }

    fn feed(&mut self, input: Input) {
        let out = self.brain.handle(input, self.now);
        self.log.extend(out);
    }

    fn hear(&mut self, message: Value) {
        self.feed(Input::Heard(message));
    }

    /// Runs the clock, waking the brain exactly when it asked for it.
    fn wait(&mut self, time: u64) {
        let until = self.now + time;
        let mut wakes = 0;
        while let Some(at) = self.brain.deadline().filter(|at| *at <= until) {
            self.now = self.now.max(at);
            self.feed(Input::Tick);
            wakes += 1;
            assert!(wakes < 20, "wakes up again and again");
        }
        self.now = until;
    }

    fn load(&mut self, item: Uri, next: Option<Uri>) {
        self.feed(Input::Do(Command::Load { item, position: Duration::ZERO, playing: true, next }));
    }

    fn plays(&mut self, uri: Uri) {
        let item = json!({ "uri": uri.to_string(), "decorations": { "playback": { "duration_ms": LENGTH } } });
        self.hear(json!({ "type": "track_changed", "item": item }));
        self.hear(json!({ "type": "playback_changed", "status": "playing" }));
        self.at(0, 1.0);
    }

    fn at(&mut self, position: u64, speed: f64) {
        let position = json!({ "position_ms": position, "timestamp_ms": self.now, "speed": speed });
        self.hear(json!({ "type": "position_sync", "position": position }));
    }

    fn paused(&mut self) {
        self.hear(json!({ "type": "playback_changed", "status": "paused" }));
    }

    /// The commands since the last call, in short form.
    fn sent(&mut self) -> Vec<String> {
        let describe = |output: &Output| match output {
            Output::Send(message) => {
                let name = message["command"].as_str().unwrap();
                let uri = message["uri"].as_str().map(|uri| format!(" {}", &uri[14..15]));
                Some(format!("{name}{}", uri.unwrap_or_default()))
            }
            Output::Tell(_) => None,
        };
        let sent = self.log.iter().filter_map(describe).collect();
        self.log.retain(|output| matches!(output, Output::Tell(_)));
        sent
    }

    /// What Soloist says about its queue: `q` for songs from there, `c` for the others.
    fn queue(&mut self, songs: &[(char, char)]) {
        let entry = |(source, letter): &(char, char)| {
            let source = if *source == 'q' { "queue" } else { "context" };
            json!({ "uid": "7", "source": source, "item": { "uri": song(*letter).to_string() } })
        };
        let upcoming: Vec<Value> = songs.iter().map(entry).collect();
        self.hear(json!({ "type": "queue_changed", "previous": [], "upcoming": upcoming }));
    }

    /// The songs that wait for everybody, as the app was told last.
    fn coming(&mut self) -> String {
        let last = self.log.iter().rev().find_map(|output| match output {
            Output::Tell(Event::Coming(songs)) => Some(songs.iter().map(|uri| uri.id()[..1].to_owned()).collect()),
            _ => None,
        });
        last.unwrap_or_default()
    }

    /// Everything but positions and lengths that the app was told since the last call.
    fn told(&mut self) -> Vec<Event> {
        let (told, rest) = std::mem::take(&mut self.log)
            .into_iter()
            .partition::<Vec<_>, _>(|output| matches!(output, Output::Tell(_)));
        self.log = rest;
        let events = told.into_iter().filter_map(|output| match output {
            Output::Tell(Event::Position { .. } | Event::Length(_) | Event::Coming(_)) | Output::Send(_) => None,
            Output::Tell(event) => Some(event),
        });
        events.collect()
    }

    fn started(letter: char, next: Option<char>) -> Self {
        let mut table = Self::new();
        table.load(song(letter), next.map(song));
        table.plays(song(letter));
        table.log.clear();
        table
    }
}

#[test]
fn goes_on_without_a_gap() {
    let mut t = Table::started('a', Some('b'));
    t.wait(LENGTH - HAND_OVER - 1);
    assert!(t.sent().is_empty(), "handed over too early, when plans can still change");
    t.wait(HAND_OVER - 10);
    assert_eq!(t.sent(), ["add_to_queue b"]);
    t.wait(500);
    t.plays(song('b'));
    assert_eq!(t.sent(), [""; 0]);
    assert_eq!(t.told(), [Event::Started(song('b'))]);
}

#[test]
fn a_late_change_of_plan_wins() {
    let mut t = Table::started('a', Some('b'));
    t.wait(LENGTH - 10_000);
    t.feed(Input::Do(Command::SetNext(Some(song('c')))));
    t.wait(10_000 - STEP_IN - 1);
    assert_eq!(t.sent(), ["add_to_queue b"]);
    t.wait(1);
    assert_eq!(t.sent(), ["play c"]);
    t.plays(song('c'));
    assert_eq!(t.told(), [Event::Started(song('c'))]);
    // The leftover must not be heard after that either.
    t.wait(LENGTH - STEP_IN);
    assert_eq!(t.sent(), ["pause"]);
}

#[test]
fn a_song_already_in_the_queue_is_skipped_to() {
    let mut t = Table::started('a', Some('b'));
    t.wait(LENGTH - 10_000);
    t.sent();
    t.load(song('b'), None);
    assert_eq!(t.sent(), ["skip_next", "play"]);
}

#[test]
fn stops_for_the_dj_and_goes_on_afterwards() {
    let mut t = Table::started('a', Some('b'));
    t.feed(Input::Do(Command::HoldAfterCurrent(true)));
    t.wait(LENGTH - PAUSE_AT);
    assert_eq!(t.sent(), ["pause"]);
    assert_eq!(t.told(), []);
    t.paused();
    assert_eq!(t.told(), [Event::Finished(song('a'))]);
    t.wait(60_000);
    assert_eq!(t.sent(), [""; 0]);
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["play b"]);
    t.plays(song('b'));
    assert_eq!(t.told(), [Event::Started(song('b'))]);
}

#[test]
fn a_pause_that_nobody_confirms_does_not_block() {
    let mut t = Table::started('a', None);
    t.wait(LENGTH + PAUSE_LIMIT);
    assert_eq!(t.told(), [Event::Finished(song('a'))]);
}

#[test]
fn spotify_does_not_choose_what_comes_next() {
    let mut t = Table::started('a', None);
    t.wait(LENGTH - PAUSE_AT);
    t.sent();
    t.plays(song('x'));
    assert_eq!(t.sent(), ["pause", "pause"], "again, because it still plays");
    assert_eq!(t.told(), [Event::Finished(song('a'))]);
}

#[test]
fn a_choice_on_the_phone_is_respected() {
    let mut t = Table::started('a', Some('b'));
    t.wait(20_000);
    t.plays(song('p'));
    assert_eq!(t.told(), [Event::Started(song('p'))]);
    t.wait(LENGTH * 2);
    assert_eq!(t.sent(), [""; 0]);
    // The same goes for a choice made after the music has ended.
    let mut t = Table::started('a', None);
    t.wait(LENGTH - PAUSE_AT);
    t.paused();
    t.wait(5_000);
    t.log.clear();
    t.plays(song('p'));
    assert_eq!((t.sent(), t.told()), (vec![], vec![Event::Started(song('p'))]));
}

#[test]
fn seeking_and_pausing_move_the_end() {
    let mut t = Table::started('a', None);
    t.wait(50_000);
    t.paused();
    t.at(50_000, 0.0);
    t.wait(LENGTH * 3);
    assert_eq!(t.sent(), [""; 0]);
    t.feed(Input::Do(Command::Play));
    t.hear(json!({ "type": "playback_changed", "status": "playing" }));
    t.feed(Input::Do(Command::Seek(Duration::from_secs(90))));
    t.at(90_000, 1.0);
    t.wait(10_000 - PAUSE_AT);
    assert_eq!(t.sent(), ["play", "seek", "pause"]);
}

#[test]
fn starts_in_the_middle_and_paused() {
    let mut t = Table::new();
    let position = Duration::from_secs(42);
    t.feed(Input::Do(Command::Load { item: song('a'), position, playing: false, next: None }));
    // The old song is still reported while the new one is on its way.
    t.hear(json!({ "type": "track_changed", "item": { "uri": song('o').to_string() } }));
    assert_eq!(t.told(), []);
    t.plays(song('a'));
    assert_eq!(t.sent(), ["play a", "seek", "pause"]);
}

#[test]
fn waits_for_the_connection_and_survives_a_crash() {
    let mut t = Table { brain: Brain::default(), now: 1_000_000, log: Vec::new() };
    t.load(song('a'), None);
    assert_eq!((t.sent(), t.brain.deadline()), (vec![], None));
    t.hear(json!({ "type": "auth_state", "logged_in": false }));
    assert_eq!(t.sent(), [""; 0]);
    t.hear(json!({ "type": "auth_state", "logged_in": true }));
    let setup = ["set_shuffle", "set_repeat_track", "set_repeat_context", "activate", "play a"];
    assert_eq!(t.sent(), setup);
    t.plays(song('a'));
    t.wait(30_000);
    t.feed(Input::Lost { process: true });
    t.wait(LENGTH * 2);
    t.log.clear();
    t.hear(json!({ "type": "auth_state", "logged_in": true }));
    assert_eq!(t.sent(), setup);
    t.log.clear();
    t.plays(song('a'));
    assert!(t.log.contains(&Output::Send(json!({ "type": "command", "command": "seek", "position_ms": 30_000 }))));
}

#[test]
fn crossfade_hands_over_early_and_never_fades_into_a_strange_song() {
    let mut t = Table::started('a', Some('b'));
    t.brain.set_overlap(12_000);
    t.wait(LENGTH - 27_000);
    assert!(t.sent().iter().any(|sent| sent.starts_with("add_to_queue")), "in time for the fade");
    t.wait(15_000);
    t.log.clear();
    t.plays(song('b'));
    assert!(t.sent().is_empty(), "Soloist fades by itself");
    t.wait(LENGTH - 12_600);
    assert!(t.sent().is_empty());
    t.wait(200);
    assert_eq!(t.sent(), ["pause"]);
}

#[test]
fn a_paused_song_stays_silent_over_a_restart() {
    let mut t = Table::started('a', Some('b'));
    t.wait(30_000);
    t.hear(json!({ "type": "playback_changed", "status": "paused" }));
    t.feed(Input::Lost { process: true });
    t.log.clear();
    t.hear(json!({ "type": "auth_state", "logged_in": true }));
    assert_eq!(t.sent(), ["set_shuffle", "set_repeat_track", "set_repeat_context"]);
    t.wait(LENGTH * 2);
    t.log.clear();
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["activate", "play a"]);
    t.log.clear();
    t.plays(song('a'));
    assert!(t.sent().iter().any(|sent| sent.starts_with("seek")) && !t.sent().contains(&"pause".to_owned()));
}

#[test]
fn reports_a_song_that_does_not_start() {
    let mut t = Table::new();
    t.load(song('a'), None);
    t.wait(START_LIMIT);
    assert_eq!(t.told(), [Event::Problem(Problem::Unavailable(song('a')))]);
}

#[test]
fn copes_with_anything_soloist_might_say() {
    let mut t = Table::started('a', Some('b'));
    let odd = [
        json!(null),
        json!([]),
        json!({ "type": 7 }),
        json!({ "type": "from_the_future", "item": {} }),
        json!({ "type": "track_changed", "item": { "uri": "spotify:ad:x" } }),
        json!({ "type": "track_changed" }),
        json!({ "type": "position_sync", "position": { "position_ms": -5, "timestamp_ms": "x" } }),
        json!({ "type": "position_sync", "position": { "position_ms": u64::MAX, "timestamp_ms": u64::MAX } }),
        json!({ "type": "volume_changed", "volume": 5000 }),
        json!({ "type": "playback_state", "audio_quality": null, "status": null }),
    ];
    for message in odd {
        t.hear(message);
    }
    assert_eq!(t.told(), [Event::Volume(1.0)]);
}

#[test]
fn shows_the_quality_once() {
    let mut t = Table::started('a', None);
    let state = json!({ "type": "playback_state", "status": "playing",
        "audio_quality": { "tier": "lossless", "source_bit_depth": 24 } });
    t.hear(state.clone());
    t.hear(state);
    assert_eq!(t.told(), [Event::Quality("Lossless, 24-bit".into())]);
}

/// What the real Soloist does: it reports loading, then plays a similar song.
#[test]
fn autoplay_cannot_talk_over_the_dj() {
    for says_paused_first in [true, false] {
        let mut t = Table::started('a', None);
        t.feed(Input::Do(Command::SetNext(Some(song('b')))));
        t.feed(Input::Do(Command::HoldAfterCurrent(true)));
        t.wait(LENGTH - PAUSE_AT);
        assert_eq!(t.sent(), ["pause"]);
        t.log.clear();
        t.hear(json!({ "type": "playback_changed", "status": "buffering" }));
        assert_eq!(t.told(), [], "loading is not the end");
        if says_paused_first {
            t.paused();
        }
        t.log.clear();
        t.wait(300);
        t.plays(song('x'));
        let told = t.told();
        assert!(!told.contains(&Event::Started(song('x'))), "{told:?}");
        let sent = t.sent();
        assert!(!sent.is_empty() && sent.iter().all(|command| command == "pause"), "{sent:?}");
        t.paused();
        t.wait(8_000);
        // Soloist may mention its song again at any time.
        let item = json!({ "uri": song('x').to_string() });
        t.hear(json!({ "type": "playback_state", "status": "paused", "item": item }));
        assert!(!t.told().contains(&Event::Started(song('x'))));
        t.log.clear();
        t.feed(Input::Do(Command::Play));
        assert_eq!(t.sent(), ["play b"], "the planned song is not forgotten");
        t.plays(song('b'));
        assert!(t.told().contains(&Event::Started(song('b'))));
    }
}

#[test]
fn play_on_the_phone_after_the_end_works_with_the_song_shown_there() {
    let mut t = Table::started('a', None);
    t.wait(LENGTH - PAUSE_AT);
    t.paused();
    t.hear(json!({ "type": "track_changed", "item": { "uri": song('x').to_string() } }));
    t.wait(QUIET + 1);
    t.log.clear();
    t.hear(json!({ "type": "playback_changed", "status": "playing" }));
    assert_eq!(t.sent(), [""; 0]);
    assert_eq!(t.told()[0], Event::Started(song('x')));
}

#[test]
fn the_same_song_twice_in_a_row_counts_twice() {
    for says_so in [true, false] {
        let mut t = Table::started('a', Some('a'));
        t.wait(LENGTH - 100);
        assert_eq!(t.sent(), ["add_to_queue a"]);
        t.wait(100);
        if says_so {
            t.plays(song('a'))
        } else {
            t.at(20, 1.0)
        }
        assert_eq!(t.told(), [Event::Started(song('a'))]);
        // The app says what follows, and that is not the same song again.
        t.feed(Input::Do(Command::SetNext(Some(song('b')))));
        t.wait(LENGTH - 100);
        assert_eq!((t.sent(), t.told()), (vec!["add_to_queue b".to_owned()], vec![]));
    }
}

fn shared(role: Role, letter: char, next: Option<char>) -> Table {
    let mut t = Table::started(letter, next);
    t.feed(Input::Do(Command::Share(role)));
    t
}

#[test]
fn a_host_keeps_one_song_ahead_and_friends_come_next() {
    let mut t = shared(Role::Host, 'a', Some('b'));
    assert_eq!((t.sent(), t.coming()), (vec!["get_queue".to_owned(), "add_to_queue b".into()], "b".into()));
    // A friend adds a song. Rustle must not push in before it.
    t.queue(&[('q', 'b'), ('q', 'x')]);
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    t.wait(LENGTH * 2);
    assert_eq!((t.sent(), t.coming()), (vec![], "bx".into()), "nothing is timed any more");
    t.plays(song('b'));
    t.feed(Input::Do(Command::SetNext(Some(song('c')))));
    assert_eq!((t.sent(), t.told()), (vec![], vec![Event::Started(song('b'))]));
    t.log.clear();
    t.plays(song('x'));
    assert_eq!((t.coming(), t.sent()), ("c".into(), vec!["add_to_queue c".to_owned()]));
    assert_eq!(t.told(), [Event::Started(song('x'))]);
}

#[test]
fn an_old_message_about_the_queue_does_not_double_a_song() {
    let mut t = shared(Role::Host, 'a', Some('b'));
    t.sent();
    t.queue(&[]);
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    assert_eq!(t.sent(), [""; 0]);
    // Somebody took it out, so Spotify goes on by itself. Then the list goes on.
    t.plays(song('y'));
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    assert_eq!(t.sent(), ["add_to_queue b"]);
}

#[test]
fn a_host_can_choose_and_skip() {
    let mut t = shared(Role::Host, 'a', Some('b'));
    t.queue(&[('q', 'b'), ('q', 'x')]);
    t.sent();
    t.feed(Input::Do(Command::Skip { forward: true }));
    assert_eq!(t.sent(), ["skip_next"]);
    t.plays(song('b'));
    t.plays(song('x'));
    t.told();
    t.queue(&[]);
    t.feed(Input::Do(Command::SetNext(Some(song('c')))));
    t.sent();
    // The song handed over makes way, and is not taken for a choice of somebody else.
    t.load(song('m'), Some(song('n')));
    assert_eq!(t.sent(), ["skip_next", "play m"]);
    t.plays(song('c'));
    assert_eq!(t.told(), []);
    t.plays(song('m'));
    assert_eq!((t.sent(), t.told()), (vec!["add_to_queue n".to_owned()], vec![Event::Started(song('m'))]));
    // The next one is there already.
    t.load(song('n'), None);
    assert_eq!(t.sent(), ["skip_next", "play"]);
    t.plays(song('n'));
    t.feed(Input::Do(Command::Enqueue(song('z'))));
    assert_eq!((t.sent(), t.coming()), (vec!["add_to_queue z".to_owned()], "z".into()));
}

#[test]
fn a_friend_may_change_the_song_at_any_time() {
    let mut t = shared(Role::Host, 'a', None);
    t.wait(LENGTH - 1_000);
    t.sent();
    // Near the end, where Rustle would stop it if nobody else were there.
    t.plays(song('x'));
    t.wait(LENGTH + 5_000);
    t.plays(song('y'));
    assert_eq!((t.sent(), t.told()), (vec![], vec![Event::Started(song('x')), Event::Started(song('y'))]));
    // Even while another song is on its way.
    t.load(song('b'), None);
    t.plays(song('z'));
    assert_eq!(t.told(), [Event::Started(song('z'))]);
}

#[test]
fn a_host_goes_on_alone_without_a_gap() {
    let mut t = shared(Role::Host, 'a', Some('b'));
    t.queue(&[('q', 'b'), ('q', 'x')]);
    t.log.clear();
    t.feed(Input::Do(Command::Share(Role::Alone)));
    assert_eq!(t.sent(), ["set_shuffle", "set_repeat_track", "set_repeat_context"]);
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    t.wait(LENGTH);
    assert_eq!(t.sent(), [""; 0], "it waits there already");
    t.plays(song('b'));
    t.feed(Input::Do(Command::SetNext(Some(song('x')))));
    t.wait(LENGTH);
    t.plays(song('x'));
    assert_eq!((t.sent(), t.told()), (vec![], vec![Event::Started(song('b')), Event::Started(song('x'))]));
    t.wait(LENGTH);
    assert_eq!(t.sent(), ["pause"], "ends as usual");
}

#[test]
fn a_group_that_begins_near_the_end_takes_over_what_was_prepared() {
    let mut t = Table::started('a', Some('b'));
    t.wait(LENGTH - 100);
    assert_eq!(t.sent(), ["add_to_queue b"]);
    t.feed(Input::Do(Command::Share(Role::Host)));
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    assert_eq!((t.sent(), t.coming()), (vec!["get_queue".to_owned()], String::new()));
    t.plays(song('b'));
    t.feed(Input::Do(Command::SetNext(Some(song('c')))));
    assert_eq!(t.sent(), ["add_to_queue c"]);
}

#[test]
fn repeats_a_song_for_everybody() {
    let mut t = shared(Role::Host, 'a', Some('a'));
    assert_eq!(t.sent(), ["get_queue", "add_to_queue a"]);
    t.hear(json!({ "type": "track_changed", "item": { "uri": song('a').to_string() } }));
    assert_eq!(t.told(), [Event::Started(song('a'))]);
    t.feed(Input::Do(Command::SetNext(Some(song('a')))));
    assert_eq!(t.sent(), ["add_to_queue a"]);
}

/// What Soloist reports to a guest: an old song first, and a stop at every change.
#[test]
fn a_guest_never_talks_back() {
    let mut t = Table::started('a', Some('b'));
    t.feed(Input::Do(Command::Share(Role::Guest)));
    assert_eq!(t.sent(), ["get_queue"]);
    t.hear(json!({ "type": "track_changed", "item": { "uri": song('o').to_string() } }));
    t.paused();
    t.plays(song('x'));
    t.queue(&[('q', 'y'), ('c', 'z')]);
    assert_eq!(t.coming(), "yz", "a guest sees the whole list");
    t.wait(LENGTH * 2);
    t.plays(song('y'));
    t.hear(json!({ "type": "playback_changed", "status": "stopped" }));
    t.wait(LENGTH);
    t.hear(json!({ "type": "auth_state", "logged_in": false }));
    t.hear(json!({ "type": "auth_state", "logged_in": true }));
    assert_eq!(t.sent(), ["get_queue"]);
    let started = |letter| Event::Started(song(letter));
    let told: Vec<Event> = t.told().into_iter().filter(|event| !matches!(event, Event::Ready(_))).collect();
    assert_eq!(told, [started('o'), started('x'), started('y')]);
    t.feed(Input::Do(Command::Skip { forward: false }));
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["skip_prev", "play"]);
    t.feed(Input::Lost { process: true });
    t.hear(json!({ "type": "auth_state", "logged_in": true }));
    assert!(!t.sent().iter().any(|sent| sent.starts_with("play")));
}

#[test]
fn whoever_leaves_can_press_play_again() {
    let mut t = shared(Role::Guest, 'a', None);
    t.plays(song('x'));
    t.wait(40_000);
    t.feed(Input::Do(Command::Share(Role::Alone)));
    t.paused();
    t.log.clear();
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["play x"], "Soloist may have forgotten the song");
    t.plays(song('x'));
    let seek = json!({ "type": "command", "command": "seek", "position_ms": 40_000 });
    assert!(t.log.contains(&Output::Send(seek)));
    t.paused();
    t.sent();
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["play"]);
}

#[test]
fn the_music_of_a_host_survives_a_crash() {
    let mut t = shared(Role::Host, 'a', Some('b'));
    t.wait(30_000);
    t.feed(Input::Lost { process: true });
    t.log.clear();
    t.hear(json!({ "type": "auth_state", "logged_in": true }));
    let sent = ["set_shuffle", "set_repeat_track", "set_repeat_context", "get_queue", "activate", "play a"];
    assert_eq!(t.sent(), sent);
    t.hear(json!({ "type": "device_changed", "is_active": true }));
    t.plays(song('a'));
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    assert_eq!(t.sent(), ["seek", "add_to_queue b"]);
}

/// The same song under another address, as Spotify calls it in `track_changed`.
fn called(letter: char, title: &str, artist: &str) -> Value {
    json!({ "uri": song(letter).to_string(), "decorations": {
        "identity": { "name": title },
        "creators": [{ "entity": { "decorations": { "identity": { "name": artist } } } }],
        "playback": { "duration_ms": LENGTH },
    } })
}

fn unavailable(letter: char) -> Event {
    Event::Problem(Problem::Unavailable(song(letter)))
}

#[test]
fn a_song_that_spotify_replaces_is_given_up_soon() {
    let mut t = Table::started('a', None);
    t.wait(30_000);
    t.load(song('b'), Some(song('c')));
    t.plays(song('x'));
    t.wait(STRAY_LIMIT - 1);
    assert_eq!(t.told(), [], "it may be late news");
    t.wait(1);
    assert_eq!(t.told(), [unavailable('b')], "and the strange song was nobody's choice");
    t.sent();
    // The app goes on with the next one, while the strange song is still reported.
    t.load(song('c'), None);
    assert_eq!(t.sent(), ["play c"]);
    t.plays(song('x'));
    t.wait(STRAY_LIMIT + 1_000);
    assert_eq!(t.told(), [], "that is the same old news");
    t.plays(song('c'));
    assert_eq!(t.told(), [Event::Started(song('c'))]);
}

#[test]
fn a_song_that_soloist_passes_over_is_asked_for_by_name_and_then_given_up() {
    let mut t = Table::started('a', Some('b'));
    t.wait(LENGTH - 100);
    assert_eq!(t.sent(), ["add_to_queue b"]);
    t.wait(100);
    t.plays(song('x'));
    assert_eq!(t.sent(), ["play b"], "it does not wait in the queue any more");
    t.wait(STRAY_LIMIT);
    assert_eq!(t.told(), [unavailable('b')]);
    // From here on everything is as before: the next songs follow without a gap.
    t.load(song('c'), Some(song('d')));
    t.plays(song('c'));
    t.sent();
    t.wait(LENGTH - 100);
    assert_eq!(t.sent(), ["add_to_queue d"]);
}

#[test]
fn a_song_that_begins_and_is_left_at_once_did_not_play() {
    let mut t = Table::new();
    t.load(song('b'), Some(song('c')));
    t.hear(json!({ "type": "track_changed", "item": called('b', "B", "Somebody") }));
    t.hear(json!({ "type": "playback_changed", "status": "buffering" }));
    t.wait(1_500);
    t.plays(song('x'));
    assert_eq!(t.told(), [Event::Started(song('b')), unavailable('b')]);
    // Nobody says what to play instead. Then there is silence and not the strange song.
    t.sent();
    t.hear(json!({ "type": "playback_changed", "status": "buffering" }));
    t.hear(json!({ "type": "playback_changed", "status": "playing" }));
    assert_eq!((t.sent(), t.told()), (vec!["pause".to_owned()], vec![]));

    // After some seconds of music, it is a choice made on a phone.
    let mut t = Table::started('a', None);
    t.wait(HEARD);
    t.plays(song('p'));
    assert_eq!(t.told(), [Event::Started(song('p'))]);
}

#[test]
fn a_song_that_begins_but_stays_silent_is_given_up() {
    for recovers in [true, false] {
        let mut t = Table::new();
        t.load(song('b'), None);
        t.hear(json!({ "type": "track_changed", "item": called('b', "B", "Somebody") }));
        t.hear(json!({ "type": "playback_changed", "status": "idle" }));
        t.wait(1_000);
        if recovers {
            t.hear(json!({ "type": "playback_changed", "status": "playing" }));
        }
        t.wait(IDLE_LIMIT);
        let expected = if recovers { vec![] } else { vec![unavailable('b')] };
        assert_eq!(t.told()[1..], expected);
    }
    // A pause is not silence.
    let mut t = Table::started('a', None);
    t.feed(Input::Do(Command::Pause));
    t.paused();
    t.wait(60_000);
    assert_eq!(t.told(), []);
}

#[test]
fn the_music_goes_on_when_soloist_forgets_the_next_song() {
    for says_idle in [true, false] {
        let mut t = Table::started('a', Some('b'));
        t.wait(LENGTH);
        t.sent();
        if says_idle {
            t.hear(json!({ "type": "playback_changed", "status": "idle" }));
        }
        t.wait(LATE);
        assert_eq!((t.sent(), t.told()), (vec!["skip_next".to_owned(), "play".into()], vec![]));
        t.wait(START_LIMIT);
        assert_eq!(t.told(), [unavailable('b')]);
        // It does not keep its place in the queue, where it would hold up the songs after it.
        t.load(song('c'), Some(song('d')));
        t.plays(song('c'));
        t.sent();
        t.wait(LENGTH - 100);
        assert_eq!(t.sent(), ["add_to_queue d"]);
    }
}

#[test]
fn an_error_makes_rustle_wait_less_but_proves_nothing() {
    let error = json!({ "type": "error", "message": "no" });
    let mut t = Table::new();
    t.hear(error.clone());
    t.load(song('b'), None);
    t.hear(error.clone());
    t.wait(1_000);
    t.plays(song('b'));
    t.hear(error.clone());
    t.wait(STRAY_LIMIT);
    assert_eq!(t.told(), [Event::Started(song('b'))]);
    t.load(song('c'), None);
    t.hear(error);
    t.wait(STRAY_LIMIT);
    assert_eq!(t.told(), [unavailable('c')]);
}

#[test]
fn the_same_song_from_another_release_is_the_right_one() {
    let name = |item, title: &str| Command::Name { item: song(item), title: title.into(), artist: "Somebody".into() };
    let mut t = Table::new();
    t.feed(Input::Do(name('b', "Paper Lanterns")));
    t.feed(Input::Do(name('c', "Low Tide")));
    t.load(song('b'), Some(song('c')));
    let other = called('o', "Paper lanterns", "Somebody");
    t.hear(json!({ "type": "track_changed", "item": other }));
    t.hear(json!({ "type": "playback_changed", "status": "playing" }));
    t.at(0, 1.0);
    // It is mentioned again and again under that address.
    t.hear(json!({ "type": "playback_state", "status": "playing", "item": other }));
    assert_eq!(t.told(), [Event::Started(song('b'))]);
    t.wait(LENGTH);
    t.hear(json!({ "type": "track_changed", "item": called('p', "Low Tide", "Somebody") }));
    assert_eq!(t.told(), [Event::Started(song('c'))], "also if it follows by itself");
    // The same title by somebody else is another song.
    t.load(song('b'), None);
    t.hear(json!({ "type": "track_changed", "item": called('q', "Paper Lanterns", "Nobody") }));
    t.wait(STRAY_LIMIT);
    assert_eq!(t.told(), [unavailable('b')]);
}

#[test]
fn skipping_quickly_condemns_no_song() {
    let mut t = Table::started('a', None);
    t.wait(30_000);
    for letter in ['b', 'c', 'b'] {
        t.load(song(letter), None);
    }
    // Soloist reports every one of them, a little late.
    for letter in ['b', 'c', 'b'] {
        t.plays(song(letter));
    }
    t.wait(START_LIMIT);
    assert_eq!(t.told(), [Event::Started(song('b'))]);
    for letter in ['c', 'd', 'e'] {
        t.load(song(letter), None);
    }
    t.plays(song('c'));
    t.plays(song('d'));
    t.wait(START_LIMIT - 1);
    t.plays(song('e'));
    assert_eq!(t.told(), [Event::Started(song('e'))], "the full time is left for it");
}

#[test]
fn another_plan_counts_while_the_next_song_is_on_its_way() {
    let waiting = || {
        let mut t = Table::started('a', Some('b'));
        t.wait(LENGTH);
        t.plays(song('x'));
        t.sent();
        t
    };
    let mut t = waiting();
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    assert_eq!(t.sent(), Vec::<String>::new(), "nothing has changed");
    t.feed(Input::Do(Command::SetNext(Some(song('d')))));
    assert_eq!(t.sent(), ["play d"]);
    t.plays(song('b'));
    t.plays(song('d'));
    assert_eq!(t.told(), [Event::Started(song('d'))]);

    for command in [Command::SetNext(None), Command::HoldAfterCurrent(true)] {
        let mut t = waiting();
        t.feed(Input::Do(command));
        assert_eq!((t.sent(), t.told()), (vec!["pause".to_owned()], vec![Event::Finished(song('a'))]));
    }
}

#[test]
fn a_lost_connection_is_not_the_fault_of_the_song() {
    let out = json!({ "type": "auth_state", "logged_in": false, "is_active": false });
    for lost in [Input::Heard(out), Input::Lost { process: false }] {
        let mut t = Table::new();
        t.load(song('b'), None);
        t.feed(lost);
        t.wait(60_000);
        t.sent();
        t.hear(json!({ "type": "auth_state", "logged_in": true, "is_active": true }));
        assert!(t.sent().contains(&"play b".to_owned()));
        assert!(!t.told().contains(&unavailable('b')));
    }
}

#[test]
fn seeking_after_the_end_does_not_let_a_strange_song_in() {
    let mut t = Table::started('a', None);
    t.wait(LENGTH);
    t.paused();
    t.plays(song('x'));
    t.wait(60_000);
    t.sent();
    t.told();
    t.feed(Input::Do(Command::Seek(Duration::from_secs(20))));
    t.hear(json!({ "type": "playback_state", "status": "paused", "item": called('x', "X", "Nobody") }));
    assert_eq!((t.sent(), t.told()), (vec![], vec![]));
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["play a"]);
    t.plays(song('a'));
    assert_eq!(t.sent(), ["seek"]);
}

#[test]
fn two_releases_of_one_song_side_by_side_are_kept_apart() {
    let name = |item| Command::Name { item: song(item), title: "Low Tide".into(), artist: "Somebody".into() };
    let mut t = Table::new();
    t.feed(Input::Do(name('b')));
    t.feed(Input::Do(name('a')));
    t.load(song('a'), Some(song('b')));
    let other = called('o', "Low Tide", "Somebody");
    t.hear(json!({ "type": "track_changed", "item": other }));
    t.hear(json!({ "type": "playback_state", "status": "playing", "item": other }));
    t.at(0, 1.0);
    t.wait(LENGTH / 2);
    t.hear(json!({ "type": "playback_state", "status": "playing", "item": other }));
    assert_eq!(t.told(), [Event::Started(song('a'))]);
}

#[test]
fn another_address_belongs_to_one_song_only() {
    let name = |item, title: &str| Command::Name { item: song(item), title: title.into(), artist: "Somebody".into() };
    let other = || json!({ "type": "track_changed", "item": called('o', "Low Tide", "Somebody") });
    // It follows a little early, and Soloist says so twice.
    let mut t = Table::started('a', None);
    t.feed(Input::Do(name('b', "Low Tide")));
    t.feed(Input::Do(Command::SetNext(Some(song('b')))));
    t.wait(LENGTH - 1_000);
    t.hear(other());
    t.hear(json!({ "type": "playback_changed", "status": "playing" }));
    assert_eq!(t.told(), [Event::Started(song('b'))]);
    // Then another one plays, and somebody goes back on a phone.
    t.load(song('c'), None);
    t.plays(song('c'));
    t.wait(30_000);
    t.told();
    t.hear(other());
    assert_eq!(t.told(), [Event::Started(song('o'))], "it is not taken for the song before");
}

#[test]
fn nothing_goes_on_by_itself_after_a_pause() {
    let mut t = Table::started('a', Some('b'));
    t.wait(LENGTH - 100);
    t.feed(Input::Do(Command::Pause));
    t.paused();
    t.sent();
    t.wait(60_000);
    assert_eq!((t.sent(), t.told()), (vec![], vec![]));
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["play"]);
    t.wait(LATE - 1);
    assert_eq!(t.sent(), Vec::<String>::new());
    t.wait(1);
    assert_eq!(t.sent(), ["skip_next", "play"], "Soloist has forgotten it");
}

#[test]
fn a_pause_counts_for_the_song_that_is_on_its_way() {
    let waiting = || {
        let mut t = Table::started('a', Some('b'));
        t.wait(LENGTH);
        t.plays(song('x'));
        t.sent();
        t.feed(Input::Do(Command::Pause));
        assert_eq!(t.sent(), ["pause"], "the strange song is silent at once");
        t
    };
    // Another plan does not start the music.
    let mut t = waiting();
    t.feed(Input::Do(Command::SetNext(Some(song('d')))));
    t.sent();
    t.plays(song('d'));
    assert_eq!((t.sent(), t.told()), (vec!["pause".to_owned()], vec![Event::Started(song('d'))]));
    // Neither does it while the connection is lost.
    let mut t = waiting();
    t.feed(Input::Lost { process: false });
    t.feed(Input::Do(Command::SetNext(Some(song('d')))));
    t.hear(json!({ "type": "auth_state", "logged_in": true, "is_active": true }));
    t.feed(Input::Do(Command::SetNext(Some(song('e')))));
    assert!(!t.sent().iter().any(|sent| sent.starts_with("play")), "also not once it is back");
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["play e"]);
    // Play asks for it once more, because Soloist has paused.
    let mut t = waiting();
    t.feed(Input::Do(Command::Play));
    assert_eq!(t.sent(), ["play b"]);
}
