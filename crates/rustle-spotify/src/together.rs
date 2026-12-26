//! Listening together with friends, in the groups that Spotify calls a Jam. They live at
//! Spotify, so friends can take part with Rustle as well as with Spotify's own apps.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::{Method, Request, header};
use librespot_core::error::ErrorKind;
use librespot_core::{Error, Session};
use rustle_core::{Image, Uri};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::reader::{Answer, encoded, explain, unreadable};
use crate::stats::{JSON, send};
use crate::{Group, Member, Together};

const V2: &str = "/social-connect/v2/sessions";
const V3: &str = "/social-connect/v3/sessions";
const PATIENCE: Duration = Duration::from_secs(12);
/// A short link leads to the invitation within a few steps, or not at all.
const MOST_HOPS: usize = 5;
/// How many people Spotify lets into a group, if it does not say so itself.
const MOST_PEOPLE: usize = 32;
const NO_INVITATION: &str = "That is not an invitation. Copy the whole link that your friend sent you.";
const DEAD_LINK: &str = "This invitation is no longer valid. Ask your friend for a new link.";

/// Answers one request after the other, and remembers which group they are about.
#[derive(Default)]
pub struct Table {
    /// Its id, and whether the listener is the host.
    known: Option<(Arc<str>, bool)>,
}

impl Table {
    pub async fn answer(&mut self, session: &Session, device: &str, ask: &Together) -> Answer<Option<Group>> {
        let device = encoded(device);
        let group = match ask {
            Together::Look => look(session).await?,
            Together::Start => Some(start(session, &device).await?),
            Together::Join(link) => Some(join(session, &device, link).await?),
            Together::Leave => {
                self.leave(session, &device).await?;
                None
            }
            Together::Remove(member) => self.remove(session, &device, member).await?,
            Together::Add(song) => return self.add(session, &device, *song).await.map(|()| None),
        };
        self.known = group.as_ref().map(|group| (group.id.clone(), group.host));
        Ok(group)
    }

    async fn leave(&self, session: &Session, device: &str) -> Answer<()> {
        let Some((id, host)) = &self.known else { return Ok(()) };
        let nothing = json!({});
        let (method, path, body) = if *host {
            (Method::DELETE, format!("{V3}/{id}?local_device_id={device}"), None)
        } else {
            (Method::POST, format!("{V3}/{id}/leave?local_device_id={device}"), Some(&nothing))
        };
        let Err(error) = call(session, method, &path, body).await else { return Ok(()) };
        if !host {
            // The older way. If it fails too, the question below tells the truth.
            let _ = call(session, Method::POST, &format!("{V2}/leave"), Some(&nothing)).await;
        }
        match look(session).await {
            Ok(Some(group)) if group.id == *id => Err(refused(&error, "Spotify does not let you leave.")),
            Ok(_) => Ok(()),
            Err(_) => Err(refused(&error, "Spotify does not let you leave.")),
        }
    }

    async fn remove(&self, session: &Session, device: &str, member: &str) -> Answer<Option<Group>> {
        let Some((id, _)) = &self.known else { return Ok(None) };
        let path = format!("{V3}/{id}/member/{}/kick?local_device_id={device}", encoded(member));
        let answer = call(session, Method::POST, &path, Some(&json!({}))).await;
        answer.map_err(|error| refused(&error, "Only the host can remove somebody."))?;
        look(session).await
    }

    async fn add(&self, session: &Session, device: &str, song: Uri) -> Answer<()> {
        let Some((id, _)) = &self.known else { return Err("You are not in a group.".into()) };
        let track = json!({
            "uri": song.to_string(),
            "uid": format!("{:016x}", random()),
            "provider": "queue",
            "metadata": { "is_queued": "true" },
        });
        let body = json!({ "command": { "endpoint": "add_to_queue", "track": track } });
        let answer = call(session, Method::POST, &format!("{V2}/{id}/commands/from/{device}"), Some(&body)).await;
        let answer = answer.map_err(|error| refused(&error, "The host does not let others add songs."))?;
        is_accepted(&answer).then_some(()).ok_or_else(|| "Spotify did not take the song.".into())
    }
}

