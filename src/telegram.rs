//! The Bot API calls pregonero needs, and the long-polling loop that receives updates.
//!
//! Long polling (`getUpdates`) instead of a webhook: no public HTTPS endpoint to run, the
//! bot works from any machine that can reach Telegram.

use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// Telegram allows about 20 messages per minute in one group or channel. One channel post
/// per second keeps a startup with many orders well clear of it; a 429 is still honoured.
/// Replies in private chats are not throttled, so the wizard stays responsive.
const CHANNEL_GAP: Duration = Duration::from_secs(1);
const MAX_RETRIES: u32 = 3;
/// Seconds Telegram holds a `getUpdates` call open when there is nothing new.
const POLL_TIMEOUT: u64 = 50;

/// A photo to send: new bytes, or one Telegram already has.
pub enum Photo<'a> {
    Upload(&'a [u8], &'a str),
    FileId(&'a str),
}

/// `(text, callback data)` rows of an inline keyboard.
pub type Keyboard = Vec<Vec<(String, String)>>;

/// How part of a text is shown.
pub enum Style {
    /// As code: tapping it copies it.
    Code,
    /// Opens the URL.
    Link(String),
}

/// `(offset, length, style)` of part of a text, in UTF-16 code units, which is how Telegram
/// counts.
pub type Entity = (usize, usize, Style);

fn entities(spans: &[Entity]) -> Value {
    spans
        .iter()
        .map(|(offset, length, style)| match style {
            Style::Code => json!({ "type": "code", "offset": offset, "length": length }),
            Style::Link(url) => {
                json!({ "type": "text_link", "offset": offset, "length": length, "url": url })
            }
        })
        .collect()
}

pub struct Telegram {
    http: reqwest::Client,
    base: String,
    last_channel_call: Option<Instant>,
}

#[derive(Deserialize)]
struct Reply {
    ok: bool,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    description: String,
    #[serde(default)]
    parameters: Option<ReplyParameters>,
}

#[derive(Deserialize)]
struct ReplyParameters {
    retry_after: Option<u64>,
}

/// The text, code spans and button of an order message, as `sendMessage` and
/// `editMessageText` take them.
fn order_body(text: &str, code: &[(usize, usize)], button: &str, url: &str) -> Value {
    let entities: Vec<Value> = code
        .iter()
        .map(|(offset, length)| json!({ "type": "code", "offset": offset, "length": length }))
        .collect();
    json!({
        "text": text,
        "entities": entities,
        "link_preview_options": { "is_disabled": true },
        "reply_markup": { "inline_keyboard": [[{ "text": button, "url": url }]] },
    })
}

// --- Update types: only the fields pregonero reads ------------------------------------

#[derive(Debug, Deserialize)]
pub struct Update {
    pub message: Option<Message>,
    pub callback_query: Option<CallbackQuery>,
    pub my_chat_member: Option<ChatMemberUpdated>,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub from: Option<User>,
    pub chat: Chat,
    pub text: Option<String>,
    pub forward_origin: Option<ForwardOrigin>,
}

