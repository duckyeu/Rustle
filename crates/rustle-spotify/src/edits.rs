//! Changes to the listener's library. Each one is sent once and never repeated by
//! itself, because the first try may have worked even if its answer got lost.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use http::{Method, StatusCode};
use librespot_core::error::ErrorKind;
use librespot_core::{Error, Session};
use librespot_protocol::playlist4_external::{
    Add, ChangeInfo, Delta, Item, ListAttributes, ListChanges, Mov, Op, Rem, SelectedListContent, op,
};
use protobuf::{CodedInputStream, CodedOutputStream, Message, MessageField};
use rustle_core::{Kind, Uri};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::reader::{Answer, PATIENCE, encoded, numbered, plain, status, unreadable, within};
use crate::stats::{JSON, PAGES, prepared, question, send};
use crate::{Audience, Change, Cover, Outcome, Who, covers, pictures};

const COLLECTION: &str = "application/vnd.collection-v2.spotify.proto";
const PROTOBUF: &str = "application/x-protobuf";
/// Where Spotify's own apps say what a picture is for, and who can see a playlist. Other
/// changes go to the nearest host.
const HOST: &str = "https://spclient.wg.spotify.com";
/// The two parts of the collection that Rustle knows: what the listener likes, and the
/// artists whom they follow.
pub const LIKED: &str = "collection";
pub const ARTISTS: &str = "artist";
/// The question that follows people, or no longer does. See the others of its kind.
const PEOPLE: &str = "c00e0cb6c7766e7230fc256cf4fe07aec63b53d1160a323940fce7b664e95596";
/// A large file on a slow line takes a while, and nothing has changed until it is there.
const UPLOAD_PATIENCE: Duration = Duration::from_secs(120);
/// How long to wait before each look at whether Spotify has done something.
const LOOKS: [Duration; 4] =
    [Duration::from_millis(300), Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(6)];
/// Guards against a list that never ends.
const MOST_PAGES: usize = 100;