/// Only a clear no counts as one, because the song would be added twice otherwise.
fn is_accepted(answer: &[u8]) -> bool {
    let answer: Value = serde_json::from_slice(answer).unwrap_or_default();
    answer["status"].as_str().is_none_or(|status| ["SUCCESS", "RECOVERED"].contains(&&*status.to_uppercase()))
}

async fn call(session: &Session, method: Method, path: &str, body: Option<&Value>) -> Result<Bytes, Error> {
    let work = async {
        let address = format!("{}{path}", session.spclient().base_url().await?);
        let body = body.map(Value::to_string).unwrap_or_default();
        send(session, method, &address, JSON, body.into()).await
    };
    timeout(PATIENCE, work).await.unwrap_or_else(|_| Err(Error::deadline_exceeded("no answer in time")))
}

/// Being refused says nothing about the sign-in here, but about the group.
fn refused(error: &Error, why: &str) -> Arc<str> {
    match error.kind {
        ErrorKind::PermissionDenied => why.into(),
        ErrorKind::NotFound => "This group is no longer there.".into(),
        _ => explain(error),
    }
}

/// The group the listener is in. Unlike [`start`], this never opens one.
async fn look(session: &Session) -> Answer<Option<Group>> {
    match call(session, Method::GET, &format!("{V2}/current"), None).await {
        Ok(answer) => read(&answer, &session.username()),
        Err(error) if error.kind == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(explain(&error)),
    }
}

async fn start(session: &Session, device: &str) -> Answer<Group> {
    let path = format!("{V2}/current_or_new?activate=true&type=REMOTE&local_device_id={device}");
    let mut answer = call(session, Method::GET, &path, None).await;
    if answer.as_ref().is_err_and(|error| error.kind != ErrorKind::PermissionDenied) {
        answer = call(session, Method::GET, &format!("{V2}/current_or_new?activate=true&alt=json"), None).await;
    }
    let why = "Spotify does not let you start a group. This needs Premium.";
    entered(session, &answer.map_err(|error| refused(&error, why))?).await
}

async fn join(session: &Session, device: &str, link: &str) -> Answer<Group> {
    let token = match invite(link) {
        Some(Invite::Token(token)) => token,
        Some(Invite::Short(address)) => follow(session, address).await?,
        None => return Err(NO_INVITATION.into()),
    };
    let how = "playback_control=listen_and_control&join_type=deeplinking";
    let path = format!("{V2}/join/{token}?{how}&local_device_id={device}");
    let mut answer = call(session, Method::POST, &path, Some(&json!({}))).await;
    if answer.as_ref().is_err_and(|error| error.kind != ErrorKind::PermissionDenied) {
        let body = json!({
            "join_token": token,
            "join_type": "deeplinking",
            "join_attempt_id": attempt(),
            "playback_control": "LISTEN_AND_CONTROL",
            "permission_mode": "FULL",
        });
        answer = call(session, Method::POST, &format!("{V3}/join?local_device_id={device}"), Some(&body)).await;
    }
    let answer = answer.map_err(|error| match error.kind {
        ErrorKind::NotFound => DEAD_LINK.into(),
        _ => refused(&error, "Spotify did not let you in. Listening together needs Premium, and there may be no room."),
    })?;
    entered(session, &answer).await
}

/// The group in an answer, or as Spotify describes it when asked again.
async fn entered(session: &Session, answer: &[u8]) -> Answer<Group> {
    if let Ok(Some(group)) = read(answer, &session.username()) {
        return Ok(group);
    }
    look(session).await?.ok_or_else(|| "Spotify did not open the group. Play a song and try again.".into())
}

#[derive(Debug, PartialEq)]
pub enum Invite {
    Token(String),
    /// Leads to the invitation, and has to be opened first.
    Short(String),
}