#[derive(Debug, Deserialize)]
pub struct ForwardOrigin {
    /// Only set when the origin is a channel.
    pub chat: Option<Chat>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct User {
    pub id: i64,
    #[serde(default)]
    pub is_bot: bool,
    pub username: Option<String>,
    pub language_code: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Chat {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: Option<String>,
    pub username: Option<String>,
}

impl Chat {
    /// "@name" for a public chat, its title otherwise.
    pub fn label(&self) -> String {
        match (&self.username, &self.title) {
            (Some(u), _) => format!("@{u}"),
            (None, Some(t)) => t.clone(),
            (None, None) => self.id.to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CallbackQuery {
    pub id: String,
    pub from: User,
    pub message: Option<CallbackMessage>,
    pub data: Option<String>,
}

/// The message a button belongs to. Telegram may send it as "inaccessible" (too old), so
/// only the two fields always present are read.
#[derive(Debug, Deserialize)]
pub struct CallbackMessage {
    pub message_id: i64,
    pub chat: Chat,
}

#[derive(Debug, Deserialize)]
pub struct ChatMemberUpdated {
    pub chat: Chat,
    pub new_chat_member: ChatMember,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatMember {
    pub status: String,
    pub user: User,
    pub can_post_messages: Option<bool>,
    pub can_delete_messages: Option<bool>,
}

impl ChatMember {
    pub fn is_admin(&self) -> bool {
        self.status == "creator" || self.status == "administrator"
    }
}

impl Telegram {
    pub fn new(token: &str) -> Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()?,
            base: format!("https://api.telegram.org/bot{token}"),
            last_channel_call: None,
        })
    }

    // --- channel posts ------------------------------------------------------------------

    /// Posts an order and returns the message id, needed to delete it later. `code` are the
    /// `(offset, length)` spans, in UTF-16 code units, shown as code.
    pub async fn post(
        &mut self,
        chat_id: &str,
        text: &str,
        code: &[(usize, usize)],
        button: &str,
        url: &str,
    ) -> Result<i64> {
        self.throttle().await;
        let mut body = order_body(text, code, button, url);
        body["chat_id"] = json!(chat_id);
        let result: Value = self.call("sendMessage", &body).await?;
        result["message_id"]
            .as_i64()
            .ok_or_else(|| anyhow!("sendMessage without message_id"))
    }

    /// Rewrites an order already posted, in place: it keeps its spot in the channel and
    /// notifies nobody.
    pub async fn edit_post(
        &mut self,
        chat_id: &str,
        message_id: i64,
        text: &str,
        code: &[(usize, usize)],
        button: &str,
        url: &str,
    ) -> Result<()> {
        self.throttle().await;
        let mut body = order_body(text, code, button, url);
        body["chat_id"] = json!(chat_id);
        body["message_id"] = json!(message_id);
        let reply = self.raw("editMessageText", &body).await?;
        // Editing to the same content is refused; nothing to do then.
        if !reply.ok && !reply.description.contains("message is not modified") {
            bail!("editMessageText: {}", reply.description);
        }
        Ok(())
    }

    /// `Ok` when the message can be considered gone, `Err` when it is worth trying again.
    ///
    /// A refusal from Telegram (message already deleted, too old, missing rights) counts as
    /// gone: retrying it every few minutes would not fix it and the row would stay stuck.
    /// Only a failure to reach Telegram keeps the row for the next round.
    pub async fn delete(&mut self, chat_id: &str, message_id: i64) -> Result<()> {
        self.throttle().await;
        let body = json!({ "chat_id": chat_id, "message_id": message_id });
        let reply = self.raw("deleteMessage", &body).await?;
        if !reply.ok {
            tracing::warn!(
                "Telegram did not delete {message_id} in {chat_id}, dropping it anyway: {}",
                reply.description
            );
        }
        Ok(())
    }

    async fn throttle(&mut self) {
        if let Some(last) = self.last_channel_call {
            tokio::time::sleep(CHANNEL_GAP.saturating_sub(last.elapsed())).await;
        }
        self.last_channel_call = Some(Instant::now());
    }

    // --- conversation -------------------------------------------------------------------

    pub async fn send_text(
        &self,
        chat_id: i64,
        text: &str,
        spans: &[Entity],
        keyboard: Option<&Keyboard>,
    ) -> Result<i64> {
        let mut body = json!({
            "chat_id": chat_id,
            "text": text,
            "entities": entities(spans),
            "link_preview_options": { "is_disabled": true },
        });
        if let Some(k) = keyboard {
            body["reply_markup"] = inline_keyboard(k);
        }
        let result: Value = self.call("sendMessage", &body).await?;
        result["message_id"]
            .as_i64()
            .ok_or_else(|| anyhow!("sendMessage without message_id"))
    }

    /// Sends a photo, uploading `bytes` or reusing a `file_id` Telegram gave for an earlier
    /// upload. Returns the `file_id` to reuse next time.
    pub async fn send_photo(&self, chat_id: i64, photo: Photo<'_>) -> Result<String> {
        let url = format!("{}/sendPhoto", self.base);
        let request = match photo {
            Photo::Upload(bytes, name) => {
                let part = reqwest::multipart::Part::bytes(bytes.to_vec())
                    .file_name(name.to_string())
                    .mime_str("image/jpeg")?;
                let form = reqwest::multipart::Form::new()
                    .text("chat_id", chat_id.to_string())
                    .part("photo", part);
                self.http.post(&url).multipart(form)
            }
            Photo::FileId(id) => self
                .http
                .post(&url)
                .json(&json!({ "chat_id": chat_id, "photo": id })),
        };
        // Errors here never include the URL: it carries the token.
        let reply: Reply = request
            .send()
            .await
            .map_err(|e| anyhow!("sendPhoto: cannot reach Telegram: {}", e.without_url()))?
            .json()
            .await
            .map_err(|e| anyhow!("sendPhoto: unreadable reply: {}", e.without_url()))?;
        if !reply.ok {
            bail!("sendPhoto: {}", reply.description);
        }
        // Telegram returns the photo in several sizes; any of their ids resends the original.
        reply.result["photo"]
            .as_array()
            .and_then(|sizes| sizes.last())
            .and_then(|p| p["file_id"].as_str())
            .map(String::from)
            .ok_or_else(|| anyhow!("sendPhoto without file_id"))
    }

    /// Replaces the text and buttons of a message the bot sent.
    pub async fn edit_text(
        &self,
        chat_id: i64,
        message_id: i64,
        text: &str,
        spans: &[Entity],
        keyboard: Option<&Keyboard>,
    ) -> Result<()> {
        let mut body = json!({
            "chat_id": chat_id,
            "message_id": message_id,
            "text": text,
            "entities": entities(spans),
            "link_preview_options": { "is_disabled": true },
        });
        if let Some(k) = keyboard {
            body["reply_markup"] = inline_keyboard(k);
        }
        let reply = self.raw("editMessageText", &body).await?;
        // Editing to the same content is refused; nothing to do then.
        if !reply.ok && !reply.description.contains("message is not modified") {
            bail!("editMessageText: {}", reply.description);
        }
        Ok(())
    }

    /// Stops the button's loading spinner.
    pub async fn answer_callback(&self, callback_id: &str) -> Result<()> {
        let _: Value = self
            .call(
                "answerCallbackQuery",
                &json!({ "callback_query_id": callback_id }),
            )
            .await?;
        Ok(())
    }

    pub async fn set_commands(
        &self,
        commands: &[(&str, &str)],
        language_code: Option<&str>,
    ) -> Result<()> {
        let commands: Vec<Value> = commands
            .iter()
            .map(|(c, d)| json!({ "command": c, "description": d }))
            .collect();
        let mut body = json!({ "commands": commands });
        if let Some(code) = language_code {
            body["language_code"] = json!(code);
        }
        let _: Value = self.call("setMyCommands", &body).await?;
        Ok(())
    }

    // --- lookups ------------------------------------------------------------------------

    pub async fn get_me(&self) -> Result<User> {
        self.call("getMe", &json!({})).await
    }

    /// `Err` carries Telegram's description ("chat not found"…).
    pub async fn get_chat(&self, chat: &str) -> Result<Chat> {
        self.call("getChat", &json!({ "chat_id": chat })).await
    }

    pub async fn get_chat_member(&self, chat: &str, user_id: i64) -> Result<ChatMember> {
        self.call(
            "getChatMember",
            &json!({ "chat_id": chat, "user_id": user_id }),
        )
        .await
    }

    // --- plumbing -----------------------------------------------------------------------

    async fn call<T: DeserializeOwned>(&self, method: &str, body: &Value) -> Result<T> {
        let reply = self.raw(method, body).await?;
        if !reply.ok {
            bail!("{method}: {}", reply.description);
        }
        serde_json::from_value(reply.result).map_err(|e| anyhow!("{method}: unexpected reply: {e}"))
    }

    async fn raw(&self, method: &str, body: &Value) -> Result<Reply> {
        let url = format!("{}/{method}", self.base);
        let mut attempt = 0;
        loop {
            // Errors here never include the URL: it carries the token.
            let response = self
                .http
                .post(&url)
                .json(body)
                .send()
                .await
                .map_err(|e| anyhow!("{method}: cannot reach Telegram: {}", e.without_url()))?;
            let reply: Reply = response
                .json()
                .await
                .map_err(|e| anyhow!("{method}: unreadable reply: {}", e.without_url()))?;

            match reply.parameters.as_ref().and_then(|p| p.retry_after) {
                Some(secs) if !reply.ok && attempt < MAX_RETRIES => {
                    attempt += 1;
                    tracing::warn!("{method}: rate limited, waiting {secs}s");
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                }
                _ => return Ok(reply),
            }
        }
    }
}

fn inline_keyboard(rows: &Keyboard) -> Value {
    let rows: Vec<Vec<Value>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|(text, data)| json!({ "text": text, "callback_data": data }))
                .collect()
        })
        .collect();
    json!({ "inline_keyboard": rows })
}