/// `folder` keeps the listener's own picture.
pub async fn make(session: &Session, folder: &Path, change: &Change) -> Answer<Outcome> {
    match change {
        Change::Like(item, like) => collect(session, LIKED, *item, *like).await?,
        Change::Follow(Who::Artist(artist), follow) => collect(session, ARTISTS, *artist, *follow).await?,
        Change::Follow(Who::Person(account), follow) => follow_person(session, account, *follow).await?,
        Change::Create { name, songs, private } => return create(session, name, songs, *private).await,
        Change::Add { playlist, songs, twice } => {
            let rows = if *twice { Vec::new() } else { rows(session, *playlist).await?.1 };
            let fresh: Vec<Uri> =
                songs.iter().copied().filter(|song| !rows.iter().any(|row| row.uri == song.to_string())).collect();
            if fresh.is_empty() {
                return Ok(Outcome::Already);
            }
            edit(session, *playlist, None, add(&fresh)).await?;
        }
        Change::Remove { playlist, song, copy } => {
            let (revision, rows) = rows(session, *playlist).await?;
            let index = place(&rows, *song, *copy).ok_or("That song is no longer in the playlist.")?;
            edit(session, *playlist, Some(revision), remove(index, *song)).await?;
        }
        Change::Move { playlist, song, after } => {
            let (revision, rows) = rows(session, *playlist).await?;
            let find = |(song, copy): (Uri, usize)| {
                place(&rows, song, copy).map(|index| &rows[index]).ok_or("The playlist was changed meanwhile.")
            };
            let op = shift(find(*song)?, after.map(find).transpose()?);
            edit(session, *playlist, Some(revision), op).await?;
        }
        Change::Rename { playlist, name } => edit(session, *playlist, None, rename(name)).await?,
        Change::Picture { playlist, file } => return picture(session, *playlist, file.clone()).await,
        Change::Keep { playlist, keep } => {
            change_library(session, library_change(*playlist, *keep, now())).await?;
        }
        Change::Show { playlist, to } => return show(session, *playlist, *to).await,
        Change::Portrait(Some((address, picture))) => {
            return portrait(session, folder, address, picture.clone()).await;
        }
        Change::Portrait(None) => return no_portrait(session).await,
    }
    Ok(Outcome::Done)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

/// Why a change did not work. Nothing else keeps track of that, so it names the number of the
/// answer, and the step if there are several.
fn refused(error: &Error, step: &str) -> Arc<str> {
    let reason = match error.kind {
        _ if status(error) == Some(StatusCode::CONFLICT) => {
            return "It was changed somewhere else at the same time. Try again.".into();
        }
        ErrorKind::PermissionDenied => "Spotify does not let you change this.",
        _ => plain(error),
    };
    numbered(reason, error, step)
}

async fn post(session: &Session, path: &str, kind: &'static str, body: impl Into<Bytes>) -> Answer<Bytes> {
    let address = format!("{}{path}", within(session.spclient().base_url()).await?);
    post_to(session, &address, kind, body).await
}

async fn post_to(session: &Session, address: &str, kind: &'static str, body: impl Into<Bytes>) -> Answer<Bytes> {
    wait_for(PATIENCE, "", send(session, Method::POST, address, kind, body.into())).await
}

async fn wait_for<T>(patience: Duration, step: &str, work: impl Future<Output = Result<T, Error>>) -> Answer<T> {
    match timeout(patience, work).await {
        Ok(answer) => answer.map_err(|error| refused(&error, step)),
        Err(_) => Err("Spotify did not answer in time.".into()),
    }
}

/// Adds something to a part of the collection, or takes it out.
async fn collect(session: &Session, part: &str, item: Uri, keep: bool) -> Answer<()> {
    let body = collection(&session.username(), part, item, keep, now() / 1000).map_err(unreadable)?;
    post(session, "/collection/v2/write", COLLECTION, body).await.map(|_| ())
}

fn collection(user: &str, part: &str, what: Uri, keep: bool, seconds: i64) -> protobuf::Result<Vec<u8>> {
    let mut item = Vec::new();
    let mut writer = CodedOutputStream::vec(&mut item);
    writer.write_string(1, &what.to_string())?;
    if keep {
        writer.write_int64(2, seconds)?;
    } else {
        writer.write_bool(3, true)?;
    }
    writer.flush()?;
    drop(writer);
    let mut request = Vec::new();
    let mut writer = CodedOutputStream::vec(&mut request);
    writer.write_string(1, user)?;
    writer.write_string(2, part)?;
    writer.write_bytes(3, &item)?;
    writer.flush()?;
    drop(writer);
    Ok(request)
}

async fn follow_person(session: &Session, account: &str, follow: bool) -> Answer<()> {
    let name = if follow { "followUsers" } else { "unfollowUsers" };
    let question = question(name, PEOPLE, &json!({ "usernames": [account] }));
    let answer = post_to(session, PAGES, JSON, question.to_string()).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(unreadable)?;
    if is_done(&answer, name) { Ok(()) } else { Err(unreadable(())) }
}

/// The question as such may be fine even if Spotify did not do what it is about.
fn is_done(answer: &Value, name: &str) -> bool {
    answer["data"][name]["responses"].as_array().into_iter().flatten().any(|one| one["result"] == true)
}

async fn create(session: &Session, name: &str, songs: &[Uri], private: bool) -> Answer<Outcome> {
    let body = json!({ "ops": [{
        "kind": "UPDATE_LIST_ATTRIBUTES",
        "updateListAttributes": { "newAttributes": { "values": { "name": name } } },
    }]});
    let path = if private { "/playlist/v2/playlist?base-permission=BLOCKED" } else { "/playlist/v2/playlist" };
    let answer = post(session, path, JSON, body.to_string()).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(unreadable)?;
    let uri = answer["uri"].as_str().and_then(|uri| uri.parse().ok()).filter(|uri: &Uri| uri.kind() == Kind::Playlist);
    let playlist = uri.ok_or_else(|| unreadable(()))?;
    if private {
        // Nobody knows about it yet, so it can still be left alone.
        close(session, playlist).await.map_err(|reason| -> Arc<str> {
            format!("Spotify did not keep the playlist private, so Rustle did not use it. {reason}").into()
        })?;
    }
    change_library(session, library_change(playlist, true, now())).await?;
    if !songs.is_empty() {
        edit(session, playlist, None, add(songs)).await?;
    }
    Ok(Outcome::Created(playlist))
}

/// Makes sure that a new playlist is private before anything is in it.
async fn close(session: &Session, playlist: Uri) -> Answer<()> {
    let looks = [Duration::ZERO, LOOKS[0], LOOKS[1]];
    if has_arrived(&looks, || is_private(session, playlist)).await == Some(true) {
        return Ok(());
    }
    match set_private(session, playlist, true).await? {
        Outcome::Unclear => Err("It did not confirm it.".into()),
        _ => Ok(()),
    }
}

/// Decides who can see a playlist. Spotify keeps this in two places: who may open it, and
/// whether it is on the listener's profile.
async fn show(session: &Session, playlist: Uri, to: Audience) -> Answer<Outcome> {
    let on_profile = change_library(session, profile_change(playlist, to == Audience::Profile));
    if to != Audience::Private {
        let outcome = set_private(session, playlist, false).await?;
        return on_profile.await.map(|()| outcome);
    }
    // What counts is that nobody can open it. Without that, it is of no use on the profile.
    let _ = on_profile.await;
    set_private(session, playlist, true).await
}

fn access_to(playlist: Uri) -> String {
    format!("{HOST}/playlist-permission/v1/playlist/{}/permission/base", playlist.id())
}

/// What Spotify keeps about who may open a playlist, with a number that changes every time.
async fn access(session: &Session, playlist: Uri) -> Answer<Value> {
    let address = access_to(playlist);
    let answer = wait_for(PATIENCE, "", send(session, Method::GET, &address, JSON, Bytes::new())).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(unreadable)?;
    if answer.is_object() { Ok(answer) } else { Err(unreadable(())) }
}

/// Whether only the listener may open it, and those whom they have invited.
fn is_closed(access: &Value) -> Option<bool> {
    match access["permissionLevel"].as_str()? {
        "BLOCKED" => Some(true),
        "VIEWER" | "CONTRIBUTOR" => Some(false),
        _ => None,
    }
}

pub async fn is_private(session: &Session, playlist: Uri) -> Answer<bool> {
    is_closed(&access(session, playlist).await?).ok_or_else(|| unreadable(()))
}

/// Closes a playlist for others or opens it, and looks whether that has worked. Nobody should
/// believe that something is private while it is not.
async fn set_private(session: &Session, playlist: Uri, private: bool) -> Answer<Outcome> {
    let mut access = access(session, playlist).await?;
    if is_closed(&access) == Some(private) {
        return Ok(Outcome::Done);
    }
    // Everything else goes back as it came.
    access["permissionLevel"] = if private { "BLOCKED" } else { "VIEWER" }.into();
    let body = access.to_string().into();
    settle(session, Method::POST, &access_to(playlist), body, "while changing who can see it").await?;
    match has_arrived(&LOOKS, || async { Ok(is_private(session, playlist).await? == private) }).await {
        Some(true) => Ok(Outcome::Done),
        Some(false) => Err("Spotify did not change who can see this playlist.".into()),
        None => Ok(Outcome::Unclear),
    }
}

/// Changes something about the list of the listener's playlists.
async fn change_library(session: &Session, op: Value) -> Answer<()> {
    let path = format!("/playlist/v2/user/{}/rootlist/changes", encoded(&session.username()));
    let changes = json!({ "deltas": [{ "ops": [op], "info": { "source": { "client": "WEBPLAYER" } } }] });
    post(session, &path, JSON, changes.to_string()).await.map(|_| ())
}

/// Puts a playlist on the listener's profile, or takes it down.
fn profile_change(playlist: Uri, show: bool) -> Value {
    let values = json!({ "public": show, "formatAttributes": [], "availableSignals": [] });
    json!({
        "kind": "UPDATE_ITEM_ATTRIBUTES",
        "updateItemAttributes": {
            "newAttributes": { "values": values, "noValue": [] },
            "item": { "uri": playlist.to_string() },
        },
    })
}

/// Shows a playlist in the library, or takes it out. Spotify's own apps delete playlists
/// in the same way.
fn library_change(playlist: Uri, keep: bool, time: i64) -> Value {
    let uri = playlist.to_string();
    if keep {
        let item = json!({ "uri": uri, "attributes": { "timestamp": time.to_string() } });
        json!({ "kind": "ADD", "add": { "items": [item], "addFirst": true } })
    } else {
        json!({ "kind": "REM", "rem": { "items": [{ "uri": uri }], "itemsAsKey": true } })
    }
}

/// With a revision, Spotify refuses the change if the playlist is no longer the same.
async fn edit(session: &Session, playlist: Uri, revision: Option<Vec<u8>>, op: Op) -> Answer<()> {
    let info = ChangeInfo { user: Some(session.username()), timestamp: Some(now()), ..Default::default() };
    let delta = Delta { ops: vec![op], info: MessageField::some(info), ..Default::default() };
    let changes = ListChanges { base_revision: revision, deltas: vec![delta], ..Default::default() };
    let path = format!("/playlist/v2/playlist/{}/changes", playlist.id());
    post(session, &path, PROTOBUF, changes.write_to_bytes().map_err(unreadable)?).await.map(|_| ())
}

fn item(song: Uri) -> Item {
    Item { uri: Some(song.to_string()), ..Default::default() }
}

fn add(songs: &[Uri]) -> Op {
    let add = Add { items: songs.iter().copied().map(item).collect(), add_last: Some(true), ..Default::default() };
    Op { kind: Some(op::Kind::ADD.into()), add: MessageField::some(add), ..Default::default() }
}

fn remove(index: usize, song: Uri) -> Op {
    let rem = Rem { from_index: Some(index as i32), length: Some(1), items: vec![item(song)], ..Default::default() };
    Op { kind: Some(op::Kind::REM.into()), rem: MessageField::some(rem), ..Default::default() }
}

impl Row {
    /// Names this very row, also if the same song is there twice.
    fn key(&self) -> Item {
        let mut item = Item { uri: Some(self.uri.clone()), ..Default::default() };
        if !self.id.is_empty() {
            item.attributes.mut_or_insert_default().set_item_id(self.id.clone());
        }
        item
    }
}

fn shift(row: &Row, after: Option<&Row>) -> Op {
    let mut mov = Mov { items: vec![row.key()], ..Default::default() };
    match after {
        Some(after) => mov.add_after_item = MessageField::some(after.key()),
        None => mov.set_add_first(true),
    }
    Op { kind: Some(op::Kind::MOV.into()), mov: MessageField::some(mov), ..Default::default() }
}

/// Sends a picture to Spotify, for `whose` kind of thing. The answer is a name for it, which
/// is only good for a short time.
async fn upload(session: &Session, whose: &str, file: Vec<u8>) -> Answer<String> {
    let address = format!("https://image-upload.spotify.com/v4/{whose}");
    let sending = send(session, Method::POST, &address, "image/jpeg", file.into());
    let answer = wait_for(UPLOAD_PATIENCE, "while uploading", sending).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(unreadable)?;
    let token = answer["uploadToken"].as_str().filter(|token| !token.is_empty());
    Ok(token.ok_or_else(|| unreadable(()))?.to_owned())
}

/// Looks a few times, because Spotify needs a moment. `None` means that the last look got no
/// answer.
async fn has_arrived<Look>(pauses: &[Duration], look: impl Fn() -> Look) -> Option<bool>
where
    Look: Future<Output = Answer<bool>>,
{
    let mut seen = None;
    for pause in pauses {
        tokio::time::sleep(*pause).await;
        seen = look().await.ok();
        if seen == Some(true) {
            break;
        }
    }
    seen
}

/// Gives the listener a new picture. Until the last step has worked, the old one stays.
async fn portrait(session: &Session, folder: &Path, address: &str, picture: Cover) -> Answer<Outcome> {
    let file = tokio::task::spawn_blocking(move || picture.file()).await.ok().flatten();
    let file = file.ok_or("Rustle could not make a file out of this picture.")?;
    let before = portraits(session).await;
    let token = upload(session, "user-profile", file.clone()).await?;
    let place = format!("{}/{}", portrait_of(&session.username()), encoded(&token));
    let mut outcome = settle(session, Method::POST, &place, Bytes::new(), "while saving").await?;
    if let Ok(before) = before {
        let is_there = || async { Ok(portraits(session).await?.iter().any(|name| !before.contains(name))) };
        // Spotify may take much longer to show it, so a no says nothing.
        if has_arrived(&LOOKS[..3], is_there).await == Some(true) {
            outcome = Outcome::Pictured(address.into());
        }
    }
    if outcome != Outcome::Unclear {
        // Spotify's own address for it takes a while. Until then it comes from here.
        let kept = covers::file(folder, address);
        let _ = tokio::task::spawn_blocking(move || covers::keep(&kept, &file)).await;
    }
    Ok(outcome)
}

async fn no_portrait(session: &Session) -> Answer<Outcome> {
    settle(session, Method::DELETE, &portrait_of(&session.username()), Bytes::new(), "while removing").await
}

/// The names of the listener's pictures in the place where Spotify keeps them. Its profiles
/// notice a new one much later.
async fn portraits(session: &Session) -> Answer<Vec<String>> {
    let address = format!("{HOST}/identity/v3/user/username/{}", encoded(&session.username()));
    let answer = send(session, Method::GET, &address, "application/protobuf", Bytes::new());
    read_portraits(&wait_for(PATIENCE, "", answer).await?).map_err(unreadable)
}

fn read_portraits(bytes: &[u8]) -> protobuf::Result<Vec<String>> {
    // Both the person and each picture keep what counts here in the field 3.
    const WANTED: u32 = 26;
    let mut names = Vec::new();
    let mut input = CodedInputStream::from_bytes(bytes);
    while let Some(tag) = input.read_raw_tag_or_eof()? {
        if tag != WANTED {
            skip(tag, &mut input)?;
            continue;
        }
        let picture = input.read_bytes()?;
        let mut picture = CodedInputStream::from_bytes(&picture);
        while let Some(tag) = picture.read_raw_tag_or_eof()? {
            match tag {
                WANTED => {
                    let address = picture.read_string()?;
                    names.push(address.rsplit('/').next().unwrap_or_default().to_owned());
                }
                _ => skip(tag, &mut picture)?,
            }
        }
    }
    Ok(names)
}

fn portrait_of(user: &str) -> String {
    format!("{HOST}/identity/v3/profile-image/{}", encoded(user))
}

/// The step that changes something.
async fn settle(session: &Session, method: Method, address: &str, body: Bytes, step: &str) -> Answer<Outcome> {
    let request = wait_for(PATIENCE, "", prepared(session, method, address, JSON, body)).await?;
    settled(timeout(PATIENCE, session.http_client().request_body(request)).await.ok(), step)
}

/// What became of such a step. `None` means that no answer came in time.
fn settled(answer: Option<Result<Bytes, Error>>, step: &str) -> Answer<Outcome> {
    match answer {
        Some(Ok(_)) => Ok(Outcome::Done),
        Some(Err(error)) if is_no(&error) => Err(refused(&error, step)),
        _ => Ok(Outcome::Unclear),
    }
}

/// Whether nothing can have changed, because Spotify said so or was never reached.
fn is_no(error: &Error) -> bool {
    match status(error) {
        Some(status) => !status.is_server_error(),
        None => matches!(error.kind, ErrorKind::Unavailable | ErrorKind::ResourceExhausted),
    }
}

/// Spotify wants the picture first, then to be told whose it is, and only then uses it. It
/// may say yes to that and still not do it, so what counts is what the playlist says then.
async fn picture(session: &Session, playlist: Uri, file: PathBuf) -> Answer<Outcome> {
    let square = move || pictures::middle(&pictures::decode(&std::fs::read(file).ok()?)?);
    let square = tokio::task::spawn_blocking(square).await.ok().flatten();
    let square = square.ok_or("This file is not a picture that Rustle can read. JPEG and PNG always work.")?;
    let token = upload(session, "playlist", square).await?;
    let place = format!("{HOST}/playlist/v2/playlist/{}/register-image", playlist.id());
    let answer = post_to(session, &place, JSON, json!({ "uploadToken": token }).to_string()).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(unreadable)?;
    let id = answer["picture"].as_str().and_then(base64).filter(|id| id.len() == 20).ok_or_else(|| unreadable(()))?;
    let name: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    let op = attributes(ListAttributes { picture: Some(id.clone()), ..Default::default() });
    let sent = edit(session, playlist, None, op).await;
    let looks = if sent.is_ok() { &LOOKS[..] } else { &LOOKS[..1] };
    let seen = has_arrived(looks, || async { Ok(picture_of(session, playlist).await? == id) }).await;
    kept(sent, seen, format!("https://i.scdn.co/image/{name}").into())
}

/// Spotify's own name for the picture that a playlist has.
async fn picture_of(session: &Session, playlist: Uri) -> Answer<Vec<u8>> {
    let path = format!("/playlist/v2/playlist/{}", playlist.id());
    let bytes = within(session.spclient().request(&Method::GET, &path, None, None)).await?;
    let list = SelectedListContent::parse_from_bytes(&bytes).map_err(unreadable)?;
    Ok(list.attributes.picture().to_vec())
}

/// What became of a playlist's picture, from the answer to the last step and from a look at it.
fn kept(sent: Answer<()>, seen: Option<bool>, address: Arc<str>) -> Answer<Outcome> {
    match (sent, seen) {
        (_, Some(true)) => Ok(Outcome::Pictured(address)),
        (Err(reason), _) => Err(reason),
        (Ok(()), Some(false)) => Err("Spotify took the picture, but the playlist still has the old one.".into()),
        (Ok(()), None) => Ok(Outcome::Unclear),
    }
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut bytes, mut bits, mut held) = (Vec::new(), 0_u32, 0);
    for letter in text.trim_end_matches('=').bytes() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        (bits, held) = (bits << 6 | u32::from(value), held + 6);
        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held) as u8);
        }
    }
    Some(bytes)
}

