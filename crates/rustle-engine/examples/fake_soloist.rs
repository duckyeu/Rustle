//! Stands in for Soloist in the tests: same options, same files, same messages.
//! How it behaves is set by the device name.

use std::net::TcpListener;
use std::process::exit;

use serde_json::{Value, json};
use tungstenite::Message;

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let value = |name: &str| arguments.iter().position(|a| a == name).map(|at| arguments[at + 1].clone()).unwrap();
    let (behaviour, data) = (value("--device-name"), std::path::PathBuf::from(value("--data-dir")));
    let first_time = !data.join("ran-before").exists();
    std::fs::write(data.join("ran-before"), "").unwrap();
    match behaviour.as_str() {
        "expired" => exit(10),
        "crash-once" if first_time => exit(1),
        "bad-key" => println!("login failed: make sure the API key is valid"),
        _ => {}
    }
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(data.join("ws.port"), server.local_addr().unwrap().port().to_string()).unwrap();
    for (number, stream) in server.incoming().enumerate() {
        let mut socket = tungstenite::accept(stream.unwrap()).unwrap();
        let mut say = |message: Value| socket.send(Message::text(message.to_string())).unwrap();
        say(json!({ "type": "auth_state", "logged_in": behaviour != "bad-key", "is_active": true }));
        if behaviour == "drop-once" && number == 0 {
            continue;
        }
        // Like the real one, it comes up with a volume of its own.
        let own_volume = json!({ "type": "volume_changed", "volume": 40 });
        if behaviour == "loud" {
            socket.send(Message::text(own_volume.to_string())).unwrap();
        }
        while let Ok(message) = socket.read() {
            let Ok(command) = serde_json::from_str::<Value>(message.to_text().unwrap_or_default()) else { continue };
            if let Some(volume) = command["volume"].as_u64() {
                std::fs::write(data.join("volume"), volume.to_string()).unwrap();
            }
            if let Some(uri) = command["uri"].as_str() {
                let item = json!({ "uri": uri, "decorations": { "playback": { "duration_ms": 200_000 } } });
                let answer = json!({ "type": "track_changed", "item": item });
                socket.send(Message::text(answer.to_string())).unwrap();
                let playing = json!({ "type": "playback_changed", "status": "playing" });
                socket.send(Message::text(playing.to_string())).unwrap();
            }
        }
    }
}
