//! Changes to the listener's library. Each one is sent once and never repeated by
//! itself, because the first try may have worked even if its answer got lost.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use http::Method;
use librespot_core::error::ErrorKind;
use librespot_core::{Error, Session};
use librespot_protocol::playlist4_external::{
    Add, ChangeInfo, Delta, Item, ListAttributes, ListChanges, Mov, Op, Rem, SelectedListContent, op,
};
use protobuf::{CodedInputStream, CodedOutputStream, Message, MessageField};
use rustle_core::{Kind, Uri};
use serde_json::{Value, json};

use crate::reader::{Answer, encoded, explain, unreadable, within};
use crate::stats::{JSON, send};
use crate::{Change, Outcome, pictures};

const COLLECTION: &str = "application/vnd.collection-v2.spotify.proto";
const PROTOBUF: &str = "application/x-protobuf";
/// Guards against a list that never ends.
const MOST_PAGES: usize = 100;

pub async fn make(session: &Session, change: &Change) -> Answer<Outcome> {
    match change {
        Change::Like(song, like) => {
            let body = collection(&session.username(), *song, *like, now() / 1000).map_err(unreadable)?;
            post(session, "/collection/v2/write", COLLECTION, body).await?;
        }
        Change::Create { name, songs } => return create(session, name, songs).await,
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
        Change::Keep { playlist, keep } => keep_in_library(session, *playlist, *keep).await?,
    }
    Ok(Outcome::Done)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

fn refused(error: &Error) -> Arc<str> {
    match error.kind {
        _ if error.to_string().contains("409") => "It was changed somewhere else at the same time. Try again.".into(),
        ErrorKind::PermissionDenied => "Spotify does not let you change this.".into(),
        _ => explain(error),
    }
}

async fn post(session: &Session, path: &str, kind: &'static str, body: impl Into<Bytes>) -> Answer<Bytes> {
    let address = format!("{}{path}", within(session.spclient().base_url()).await?);
    post_to(session, &address, kind, body).await
}

async fn post_to(session: &Session, address: &str, kind: &'static str, body: impl Into<Bytes>) -> Answer<Bytes> {
    let sending = send(session, Method::POST, address, kind, body.into());
    match tokio::time::timeout(crate::reader::PATIENCE, sending).await {
        Ok(answer) => answer.map_err(|error| refused(&error)),
        Err(_) => Err("Spotify did not answer in time.".into()),
    }
}

/// Adds a song to the liked ones, or takes it out.
fn collection(user: &str, song: Uri, like: bool, seconds: i64) -> protobuf::Result<Vec<u8>> {
    let mut item = Vec::new();
    let mut writer = CodedOutputStream::vec(&mut item);
    writer.write_string(1, &song.to_string())?;
    if like {
        writer.write_int64(2, seconds)?;
    } else {
        writer.write_bool(3, true)?;
    }
    writer.flush()?;
    drop(writer);
    let mut request = Vec::new();
    let mut writer = CodedOutputStream::vec(&mut request);
    writer.write_string(1, user)?;
    writer.write_string(2, "collection")?;
    writer.write_bytes(3, &item)?;
    writer.flush()?;
    drop(writer);
    Ok(request)
}

async fn create(session: &Session, name: &str, songs: &[Uri]) -> Answer<Outcome> {
    let body = json!({ "ops": [{
        "kind": "UPDATE_LIST_ATTRIBUTES",
        "updateListAttributes": { "newAttributes": { "values": { "name": name } } },
    }]});
    let answer = post(session, "/playlist/v2/playlist", JSON, body.to_string()).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(unreadable)?;
    let uri = answer["uri"].as_str().and_then(|uri| uri.parse().ok()).filter(|uri: &Uri| uri.kind() == Kind::Playlist);
    let playlist = uri.ok_or_else(|| unreadable(()))?;
    keep_in_library(session, playlist, true).await?;
    if !songs.is_empty() {
        edit(session, playlist, None, add(songs)).await?;
    }
    Ok(Outcome::Created(playlist))
}

/// Shows a playlist in the library, or takes it out. Spotify's own apps delete playlists
/// in the same way.
async fn keep_in_library(session: &Session, playlist: Uri, keep: bool) -> Answer<()> {
    let path = format!("/playlist/v2/user/{}/rootlist/changes", encoded(&session.username()));
    post(session, &path, JSON, library_change(playlist, keep, now()).to_string()).await.map(|_| ())
}

fn library_change(playlist: Uri, keep: bool, time: i64) -> Value {
    let uri = playlist.to_string();
    let op = if keep {
        let item = json!({ "uri": uri, "attributes": { "timestamp": time.to_string() } });
        json!({ "kind": "ADD", "add": { "items": [item], "addFirst": true } })
    } else {
        json!({ "kind": "REM", "rem": { "items": [{ "uri": uri }], "itemsAsKey": true } })
    };
    json!({ "deltas": [{ "ops": [op], "info": { "source": { "client": "WEBPLAYER" } } }] })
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

/// Spotify wants the picture first, then to be told whose it is, and only then uses it.
async fn picture(session: &Session, playlist: Uri, file: PathBuf) -> Answer<Outcome> {
    const UPLOAD: &str = "https://image-upload.spotify.com/v4/playlist";
    let square = move || pictures::middle(&pictures::decode(&std::fs::read(file).ok()?)?);
    let square = tokio::task::spawn_blocking(square).await.ok().flatten();
    let square = square.ok_or("This file is not a picture that Rustle can read. JPEG and PNG always work.")?;
    let answer: Value =
        serde_json::from_slice(&post_to(session, UPLOAD, "image/jpeg", square).await?).map_err(unreadable)?;
    let token = answer["uploadToken"].as_str().ok_or_else(|| unreadable(()))?;
    let path = format!("/playlist/v2/playlist/{}/register-image", playlist.id());
    let answer = post(session, &path, JSON, json!({ "uploadToken": token }).to_string()).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(unreadable)?;
    let id = answer["picture"].as_str().and_then(base64).filter(|id| id.len() == 20).ok_or_else(|| unreadable(()))?;
    let name: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    edit(session, playlist, None, attributes(ListAttributes { picture: Some(id), ..Default::default() })).await?;
    Ok(Outcome::Pictured(format!("https://i.scdn.co/image/{name}").into()))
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

/// Everything the listener has liked or saved and when, newest first.
pub async fn collected(session: &Session) -> Answer<Vec<(Uri, i64)>> {
    let mut found = Vec::new();
    let mut token = String::new();
    for _ in 0..MOST_PAGES {
        let body = collection_page(&session.username(), &token).map_err(unreadable)?;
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

fn collection_page(user: &str, token: &str) -> protobuf::Result<Vec<u8>> {
    let mut request = Vec::new();
    let mut writer = CodedOutputStream::vec(&mut request);
    writer.write_string(1, user)?;
    writer.write_string(2, "collection")?;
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
    use super::*;

    fn uri(kind: Kind, letter: char) -> Uri {
        Uri::new(kind, &letter.to_string().repeat(22)).unwrap()
    }

    #[test]
    fn likes_and_unlikes() {
        let song = uri(Kind::Track, 'a');
        let read = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let like = collection("me", song, true, 300).unwrap();
        assert_eq!(&like[..4], [10, 2, b'm', b'e']);
        assert!(read(&like).contains("collection") && read(&like).contains(&song.to_string()));
        // Field 2 is the time 300, field 3 says that it is gone.
        assert!(like.ends_with(&[16, 172, 2]));
        assert!(collection("me", song, false, 300).unwrap().ends_with(&[24, 1]));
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
    fn reads_what_is_saved() {
        let album = uri(Kind::Album, 'a');
        // An answer is built like the request that adds something, one field further up.
        let entry = |gone: bool| {
            let whole = collection("", album, !gone, 300).unwrap();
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
        assert!(collection_page("me", "").unwrap().ends_with(&[32, 172, 2]));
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
        let rem = &gone["deltas"][0]["ops"][0]["rem"];
        assert_eq!((rem["items"].as_array().unwrap().len(), rem["itemsAsKey"].as_bool()), (1, Some(true)));
        assert_eq!(rem["items"][0]["uri"], playlist.to_string());
        let kept = library_change(playlist, true, 5);
        assert_eq!(kept["deltas"][0]["ops"][0]["add"]["items"][0]["attributes"]["timestamp"], "5");
    }
}