fn rename(name: &str) -> Op {
    attributes(ListAttributes { name: Some(name.into()), ..Default::default() })
}

fn attributes(values: ListAttributes) -> Op {
    let mut op = Op { kind: Some(op::Kind::UPDATE_LIST_ATTRIBUTES.into()), ..Default::default() };
    let update = op.update_list_attributes.mut_or_insert_default();
    update.new_attributes.mut_or_insert_default().values = MessageField::some(values);
    op
}

/// Where a song is, if the same one is there more than once.
fn place(rows: &[Row], song: Uri, copy: usize) -> Option<usize> {
    let song = song.to_string();
    rows.iter().enumerate().filter(|(_, row)| row.uri == song).nth(copy).map(|(index, _)| index)
}

/// One entry of a playlist.
struct Row {
    uri: String,
    /// Tells copies of the same song apart.
    id: Vec<u8>,
}

/// Everything in a playlist, also what Rustle does not show, with the revision it was read from.
async fn rows(session: &Session, playlist: Uri) -> Answer<(Vec<u8>, Vec<Row>)> {
    let mut all: Vec<Row> = Vec::new();
    let mut revision: Option<Vec<u8>> = None;
    for _ in 0..MOST_PAGES {
        let mut path = format!("/playlist/v2/playlist/{}", playlist.id());
        if !all.is_empty() {
            path.push_str(&format!("?from={}&length=1000", all.len()));
        }
        let bytes = within(session.spclient().request(&Method::GET, &path, None, None)).await?;
        let list = SelectedListContent::parse_from_bytes(&bytes).map_err(unreadable)?;
        if *revision.get_or_insert_with(|| list.revision().to_vec()) != list.revision()
            || list.contents.pos().max(0) as usize != all.len()
        {
            return Err("The playlist is being changed somewhere else. Try again.".into());
        }
        let before = all.len();
        all.extend(
            list.contents
                .items
                .iter()
                .map(|item| Row { uri: item.uri().to_owned(), id: item.attributes.item_id().to_vec() }),
        );
        if all.len() >= list.length().max(0) as usize {
            return Ok((revision.unwrap_or_default(), all));
        }
        if all.len() == before {
            break;
        }
    }
    Err(unreadable(()))
}