/// Receives updates forever and hands them over through `tx`. Runs in its own task with
/// its own HTTP client, so a long poll never holds up posting.
pub async fn poll_updates(token: String, tx: mpsc::Sender<Update>) {
    let http = match reqwest::Client::builder()
        .timeout(Duration::from_secs(POLL_TIMEOUT + 15))
        .build()
    {
        Ok(h) => h,
        Err(e) => {
            tracing::error!("cannot build the HTTP client for updates: {e}");
            return;
        }
    };
    let url = format!("https://api.telegram.org/bot{token}/getUpdates");
    let mut offset: i64 = 0;

    loop {
        let body = json!({
            "offset": offset,
            "timeout": POLL_TIMEOUT,
            // my_chat_member is not sent unless asked for: it is how the bot learns it was
            // removed from a channel or lost its rights there.
            "allowed_updates": ["message", "callback_query", "my_chat_member"],
        });
        let reply = async {
            let r = http.post(&url).json(&body).send().await?;
            r.json::<Reply>().await
        }
        .await;

        let raw: Vec<Value> = match reply {
            Ok(r) if r.ok => serde_json::from_value(r.result).unwrap_or_default(),
            Ok(r) => {
                tracing::warn!("getUpdates: {}", r.description);
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
            Err(e) => {
                tracing::warn!("getUpdates: {}", e.without_url());
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };

        // One by one: an update pregonero cannot read must be skipped, not stall the
        // queue by keeping the offset where it was.
        for value in raw {
            if let Some(id) = value["update_id"].as_i64() {
                offset = offset.max(id + 1);
            }
            match serde_json::from_value::<Update>(value) {
                Ok(update) => {
                    if tx.send(update).await.is_err() {
                        return;
                    }
                }
                Err(e) => tracing::warn!("skipping an update I cannot read: {e}"),
            }
        }
    }
}
