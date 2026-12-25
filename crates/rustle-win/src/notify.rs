//! Native notifications, for example when the track changes in the background.

use std::fmt::Write;
use std::path::Path;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier};
use windows::core::{HSTRING, Result};

use crate::{EventSink, SystemEvent};

#[derive(Debug, Clone, Copy)]
pub struct Toast<'a> {
    pub title: &'a str,
    pub body: &'a str,
    /// A picture file on this computer.
    pub picture: Option<&'a Path>,
    /// A newer notification with the same tag replaces the older one.
    pub tag: &'a str,
}

pub struct Notifier(ToastNotifier);

impl Notifier {
    /// `app_id` must have been set up with [`crate::identity::register`].
    pub fn new(app_id: &str) -> Result<Self> {
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id)).map(Self)
    }

    /// Clicking the notification sends [`SystemEvent::ShowWindow`].
    pub fn show(&self, toast: &Toast<'_>, sink: EventSink) -> Result<()> {
        let notification = ToastNotification::CreateToastNotification(&document(toast)?)?;
        notification.SetTag(&HSTRING::from(toast.tag))?;
        notification.Activated(&TypedEventHandler::new(move |_, _| {
            sink(SystemEvent::ShowWindow);
            Ok(())
        }))?;
        self.0.Show(&notification)
    }
}

fn document(toast: &Toast<'_>) -> Result<XmlDocument> {
    let picture = toast.picture.map_or_else(String::new, |path| {
        format!(
            r#"<image placement="appLogoOverride" src="{}"/>"#,
            escape(&file_url(path))
        )
    });
    // Silent: a chime over the music would be the last thing anyone wants.
    let xml = format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text>{picture}</binding></visual><audio silent="true"/></toast>"#,
        escape(toast.title),
        escape(toast.body),
    );
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml))?;
    Ok(document)
}

/// Track titles are arbitrary text, so they must not be able to add markup.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(' '),
            // Not allowed in XML at all, not even escaped.
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file:///");
    for byte in path.to_string_lossy().replace('\\', "/").bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => {
                url.push(char::from(byte));
            }
            _ => {
                let _ = write!(url, "%{byte:02X}");
            }
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(toast: &Toast<'_>, index: u32) -> String {
        let nodes = document(toast)
            .unwrap()
            .GetElementsByTagName(&"text".into())
            .unwrap();
        nodes
            .Item(index)
            .unwrap()
            .InnerText()
            .unwrap()
            .to_string_lossy()
    }

    #[test]
    fn titles_cannot_inject_markup() {
        let title = r#"</text><audio src="x"/> & "Quotes" 'n' <b>"#;
        let toast = Toast {
            title,
            body: "音楽 🎵",
            picture: None,
            tag: "t",
        };
        assert_eq!(text_of(&toast, 0), title);
        assert_eq!(text_of(&toast, 1), "音楽 🎵");
    }

    #[test]
    fn characters_that_xml_forbids_are_dropped() {
        let toast = Toast {
            title: "a\u{0}b\u{1B}c\nd",
            body: "",
            picture: None,
            tag: "t",
        };
        assert_eq!(text_of(&toast, 0), "abc d");
    }

    #[test]
    fn picture_paths_become_valid_urls() {
        let path = Path::new(r"C:\Müsik & more\50% #1.png");
        assert_eq!(
            file_url(path),
            "file:///C:/M%C3%BCsik%20%26%20more/50%25%20%231.png"
        );
        let toast = Toast {
            title: "t",
            body: "b",
            picture: Some(path),
            tag: "t",
        };
        assert!(document(&toast).is_ok());
    }
}