/// Everything in a part of the collection and since when, newest first.
pub async fn collected(session: &Session, part: &str) -> Answer<Vec<(Uri, i64)>> {
    let mut found = Vec::new();
    let mut token = String::new();
    for _ in 0..MOST_PAGES {
        let body = collection_page(&session.username(), part, &token).map_err(unreadable)?;
        let answer = post(session, "/collection/v2/paging", COLLECTION, body).await?;
        let (uris, next) = read_collection(&answer).map_err(unreadable)?;
        found.extend(uris);
        if next.is_empty() || next == token {
            break;
        }
        token = next;
    }
    found.sort_by_key(|(_, added)| std::cmp::Reverse(*added));
    Ok(found)
}

fn collection_page(user: &str, part: &str, token: &str) -> protobuf::Result<Vec<u8>> {
    let mut request = Vec::new();
    let mut writer = CodedOutputStream::vec(&mut request);
    writer.write_string(1, user)?;
    writer.write_string(2, part)?;
    writer.write_string(3, token)?;
    writer.write_int32(4, 300)?;
    writer.flush()?;
    drop(writer);
    Ok(request)
}

type Saved = Vec<(Uri, i64)>;

/// What is in one part of the collection and when it was added, and how to get the next part.
fn read_collection(bytes: &[u8]) -> protobuf::Result<(Saved, String)> {
    let (mut found, mut next) = (Vec::new(), String::new());
    let mut input = CodedInputStream::from_bytes(bytes);
    while let Some(tag) = input.read_raw_tag_or_eof()? {
        match tag {
            10 => {
                let item = input.read_bytes()?;
                let mut item = CodedInputStream::from_bytes(&item);
                let (mut uri, mut added, mut gone) = (String::new(), 0, false);
                while let Some(tag) = item.read_raw_tag_or_eof()? {
                    match tag {
                        10 => uri = item.read_string()?,
                        16 => added = item.read_int64()?,
                        24 => gone = item.read_bool()?,
                        _ => skip(tag, &mut item)?,
                    }
                }
                found.extend(uri.parse().ok().filter(|_| !gone).map(|uri| (uri, added)));
            }
            18 => next = input.read_string()?,
            _ => skip(tag, &mut input)?,
        }
    }
    Ok((found, next))
}