/// Finds the invitation in a pasted text, which may be a whole message around it.
pub fn invite(text: &str) -> Option<Invite> {
    text.split_whitespace().find_map(|word| {
        let word = word.trim_matches(['"', '\'', '<', '>', '(', ')', '.', ',', '!']);
        if let Some(token) = word.strip_prefix("spotify:").and_then(token) {
            return Some(Invite::Token(token));
        }
        let rest = word.strip_prefix("https://").or_else(|| word.strip_prefix("http://")).unwrap_or(word);
        let (host, path) = rest.split_once('/')?;
        match &*host.to_lowercase() {
            "open.spotify.com" => token(path).map(Invite::Token),
            host @ ("spotify.link" | "spotify.app.link") if !path.is_empty() => {
                Some(Invite::Short(format!("https://{host}/{path}")))
            }
            _ => None,
        }
    })
}

/// The part of an address that lets somebody in. It becomes part of another address, so
/// nothing but plain letters gets through.
fn token(text: &str) -> Option<String> {
    let at = text.find("socialsession")? + "socialsession".len();
    let rest = ["/", ":", "%2F", "%2f", "%3A", "%3a"].iter().find_map(|mark| text[at..].strip_prefix(mark))?;
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || letter == '-' || letter == '_';
    let token: String = rest.chars().take_while(|letter| is_plain(*letter)).collect();
    (8..=128).contains(&token.len()).then_some(token)
}

/// Opens a short link as anybody could, without telling who the listener is.
async fn follow(session: &Session, mut address: String) -> Answer<String> {
    let lost = |_| Arc::from("Spotify could not be reached.");
    for _ in 0..MOST_HOPS {
        let plain = || Request::builder().uri(&address).header(header::ACCEPT, "text/html").body(Bytes::new());
        let answer =
            session.http_client().request_fut(plain().map_err(unreadable)?).map_err(|error| explain(&error))?;
        let answer = timeout(PATIENCE, answer).await.map_err(|_| lost(()))?.map_err(|_| lost(()))?;
        let next = answer.headers().get(header::LOCATION).and_then(|next| next.to_str().ok()).map(str::to_owned);
        let Some(next) = next else {
            // It leads nowhere else, so the invitation has to be on the page.
            let page = timeout(PATIENCE, session.http_client().request_body(plain().map_err(unreadable)?)).await;
            let page = page.map_err(|_| lost(()))?.map_err(|error| refused(&error, DEAD_LINK))?;
            return token(&String::from_utf8_lossy(&page)).ok_or_else(|| DEAD_LINK.into());
        };
        if let Some(token) = token(&next) {
            return Ok(token);
        }
        match invite(&next) {
            Some(Invite::Short(next)) => address = next,
            _ => break,
        }
    }
    Err(DEAD_LINK.into())
}

fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// A random name for this try, in the form that Spotify expects.
fn attempt() -> String {
    let (a, b) = (random(), random());
    let (a, b) = (a & !0xf000 | 0x4000, b & !(0b11 << 62) | 0b10 << 62);
    format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", a >> 32, a >> 16 & 0xffff, a & 0xffff, b >> 48, b & 0xffff_ffff_ffff)
}

/// Spotify writes the same names in two ways: `session_id` and `sessionId`.
fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    static NOTHING: Value = Value::Null;
    let mut parts = name.split('_');
    let mut other = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (first, rest) = part.split_at(1);
        other.push_str(&first.to_uppercase());
        other.push_str(rest);
    }
    value.get(name).or_else(|| value.get(&other)).unwrap_or(&NOTHING)
}

fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    field(value, name).as_str().filter(|text| !text.is_empty())
}

fn read(answer: &[u8], me: &str) -> Answer<Option<Group>> {
    if answer.is_empty() {
        return Ok(None);
    }
    let answer: Value = serde_json::from_slice(answer).map_err(unreadable)?;
    let inner = ["session", "social_session"].into_iter().map(|name| field(&answer, name)).find(|it| it.is_object());
    Ok(read_group(inner.unwrap_or(&answer), me))
}