fn skip(tag: u32, input: &mut CodedInputStream<'_>) -> protobuf::Result<()> {
    match tag & 7 {
        0 => input.read_raw_varint64().map(|_| ()),
        1 => input.skip_raw_bytes(8),
        2 => input.read_bytes().map(|_| ()),
        5 => input.skip_raw_bytes(4),
        _ => Err(std::io::Error::from(std::io::ErrorKind::InvalidData).into()),
    }
}

#[cfg(test)]
mod tests {
    use librespot_core::http_client::{HttpClient, HttpClientError};

    use super::*;

    fn uri(kind: Kind, letter: char) -> Uri {
        Uri::new(kind, &letter.to_string().repeat(22)).unwrap()
    }

    #[test]
    fn likes_and_unlikes() {
        let song = uri(Kind::Track, 'a');
        let read = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let like = collection("me", LIKED, song, true, 300).unwrap();
        assert_eq!(&like[..4], [10, 2, b'm', b'e']);
        assert!(read(&like).contains("collection") && read(&like).contains(&song.to_string()));
        // Field 2 is the time 300, field 3 says that it is gone.
        assert!(like.ends_with(&[16, 172, 2]));
        assert!(collection("me", LIKED, song, false, 300).unwrap().ends_with(&[24, 1]));

        let artist = uri(Kind::Artist, 'b');
        let follow = collection("me", ARTISTS, artist, true, 300).unwrap();
        assert_eq!(&follow[4..11], [&[18, 6][..], b"artis"].concat(), "a part of its own");
        assert!(read(&follow).contains(&artist.to_string()) && !read(&follow).contains("collection"));
    }

    #[test]
    fn people_are_only_followed_if_spotify_says_so() {
        let answer = |result: Value| {
            let response = json!({ "__typename": "FollowUserResult", "username": "a", "result": result });
            json!({ "data": { "followUsers": { "responses": [response] } } })
        };
        assert!(is_done(&answer(json!(true)), "followUsers"));
        assert!(!is_done(&answer(json!(false)), "followUsers") && !is_done(&answer(json!(null)), "followUsers"));
        assert!(!is_done(&answer(json!(true)), "unfollowUsers"), "that was another question");
        assert!(!is_done(&json!({ "errors": [{ "message": "PersistedQueryNotFound" }] }), "followUsers"));
    }

    #[test]
    fn nothing_is_called_private_that_may_not_be() {
        let level = |level: &str| is_closed(&json!({ "revision": "AAEC", "permissionLevel": level }));
        assert_eq!(["BLOCKED", "VIEWER", "CONTRIBUTOR"].map(level), [Some(true), Some(false), Some(false)]);
        assert_eq!([level("UNKNOWN"), level("MADE_FOR"), is_closed(&json!({}))], [None; 3]);
        assert_eq!(is_closed(&json!({ "error": { "status": 404 } })), None);
        let address = access_to(uri(Kind::Playlist, 'p'));
        assert!(address.ends_with(&format!("/playlist-permission/v1/playlist/{}/permission/base", "p".repeat(22))));
    }