fn read_group(group: &Value, me: &str) -> Option<Group> {
    let id = text(group, "session_id")?;
    let owner = text(group, "session_owner_id").unwrap_or_default();
    let host = field(group, "is_session_owner").as_bool().unwrap_or(owner == me);
    let entries = field(group, "session_members").as_array().map(Vec::as_slice).unwrap_or_default();
    let mut members: Vec<Member> = entries.iter().filter_map(|entry| read_member(entry, owner, me)).collect();
    members.sort_by_key(|member| !member.host);
    // Spotify quietly keeps a group for one person ready, so that friends nearby can join.
    let is_real = match field(group, "active").as_bool() {
        Some(active) => active,
        None => members.len() > 1 || text(group, "initial_session_type") != Some("IN_PERSON"),
    };
    if !is_real && !(members.len() > 1 && !host) {
        return None;
    }
    Some(Group {
        id: id.into(),
        host,
        link: link(group),
        members,
        most: field(group, "max_member_count")
            .as_u64()
            .filter(|most| *most > 0)
            .map_or(MOST_PEOPLE, |most| most as usize),
    })
}

/// What friends have to open. Spotify's own short link also works on phones without the app.
fn link(group: &Value) -> Option<Arc<str>> {
    let own = text(group, "join_session_url").filter(|url| url.starts_with("https://") && invite(url).is_some());
    let made = || {
        let address = text(group, "join_session_token").map(|token| format!("socialsession/{token}"));
        let address = address.or_else(|| text(group, "join_session_uri").map(str::to_owned))?;
        Some(format!("https://open.spotify.com/socialsession/{}", token(&address)?))
    };
    own.map(str::to_owned).or_else(made).map(Into::into)
}