    #[test]
    fn a_playlist_comes_on_the_profile_without_leaving_the_library() {
        let playlist = uri(Kind::Playlist, 'p');
        for show in [true, false] {
            let op = profile_change(playlist, show);
            assert_eq!(op["kind"], "UPDATE_ITEM_ATTRIBUTES");
            assert_eq!(op["updateItemAttributes"]["item"], json!({ "uri": playlist.to_string() }));
            assert_eq!(op["updateItemAttributes"]["newAttributes"]["values"]["public"], show);
        }
    }

    #[test]
    fn removes_the_copy_that_was_meant() {
        let song = uri(Kind::Track, 'a');
        let b = uri(Kind::Track, 'b').to_string();
        let row = |(i, uri): (u8, String)| Row { uri, id: vec![i] };
        let rows = ["spotify:local:x".into(), song.to_string(), b, song.to_string()];
        let rows: Vec<Row> = (0..).zip(rows).map(row).collect();
        assert_eq!([0, 1, 2].map(|copy| place(&rows, song, copy)), [Some(1), Some(3), None]);
        let op = remove(3, song);
        assert_eq!((op.kind(), op.rem.from_index(), op.rem.length()), (op::Kind::REM, 3, 1));
        assert_eq!(op.rem.items[0].uri(), song.to_string());

        let op = shift(&rows[3], Some(&rows[1]));
        let id = |item: &Item| item.attributes.item_id().to_vec();
        assert_eq!((id(&op.mov.items[0]), id(&op.mov.add_after_item)), (vec![3], vec![1]));
        let op = shift(&rows[3], None);
        assert!(op.mov.add_first() && op.mov.add_after_item.is_none() && op.is_initialized());
    }

    #[test]
    fn a_playlist_is_told_which_picture_it_has() {
        assert_eq!(base64("q2dwbAAA2oQ=").unwrap(), [0xab, 0x67, 0x70, 0x6c, 0, 0, 0xda, 0x84]);
        assert!(base64("a b").is_none());
        let op = attributes(ListAttributes { picture: Some(vec![1; 20]), ..Default::default() });
        assert_eq!(op.update_list_attributes.new_attributes.values.picture(), [1; 20]);
    }

    #[test]
    fn a_picture_only_counts_once_spotify_shows_it() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let looks = |answers: &[Answer<bool>]| {
            let asked = std::cell::Cell::new(0);
            let look = || async {
                asked.set(asked.get() + 1);
                answers[asked.get() - 1].clone()
            };
            let seen = runtime.block_on(has_arrived(&vec![Duration::ZERO; answers.len()], look));
            (seen, asked.get())
        };
        let lost = || Err("Spotify could not be reached.".into());
        assert_eq!(looks(&[Ok(false), lost(), Ok(true), Ok(false)]), (Some(true), 3), "no more than needed");
        assert_eq!(looks(&[lost(), Ok(false)]), (Some(false), 2));
        assert_eq!(looks(&[Ok(false), lost()]), (None, 2), "it may have come in the meantime");

        let pictured = Ok(Outcome::Pictured("a".into()));
        let lost = || Err("Spotify could not be reached.".into());
        assert_eq!(kept(Ok(()), Some(true), "a".into()), pictured);
        assert_eq!(kept(lost(), Some(true), "a".into()), pictured, "only the answer was lost");
        assert_eq!(kept(lost(), Some(false), "a".into()), Err("Spotify could not be reached.".into()));
        assert_eq!(kept(lost(), None, "a".into()), Err("Spotify could not be reached.".into()));
        assert_eq!(kept(Ok(()), None, "a".into()), Ok(Outcome::Unclear));
        assert!(kept(Ok(()), Some(false), "a".into()).unwrap_err().contains("still has the old one"));
    }

    #[test]
    fn finds_the_portraits_in_what_spotify_keeps_about_a_person() {
        let text = |field: u8, text: &str| [&[field * 8 + 2, text.len() as u8], text.as_bytes()].concat();
        let nested = |field: u8, inside: &[u8]| [&[field * 8 + 2, inside.len() as u8], inside].concat();
        let picture = |url: &str| nested(3, &[&[8, 64, 16, 64][..], &text(3, url)].concat());
        let answer = [
            nested(1, &text(1, "somebody")),
            picture("https://i.scdn.co/image/ab67"),
            nested(4, &[8, 1]),
            picture("https://i.scdn.co/image/ef01"),
        ];
        assert_eq!(read_portraits(&answer.concat()).unwrap(), ["ab67", "ef01"]);
        assert_eq!(read_portraits(&answer[0]).unwrap(), [""; 0], "nobody needs a picture");
        assert!(read_portraits(br#"{"name":"somebody"}"#).is_err());
    }

    #[test]
    fn only_a_clear_no_is_one() {
        let answer = |code: u16| Some(Err(HttpClientError::StatusCode(StatusCode::from_u16(code).unwrap()).into()));
        let settled = |answer| settled(answer, "while saving");
        assert_eq!(settled(Some(Ok(Bytes::new()))), Ok(Outcome::Done));
        for code in [400, 401, 403, 404, 411, 429] {
            let reason = settled(answer(code)).unwrap_err();
            assert!(reason.ends_with(&format!(" ({code} while saving).")), "{reason}");
        }
        for unclear in [None, answer(500), answer(502), answer(503), answer(504)] {
            assert_eq!(settled(unclear), Ok(Outcome::Unclear));
        }
        assert_eq!(&*refused(&HttpClientError::StatusCode(StatusCode::BAD_REQUEST).into(), ""), {
            "Spotify gave an answer that Rustle does not understand (400)."
        });
    }

    /// Asks servers on this PC, because the library decides what kind of trouble it was.
    #[test]
    fn a_lost_answer_is_unclear() {
        use std::io::Read;
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/a", server.local_addr().unwrap());
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let ask = || {
            let request = http::Request::post(&address).body(Bytes::new()).unwrap();
            runtime.block_on(async { HttpClient::new(None).request_body(request).await })
        };
        // It has heard the question when it hangs up.
        let hangs_up = std::thread::spawn(move || server.accept().unwrap().0.read(&mut [0; 4096]).unwrap());
        assert_eq!(settled(Some(ask()), ""), Ok(Outcome::Unclear));
        assert!(hangs_up.join().unwrap() > 0);
        assert_eq!(settled(Some(ask()), ""), Err("Spotify could not be reached.".into()), "nobody is there any more");
    }

    #[test]
    fn reads_what_is_saved() {
        let album = uri(Kind::Album, 'a');
        // An answer is built like the request that adds something, one field further up.
        let entry = |gone: bool| {
            let whole = collection("", LIKED, album, !gone, 300).unwrap();
            let at = whole.len() - (whole.len() - 2 - 12 - 2);
            whole[at..].to_vec()
        };
        let mut answer = Vec::new();
        for gone in [false, true] {
            let entry = entry(gone);
            answer.extend([10, entry.len() as u8]);
            answer.extend(entry);
        }
        answer.extend([18, 2, b'n', b'x', 26, 1, b'?', 32, 5]);
        assert_eq!(read_collection(&answer).unwrap(), (vec![(album, 300)], "nx".into()));
        assert!(read_collection(&answer[..20]).is_err());
        assert!(collection_page("me", LIKED, "").unwrap().ends_with(&[32, 172, 2]));
    }

    #[test]
    fn adds_and_renames_without_touching_anything_else() {
        let op = add(&[uri(Kind::Track, 'a'), uri(Kind::Track, 'b')]);
        assert!(op.add.add_last() && op.add.items.len() == 2 && op.rem.is_none());
        let op = rename("Rain on tin");
        let new = &op.update_list_attributes.new_attributes;
        assert_eq!(new.values.name(), "Rain on tin");
        assert!(!new.values.has_description() && new.no_value.is_empty());
        assert!(op.is_initialized(), "Spotify needs all required fields");
    }

    #[test]
    fn only_names_the_playlist_that_leaves_the_library() {
        let playlist = uri(Kind::Playlist, 'p');
        let gone = library_change(playlist, false, 5);
        let rem = &gone["rem"];
        assert_eq!((rem["items"].as_array().unwrap().len(), rem["itemsAsKey"].as_bool()), (1, Some(true)));
        assert_eq!(rem["items"][0]["uri"], playlist.to_string());
        let kept = library_change(playlist, true, 5);
        assert_eq!(kept["add"]["items"][0]["attributes"]["timestamp"], "5");
    }
}