fn read_member(entry: &Value, owner: &str, me: &str) -> Option<Member> {
    let person = Some(field(entry, "member")).filter(|inner| inner.is_object()).unwrap_or(entry);
    let named = text(person, "uri").and_then(|uri| uri.strip_prefix("spotify:user:"));
    let id = text(person, "id").or(named).or_else(|| text(person, "username"))?;
    let name = text(person, "display_name").or_else(|| text(person, "name")).or_else(|| text(person, "username"));
    let image = |(name, width): (&str, u32)| {
        let url = text(person, name)?.replacen("spotify:image:", "https://i.scdn.co/image/", 1);
        Some(Image { url: url.into(), width })
    };
    Some(Member {
        id: id.into(),
        name: name.unwrap_or(id).into(),
        images: [("image_url", 64), ("large_image_url", 300)].into_iter().filter_map(image).collect(),
        host: id == owner,
        you: field(entry, "is_current_user").as_bool().unwrap_or(id == me),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0Invented0Token0000007";

    #[test]
    fn finds_an_invitation_in_whatever_was_pasted() {
        let good = [
            format!("https://open.spotify.com/socialsession/{TOKEN}"),
            format!("https://open.spotify.com/intl-de/socialsession/{TOKEN}?si=abc&x=1"),
            format!("spotify:socialsession:{TOKEN}"),
            format!("Come and listen! (https://open.spotify.com/socialsession/{TOKEN}). See you"),
            format!("open.spotify.com/socialsession/{TOKEN}#a"),
        ];
        for text in good {
            assert_eq!(invite(&text), Some(Invite::Token(TOKEN.into())), "{text}");
        }
        let short = invite("Join: https://spotify.link/aB3dE").unwrap();
        assert_eq!(short, Invite::Short("https://spotify.link/aB3dE".into()));
        for bad in [
            "",
            "rain on tin",
            "https://example.com/socialsession/0Invented0Token0000007",
            "https://open.spotify.com.example.com/socialsession/0Invented0Token0000007",
            "https://open.spotify.com/track/0Invented0Token0000007",
            "https://open.spotify.com/socialsession/../../x",
            "https://spotify.link.example.com/abc",
            "https://spotify.link/",
            "https://evil.app.link/abc",
        ] {
            assert_eq!(invite(bad), None, "{bad}");
        }
    }

    #[test]
    fn finds_the_token_wherever_a_short_link_leads() {
        for text in [
            format!("https://open.spotify.com/socialsession/{TOKEN}?si=1"),
            format!(
                "https://spotify.app.link/?$canonical_url=https%3A%2F%2Fopen.spotify.com%2Fsocialsession%2F{TOKEN}%3Fsi%3D1"
            ),
            format!("<meta property=\"og:url\" content=\"spotify:socialsession:{TOKEN}\"/>"),
        ] {
            assert_eq!(token(&text).as_deref(), Some(TOKEN), "{text}");
        }
        assert_eq!(token("socialsession/abc"), None, "too short to be one");
    }

    fn answer() -> Value {
        json!({
            "session_id": "g1", "session_owner_id": "ann", "is_session_owner": false, "active": true,
            "join_session_token": TOKEN, "max_member_count": 5,
            "session_members": [
                { "id": "me", "display_name": "", "username": "me", "is_current_user": true },
                { "id": "ann", "display_name": "Ann Example", "image_url": "spotify:image:ab12",
                  "large_image_url": "https://i.scdn.co/image/cd34" },
                { "display_name": "nobody" },
            ],
        })
    }

    #[test]
    fn reads_a_group() {
        let group = read(answer().to_string().as_bytes(), "me").unwrap().unwrap();
        assert_eq!((&*group.id, group.host, group.most), ("g1", false, 5));
        assert_eq!(group.link.as_deref(), Some(&*format!("https://open.spotify.com/socialsession/{TOKEN}")));
        let people: Vec<_> = group.members.iter().map(|it| (&*it.id, &*it.name, it.host, it.you)).collect();
        assert_eq!(people, [("ann", "Ann Example", true, false), ("me", "me", false, true)], "the host comes first");
        let pictures: Vec<_> = group.members[0].images.iter().map(|image| &*image.url).collect();
        assert_eq!(pictures, ["https://i.scdn.co/image/ab12", "https://i.scdn.co/image/cd34"]);
    }

    #[test]
    fn reads_the_other_spelling_too() {
        let other = json!({ "session": {
            "sessionId": "g2", "sessionOwnerId": "me",
            "joinSessionUrl": "https://spotify.link/aB3dE",
            "sessionMembers": [
                { "member": { "uri": "spotify:user:me", "name": "Me Myself" } },
                { "member": { "uri": "spotify:user:bo", "name": "Bo" } },
            ],
        }});
        let group = read(other.to_string().as_bytes(), "me").unwrap().unwrap();
        assert_eq!((group.host, group.link.as_deref(), group.most), (true, Some("https://spotify.link/aB3dE"), 32));
        assert_eq!(group.members.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["Me Myself", "Bo"]);
        assert!(group.members[0].you && group.members[0].host);
    }

    #[test]
    fn a_group_that_only_waits_in_the_background_is_none() {
        let read = |value: Value| read(value.to_string().as_bytes(), "me").unwrap();
        let mut alone = json!({ "session_id": "g", "session_owner_id": "me", "initial_session_type": "IN_PERSON",
            "session_members": [{ "id": "me" }] });
        assert!(read(alone.clone()).is_none());
        alone["initial_session_type"] = "REMOTE".into();
        assert!(read(alone.clone()).is_some(), "started on purpose");
        alone["active"] = false.into();
        assert!(read(alone).is_none());
        let mut paused = answer();
        paused["active"] = false.into();
        assert!(read(paused).is_some(), "somebody else's group with people in it is real");
        assert!(read(json!({})).is_none() && read(json!([])).is_none());
        assert!(super::read(b"", "me").unwrap().is_none() && super::read(b"<html>", "me").is_err());
    }

    #[test]
    fn a_strange_address_is_not_passed_on() {
        let mut group = answer();
        group["join_session_url"] = "https://example.com/socialsession/x".into();
        let group = read(group.to_string().as_bytes(), "me").unwrap().unwrap();
        assert_eq!(group.link.as_deref(), Some(&*format!("https://open.spotify.com/socialsession/{TOKEN}")));
    }

    #[test]
    fn knows_when_a_song_was_taken() {
        assert!(is_accepted(br#"{"status":"RECOVERED"}"#) && is_accepted(br#"{"status":"success"}"#));
        assert!(is_accepted(b"") && is_accepted(b"{}"), "Spotify said nothing against it");
        assert!(!is_accepted(br#"{"status":"FAILED"}"#));
    }

    #[test]
    fn names_a_try_in_the_right_form() {
        let name = attempt();
        let lengths: Vec<usize> = name.split('-').map(str::len).collect();
        assert_eq!(lengths, [8, 4, 4, 4, 12], "{name}");
        assert!(&name[14..15] == "4" && "89ab".contains(&name[19..20]) && name != attempt(), "{name}");
    }
}
