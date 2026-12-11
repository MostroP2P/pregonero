//! The private conversation with the bot: menu, the five-step wizard that links a channel
//! to a Mostro node, the list of one's channels and their settings, the directory of
//! communities, and the bot's own rights in each channel.
//!
//! Who may do what is always checked against Telegram at the moment of acting, never
//! remembered: being an administrator of the channel *now* is what allows linking or
//! removing it (lnp2pBot's `isGroupAdmin`). The ids that come back in button data are only
//! hints; every action looks the community up again and checks again.
//!
//! Unlike lnp2pBot, the bot's own rights are checked too: a channel where it cannot post
//! and delete is never linked, and one where it loses them is paused until they return.

use nostr_sdk::prelude::*;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

use crate::app::{App, FETCH_TIMEOUT, display_name, retire, short_npub, usernames};
use crate::i18n::{Lang, Ui, fill};
use crate::nostr::discover_node;
use crate::store::{Community, Links, NewCommunity, Node, Side};
use crate::telegram::{
    CallbackQuery, Chat, ChatMember, ChatMemberUpdated, Entity, Keyboard, Message, Photo, Style,
    Update, User,
};

/// Shown the first time someone starts the bot. In the binary, so it does not depend on
/// where the program runs from.
const LOGO: &[u8] = include_bytes!("../logo/pregonero-start.jpg");

/// The version running, from Cargo.toml, so it never has to be updated by hand.
const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The GitHub release of the version running.
fn release_url() -> String {
    format!("{REPOSITORY}/releases/tag/v{VERSION}")
}

/// Channels per page of the directory. Each takes four lines on a phone; five keeps a
/// page readable without much scrolling, and far under Telegram's 4096 characters.
const DIRECTORY_PAGE: usize = 5;

/// Where a node's npub opens, to inspect the events it publishes.
const INSPECT: &str = "https://nostrinspect.com/";
/// Relays handed to the inspector. It needs at least one; a few keep the link short.
const INSPECT_RELAYS: usize = 3;

/// A text built piece by piece, with some pieces shown as code or as links.
struct Rich {
    text: String,
    spans: Vec<Entity>,
}

impl Rich {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            spans: Vec::new(),
        }
    }

    fn push(&mut self, piece: &str) {
        self.text.push_str(piece);
    }

    fn push_styled(&mut self, piece: &str, style: Style) {
        let offset = self.text.encode_utf16().count();
        self.spans
            .push((offset, piece.encode_utf16().count(), style));
        self.text.push_str(piece);
    }

    /// A node's full npub, which a tap copies, and under it a link to inspect it on
    /// `relays`.
    fn push_node(&mut self, hex: &str, relays: &[String], t: &Ui) {
        let npub = PublicKey::from_hex(hex)
            .ok()
            .and_then(|pk| pk.to_bech32().ok())
            .unwrap_or_else(|| hex.to_string());
        self.push_styled(&npub, Style::Code);
        self.push("\n");
        self.push_styled(t.inspect, Style::Link(inspect_url(&npub, relays)));
    }
}

/// The inspector, asking `relays` for what `npub` publishes. Each relay is encoded on its
/// own and the commas between them are left as they are, as the inspector writes them.
fn inspect_url(npub: &str, relays: &[String]) -> String {
    let relays: Vec<String> = relays
        .iter()
        .take(INSPECT_RELAYS)
        .map(|r| utf8_percent_encode(r, NON_ALPHANUMERIC).to_string())
        .collect();
    format!("{INSPECT}?relays={}&authors={npub}", relays.join(","))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Prepare,
    Channel,
    Node,
    Side,
    PostLang,
    Confirm,
}

/// A wizard in progress.
#[derive(Debug, Clone)]
pub struct Draft {
    pub step: Step,
    /// (numeric id, label)
    pub chat: Option<(String, String)>,
    /// (hex pubkey, display name)
    pub node: Option<(String, String)>,
    pub side: Option<Side>,
    pub post_lang: Option<Lang>,
}

impl Draft {
    fn new() -> Self {
        Self {
            step: Step::Prepare,
            chat: None,
            node: None,
            side: None,
            post_lang: None,
        }
    }
}

/// Why a channel cannot be linked (or managed), as text for the user.
type Refusal = String;

/// Where to show the next screen: by editing the message whose button was pressed, or in
/// a new message after the user typed something.
#[derive(Clone, Copy)]
enum Screen {
    Edit(i64),
    New,
}

impl App {
    pub async fn on_update(&mut self, update: Update) {
        if let Some(change) = update.my_chat_member {
            self.on_bot_rights(change).await;
        } else if let Some(query) = update.callback_query {
            self.on_button(query).await;
        } else if let Some(message) = update.message
            && message.chat.kind == "private"
            && message.from.as_ref().is_some_and(|u| !u.is_bot)
        {
            self.on_message(message).await;
        }
    }

    fn lang_of(&self, user: &User) -> Lang {
        self.store
            .user_lang(user.id)
            .ok()
            .flatten()
            .unwrap_or_else(|| Lang::guess(user.language_code.as_deref()))
    }

    /// The logo, uploaded once and then resent by the `file_id` Telegram returned.
    async fn send_logo(&self, user: i64) {
        const KEY: &str = "logo_file_id";
        if let Ok(Some(id)) = self.store.meta(KEY)
            && self.tg.send_photo(user, Photo::FileId(&id)).await.is_ok()
        {
            return;
        }
        match self
            .tg
            .send_photo(user, Photo::Upload(LOGO, "pregonero.jpg"))
            .await
        {
            Ok(id) => {
                let _ = self.store.set_meta(KEY, &id);
            }
            Err(e) => tracing::warn!("logo: {e:#}"),
        }
    }

    fn bot_name(&self) -> String {
        self.bot.username.clone().unwrap_or_default()
    }

    async fn show(&self, user: i64, screen: Screen, text: &str, keyboard: Option<&Keyboard>) {
        self.show_rich(user, screen, &Rich::new(text), keyboard)
            .await;
    }

    async fn show_rich(&self, user: i64, screen: Screen, text: &Rich, keyboard: Option<&Keyboard>) {
        let (text, spans) = (&text.text, &text.spans);
        let sent = match screen {
            Screen::Edit(message_id) => {
                self.tg
                    .edit_text(user, message_id, text, spans, keyboard)
                    .await
            }
            Screen::New => self
                .tg
                .send_text(user, text, spans, keyboard)
                .await
                .map(|_| ()),
        };
        if let Err(e) = sent {
            tracing::warn!("reply to {user}: {e:#}");
        }
    }

    // --- entry points -------------------------------------------------------------------

    async fn on_message(&mut self, message: Message) {
        let Some(user) = message.from.clone() else {
            return;
        };
        let lang = self.lang_of(&user);
        let text = message.text.as_deref().unwrap_or("").trim();

        if let Some(command) = command(text) {
            match command {
                "start" => {
                    if self.store.user_lang(user.id).ok().flatten().is_none() {
                        // First time: Pregonero introduces himself.
                        self.send_logo(user.id).await;
                        self.show(
                            user.id,
                            Screen::New,
                            lang.ui().choose_lang,
                            Some(&lang_keyboard(None)),
                        )
                        .await;
                    } else {
                        self.menu(user.id, lang, Screen::New).await;
                    }
                }
                "nueva" | "new" | "nova" => self.start_wizard(user.id, lang, Screen::New).await,
                "mis" | "mine" | "meus" => self.list(user.id, lang, Screen::New).await,
                "ajustes" | "settings" => self.pick_channel(user.id, lang, Screen::New).await,
                "comunidades" | "communities" => {
                    self.directory(user.id, lang, 0, Screen::New).await
                }
                "ayuda" | "help" | "ajuda" => self.help(user.id, lang, Screen::New).await,
                "version" | "versao" => self.version(user.id, lang, Screen::New).await,
                "idioma" | "language" => {
                    self.show(
                        user.id,
                        Screen::New,
                        lang.ui().choose_lang,
                        Some(&lang_keyboard(Some(lang.ui()))),
                    )
                    .await
                }
                "cancelar" | "cancel" => self.cancel(user.id, lang, Screen::New).await,
                _ => self.menu(user.id, lang, Screen::New).await,
            }
            return;
        }

        match self.drafts.get(&user.id).map(|d| d.step) {
            Some(Step::Channel) => self.on_channel(&user, lang, &message).await,
            Some(Step::Node) => self.on_node_text(&user, lang, text).await,
            Some(_) => {
                self.show(user.id, Screen::New, lang.ui().err_use_buttons, None)
                    .await
            }
            None => self.menu(user.id, lang, Screen::New).await,
        }
    }

    async fn on_button(&mut self, query: CallbackQuery) {
        let _ = self.tg.answer_callback(&query.id).await;
        let Some(message) = &query.message else {
            return;
        };
        if message.chat.kind != "private" {
            return;
        }
        let user = query.from.clone();
        let screen = Screen::Edit(message.message_id);
        let data = query.data.as_deref().unwrap_or("");

        if let Some(code) = data.strip_prefix("lang:") {
            if let Some(lang) = Lang::from_code(code) {
                let _ = self.store.set_user_lang(user.id, lang);
                let text = format!("{}\n\n{}", lang.ui().lang_set, lang.ui().welcome);
                self.show(user.id, screen, &text, Some(&menu_keyboard(lang.ui())))
                    .await;
            }
            return;
        }

        let lang = self.lang_of(&user);
        match data {
            "menu:main" => self.menu(user.id, lang, screen).await,
            "menu:new" => self.start_wizard(user.id, lang, screen).await,
            "menu:list" => self.list(user.id, lang, screen).await,
            "menu:settings" => self.pick_channel(user.id, lang, screen).await,
            "menu:directory" => self.directory(user.id, lang, 0, screen).await,
            "menu:help" => self.help(user.id, lang, screen).await,
            "menu:version" => self.version(user.id, lang, screen).await,
            "menu:lang" => {
                self.show(
                    user.id,
                    screen,
                    lang.ui().choose_lang,
                    Some(&lang_keyboard(Some(lang.ui()))),
                )
                .await
            }
            "w:cancel" => self.cancel(user.id, lang, screen).await,
            "w:go" => self.on_go(user.id, lang, screen).await,
            "w:back" => self.back(user.id, lang, screen).await,
            "w:ok" => self.finish(&user, lang, screen).await,
            _ => {
                if let Some(prefix) = data.strip_prefix("w:n:") {
                    self.on_node_pick(&user, lang, prefix, screen).await;
                } else if let Some(side) = data.strip_prefix("w:side:").and_then(Side::from_code) {
                    self.on_side(user.id, lang, side, screen).await;
                } else if let Some(post_lang) = data.strip_prefix("w:pl:").and_then(Lang::from_code)
                {
                    self.on_post_lang(user.id, lang, post_lang, screen).await;
                } else if let Some(id) = data.strip_prefix("c:set:").and_then(|s| s.parse().ok()) {
                    self.settings(&user, lang, id, screen).await;
                } else if let Some(id) = data.strip_prefix("c:sl:").and_then(|s| s.parse().ok()) {
                    self.links_settings(&user, lang, id, None, screen).await;
                } else if let Some(id) = data.strip_prefix("c:sd:").and_then(|s| s.parse().ok()) {
                    self.directory_settings(&user, lang, id, screen).await;
                } else if let Some(id) = data.strip_prefix("c:sg:").and_then(|s| s.parse().ok()) {
                    self.lang_settings(&user, lang, id, None, screen).await;
                } else if let Some((id, post_lang)) = data
                    .strip_prefix("c:lang:")
                    .and_then(|s| s.split_once(':'))
                    .and_then(|(id, l)| Some((id.parse().ok()?, Lang::from_code(l)?)))
                {
                    self.set_channel_lang(&user, lang, id, post_lang, screen)
                        .await;
                } else if let Some((id, links)) = data
                    .strip_prefix("c:links:")
                    .and_then(|s| s.split_once(':'))
                    .and_then(|(id, l)| Some((id.parse().ok()?, Links::from_code(l)?)))
                {
                    self.set_links(&user, lang, id, links, screen).await;
                } else if let Some((id, public)) = data
                    .strip_prefix("c:pub:")
                    .and_then(|s| s.split_once(':'))
                    .and_then(|(id, p)| Some((id.parse().ok()?, p == "1")))
                {
                    self.set_public(&user, lang, id, public, screen).await;
                } else if let Some(page) = data.strip_prefix("d:p:").and_then(|s| s.parse().ok()) {
                    self.directory(user.id, lang, page, screen).await;
                } else if let Some(id) = data.strip_prefix("c:rm:").and_then(|s| s.parse().ok()) {
                    self.ask_remove(&user, lang, id, screen).await;
                } else if let Some(id) = data.strip_prefix("c:rmok:").and_then(|s| s.parse().ok()) {
                    self.remove(&user, lang, id, screen).await;
                }
            }
        }
    }

    // --- menu, help, list ---------------------------------------------------------------

    async fn menu(&self, user: i64, lang: Lang, screen: Screen) {
        self.show(
            user,
            screen,
            lang.ui().welcome,
            Some(&menu_keyboard(lang.ui())),
        )
        .await;
    }

    async fn help(&self, user: i64, lang: Lang, screen: Screen) {
        let text = fill(lang.ui().help, &[("bot", &self.bot_name())]);
        self.show(user, screen, &text, Some(&back_keyboard(lang.ui())))
            .await;
    }

    /// The version running, with links to its release notes and to the code.
    async fn version(&self, user: i64, lang: Lang, screen: Screen) {
        let t = lang.ui();
        let mut text = Rich::new(&fill(t.version, &[("version", VERSION)]));
        text.push("\n\n");
        text.push_styled(t.version_notes, Style::Link(release_url()));
        text.push("\n");
        text.push_styled(t.version_source, Style::Link(REPOSITORY.to_string()));
        self.show_rich(user, screen, &text, Some(&back_keyboard(t)))
            .await;
    }

    async fn cancel(&mut self, user: i64, lang: Lang, screen: Screen) {
        let text = if self.drafts.remove(&user).is_some() {
            lang.ui().cancelled
        } else {
            lang.ui().nothing_to_cancel
        };
        self.show(user, screen, text, Some(&menu_keyboard(lang.ui())))
            .await;
    }

    async fn list(&self, user: i64, lang: Lang, screen: Screen) {
        let t = lang.ui();
        let communities = self.store.communities_created_by(user).unwrap_or_default();
        if communities.is_empty() {
            self.show(user, screen, t.list_empty, Some(&menu_keyboard(t)))
                .await;
            return;
        }

        let mut text = format!("{}\n", t.list_header);
        let mut keyboard: Keyboard = Vec::new();
        for c in &communities {
            let node = self.store.node(&c.node).ok().flatten();
            let node = node
                .map(|n| display_name(&n, None))
                .unwrap_or_else(|| short_npub(&c.node));
            text.push_str(&format!(
                "\n• {} — {} — {}",
                c.title,
                node,
                side_name(t, c.side)
            ));
            if !c.active {
                text.push_str(&format!(" ({})", t.paused));
            }
            keyboard.push(vec![(
                fill(t.btn_remove, &[("channel", &c.title)]),
                format!("c:rm:{}", c.id),
            )]);
        }
        keyboard.push(vec![(t.btn_new.to_string(), "menu:new".into())]);
        keyboard.extend(back_keyboard(t));
        self.show(user, screen, &text, Some(&keyboard)).await;
    }

    // --- the wizard ---------------------------------------------------------------------

    async fn start_wizard(&mut self, user: i64, lang: Lang, screen: Screen) {
        self.drafts.insert(user, Draft::new());
        self.show_step(user, lang, screen).await;
    }

    /// Shows the step the user's wizard is on. Every step but the first has "Back" and
    /// "Cancel"; going back keeps what was already answered.
    async fn show_step(&self, user: i64, lang: Lang, screen: Screen) {
        let t = lang.ui();
        let Some(draft) = self.drafts.get(&user) else {
            return self.menu(user, lang, screen).await;
        };
        let channel = draft.chat.as_ref().map(|c| c.1.as_str()).unwrap_or("");
        let node = draft.node.as_ref().map(|n| n.1.as_str()).unwrap_or("");
        let button = |text: &str, data: &str| (text.to_string(), data.to_string());
        let nav = vec![
            button(t.btn_back, "w:back"),
            button(t.btn_cancel, "w:cancel"),
        ];

        let (text, mut keyboard): (String, Keyboard) = match draft.step {
            Step::Prepare => (
                fill(t.step_prepare, &[("bot", &self.bot_name())]),
                vec![vec![button(t.btn_continue, "w:go")], nav.clone()],
            ),
            Step::Channel => (t.step_channel.to_string(), vec![nav.clone()]),
            Step::Node => {
                let known = self.store.linked_nodes().unwrap_or_default();
                let mut text = t.step_node.to_string();
                let mut keyboard: Keyboard = Vec::new();
                if !known.is_empty() {
                    text.push_str(&format!("\n\n{}", t.known_nodes));
                    for n in known.iter().take(8) {
                        // Callback data is limited to 64 bytes: the first 16 hex characters
                        // are enough to tell known nodes apart, and the pick is checked
                        // against them.
                        keyboard.push(vec![(
                            display_name(n, None),
                            format!("w:n:{}", &n.pubkey[..16]),
                        )]);
                    }
                }
                keyboard.push(nav.clone());
                (text, keyboard)
            }
            Step::Side => (
                format!(
                    "{}\n\n{}",
                    fill(t.node_chosen, &[("node", node)]),
                    fill(t.step_side, &[("channel", channel)])
                ),
                vec![
                    vec![button(t.btn_side_all, "w:side:all")],
                    vec![
                        button(t.btn_side_sell, "w:side:sell"),
                        button(t.btn_side_buy, "w:side:buy"),
                    ],
                    nav.clone(),
                ],
            ),
            Step::PostLang => (
                t.step_post_lang.to_string(),
                vec![
                    Lang::ALL
                        .iter()
                        .map(|l| button(l.name(), &format!("w:pl:{}", l.code())))
                        .collect(),
                    nav.clone(),
                ],
            ),
            Step::Confirm => (
                fill(
                    t.summary,
                    &[
                        ("channel", channel),
                        ("node", node),
                        ("side", side_name(t, draft.side.unwrap_or(Side::All))),
                        ("lang", draft.post_lang.unwrap_or(Lang::Es).name()),
                    ],
                ),
                vec![vec![button(t.btn_confirm, "w:ok")], nav.clone()],
            ),
        };
        if draft.step == Step::Prepare {
            // Nothing to go back to but the menu, which is what "Cancel" does.
            keyboard.last_mut().map(|row| row.remove(0));
        }
        self.show(user, screen, &text, Some(&keyboard)).await;
    }

    /// One step back, keeping the answers.
    async fn back(&mut self, user: i64, lang: Lang, screen: Screen) {
        let Some(draft) = self.drafts.get_mut(&user) else {
            return self.menu(user, lang, screen).await;
        };
        draft.step = match draft.step {
            Step::Prepare => {
                self.drafts.remove(&user);
                return self.menu(user, lang, screen).await;
            }
            Step::Channel => Step::Prepare,
            Step::Node => Step::Channel,
            Step::Side => Step::Node,
            Step::PostLang => Step::Side,
            Step::Confirm => Step::PostLang,
        };
        self.show_step(user, lang, screen).await;
    }

    /// Moves the wizard on, but only from the step the button belongs to: an old message's
    /// button must not skip steps.
    fn advance(&mut self, user: i64, from: Step, to: Step) -> Option<&mut Draft> {
        let draft = self.drafts.get_mut(&user).filter(|d| d.step == from)?;
        draft.step = to;
        Some(draft)
    }

    /// Step 1 done.
    async fn on_go(&mut self, user: i64, lang: Lang, screen: Screen) {
        if self.advance(user, Step::Prepare, Step::Channel).is_some() {
            self.show_step(user, lang, screen).await;
        }
    }

    /// Step 2: the channel, forwarded, as `@name` or as a `t.me/` link.
    async fn on_channel(&mut self, user: &User, lang: Lang, message: &Message) {
        let t = lang.ui();
        let nav = nav_keyboard(t);
        let chat = match self.resolve_channel(message).await {
            Ok(chat) => chat,
            Err(refusal) => {
                self.show(user.id, Screen::New, &refusal_for(t, refusal), Some(&nav))
                    .await;
                return;
            }
        };
        if let Err(refusal) = self.check_link(&chat, user.id, t).await {
            self.show(user.id, Screen::New, &refusal, Some(&nav)).await;
            return;
        }
        if let Some(draft) = self.advance(user.id, Step::Channel, Step::Node) {
            draft.chat = Some((chat.id.to_string(), chat.label()));
            self.show_step(user.id, lang, Screen::New).await;
        }
    }

    /// Step 3, typed: an npub (or hex) looked up on Nostr.
    async fn on_node_text(&mut self, user: &User, lang: Lang, text: &str) {
        let t = lang.ui();
        let nav = nav_keyboard(t);
        let Ok(pk) = PublicKey::parse(text.trim()) else {
            self.show(user.id, Screen::New, t.err_bad_npub, Some(&nav))
                .await;
            return;
        };

        self.show(user.id, Screen::New, t.searching_node, None)
            .await;
        let Some(info) = discover_node(&self.client, &pk, &self.bootstrap(), FETCH_TIMEOUT).await
        else {
            self.show(user.id, Screen::New, t.err_node_not_found, Some(&nav))
                .await;
            return;
        };

        let node = Node {
            pubkey: pk.to_hex(),
            name: info.name,
            relays: info.relays,
            refreshed_at: Timestamp::now().as_secs() as i64,
        };
        if let Err(e) = self.store.upsert_node(&node) {
            tracing::error!("store: {e:#}");
            self.show(user.id, Screen::New, t.err_generic, None).await;
            return;
        }
        self.node_chosen(user.id, lang, &node, Screen::New).await;
    }

    /// Step 3, picked from the known nodes.
    async fn on_node_pick(&mut self, user: &User, lang: Lang, prefix: &str, screen: Screen) {
        let known = self.store.linked_nodes().unwrap_or_default();
        if let Some(node) = known.into_iter().find(|n| n.pubkey.starts_with(prefix)) {
            self.node_chosen(user.id, lang, &node, screen).await;
        }
    }

    async fn node_chosen(&mut self, user: i64, lang: Lang, node: &Node, screen: Screen) {
        let name = display_name(node, None);
        if let Some(draft) = self.advance(user, Step::Node, Step::Side) {
            draft.node = Some((node.pubkey.clone(), name));
            self.show_step(user, lang, screen).await;
        }
    }

    /// Step 4: which orders.
    async fn on_side(&mut self, user: i64, lang: Lang, side: Side, screen: Screen) {
        if let Some(draft) = self.advance(user, Step::Side, Step::PostLang) {
            draft.side = Some(side);
            self.show_step(user, lang, screen).await;
        }
    }

    /// Step 5: the language of the channel messages, then the summary.
    async fn on_post_lang(&mut self, user: i64, lang: Lang, post_lang: Lang, screen: Screen) {
        if let Some(draft) = self.advance(user, Step::PostLang, Step::Confirm) {
            draft.post_lang = Some(post_lang);
            self.show_step(user, lang, screen).await;
        }
    }

    /// Confirm: everything is checked once more, since minutes may have passed.
    async fn finish(&mut self, user: &User, lang: Lang, screen: Screen) {
        let t = lang.ui();
        let Some(draft) = self
            .drafts
            .get(&user.id)
            .filter(|d| d.step == Step::Confirm)
            .cloned()
        else {
            return;
        };
        let (Some((chat_id, label)), Some((node, _)), Some(side), Some(post_lang)) =
            (draft.chat, draft.node, draft.side, draft.post_lang)
        else {
            return;
        };

        let chat = match self.tg.get_chat(&chat_id).await {
            Ok(chat) => chat,
            Err(_) => {
                self.show(
                    user.id,
                    screen,
                    &fill(t.err_bot_not_admin, &[("channel", &label)]),
                    None,
                )
                .await;
                return;
            }
        };
        if let Err(refusal) = self.check_link(&chat, user.id, t).await {
            self.show(user.id, screen, &refusal, Some(&cancel_keyboard(t)))
                .await;
            return;
        }

        let new = NewCommunity {
            chat_id: &chat_id,
            title: &chat.label(),
            node: &node,
            side,
            lang: post_lang,
            created_by: user.id,
        };
        match self.store.insert_community(&new) {
            Ok(Some(_)) => {}
            Ok(None) => {
                self.show(
                    user.id,
                    screen,
                    &fill(t.err_already_linked, &[("channel", &label)]),
                    None,
                )
                .await;
                self.drafts.remove(&user.id);
                return;
            }
            Err(e) => {
                tracing::error!("store: {e:#}");
                self.show(user.id, screen, t.err_generic, None).await;
                return;
            }
        }
        self.drafts.remove(&user.id);
        tracing::info!("{label} linked to {node} by user {}", user.id);

        self.show(user.id, screen, &fill(t.done, &[("channel", &label)]), None)
            .await;

        // Picked up on the spot: listen to the node and fill the channel.
        self.refresh_live().await;
        let count = match self.store.node(&node) {
            Ok(Some(n)) => self.reconcile_node(&n).await.ok().flatten(),
            _ => None,
        };
        if let Some(n) = count {
            let text = fill(t.published, &[("channel", &label), ("n", &n.to_string())]);
            self.show(user.id, Screen::New, &text, Some(&menu_keyboard(t)))
                .await;
        }
    }

    // --- settings, channel by channel ---------------------------------------------------

    /// First the channel, then what to change in it.
    async fn pick_channel(&self, user: i64, lang: Lang, screen: Screen) {
        let t = lang.ui();
        let communities = self.store.communities_created_by(user).unwrap_or_default();
        if communities.is_empty() {
            self.show(user, screen, t.list_empty, Some(&menu_keyboard(t)))
                .await;
            return;
        }
        let mut keyboard: Keyboard = communities
            .iter()
            .map(|c| {
                vec![(
                    fill(t.btn_settings_of, &[("channel", &c.title)]),
                    format!("c:set:{}", c.id),
                )]
            })
            .collect();
        keyboard.extend(back_keyboard(t));
        self.show(user, screen, t.pick_channel, Some(&keyboard))
            .await;
    }

    /// The channel, if `user` may change it now; otherwise says so.
    async fn managed(&self, user: &User, lang: Lang, id: i64, screen: Screen) -> Option<Community> {
        let c = self.store.community(id).ok().flatten()?;
        if self.may_manage(&c.chat_id, c.created_by, user.id).await {
            return Some(c);
        }
        let text = fill(lang.ui().err_not_allowed, &[("channel", &c.title)]);
        self.show(user.id, screen, &text, None).await;
        None
    }

    /// What the channel is, and one button per group of settings.
    async fn settings(&self, user: &User, lang: Lang, id: i64, screen: Screen) {
        let t = lang.ui();
        let Some(c) = self.managed(user, lang, id, screen).await else {
            return;
        };
        let text = fill(
            t.settings,
            &[
                ("channel", &c.title),
                ("node", &self.node_name(&c.node)),
                ("side", side_name(t, c.side)),
                ("lang", c.lang.name()),
            ],
        );
        // A visible channel that does not show right now gets a warning; the reason is on
        // its own screen.
        let directory = match c.public_since {
            None => t.dir_hidden.to_string(),
            Some(_) if listed(&c) => t.dir_visible.to_string(),
            Some(_) => format!("{} ⚠️", t.dir_visible),
        };
        let keyboard = vec![
            vec![(
                fill(t.btn_settings_links, &[("links", links_name(t, c.links))]),
                format!("c:sl:{id}"),
            )],
            vec![(
                fill(t.btn_settings_directory, &[("directory", &directory)]),
                format!("c:sd:{id}"),
            )],
            vec![(
                fill(t.btn_settings_lang, &[("lang", c.lang.name())]),
                format!("c:sg:{id}"),
            )],
            vec![(t.btn_back.to_string(), "menu:settings".to_string())],
        ];
        self.show(user.id, screen, &text, Some(&keyboard)).await;
    }

    /// What to do with links. `note` says how changing it went.
    async fn links_settings(
        &self,
        user: &User,
        lang: Lang,
        id: i64,
        note: Option<String>,
        screen: Screen,
    ) {
        let t = lang.ui();
        let Some(c) = self.managed(user, lang, id, screen).await else {
            return;
        };
        let mut text = fill(
            t.settings_links,
            &[("channel", &c.title), ("links", links_name(t, c.links))],
        );
        if let Some(note) = note {
            text.push_str(&format!("\n\n{note}"));
        }
        let choices = Links::ALL
            .iter()
            .map(|&l| {
                (
                    ticked(l == c.links, links_button(t, l)),
                    format!("c:links:{id}:{}", l.code()),
                )
            })
            .collect();
        let keyboard = vec![
            choices,
            vec![(t.btn_back.to_string(), format!("c:set:{id}"))],
        ];
        self.show(user.id, screen, &text, Some(&keyboard)).await;
    }

    /// Changes what to do with links, and rewrites the orders already posted: hiding a link
    /// someone just spotted must not wait for the order to go.
    async fn set_links(&mut self, user: &User, lang: Lang, id: i64, links: Links, screen: Screen) {
        let t = lang.ui();
        let Some(c) = self.managed(user, lang, id, screen).await else {
            return;
        };
        if c.links == links {
            return;
        }
        if let Err(e) = self.store.set_links(id, links) {
            tracing::error!("store: {e:#}");
            self.show(user.id, screen, lang.ui().err_generic, None)
                .await;
            return;
        }
        tracing::info!("{}: links {} by user {}", c.title, links.code(), user.id);
        let header = fill(
            t.settings_links,
            &[("channel", &c.title), ("links", links_name(t, links))],
        );
        let note = self
            .rewrite(user.id, lang, &Community { links, ..c }, &header, screen)
            .await;
        self.links_settings(user, lang, id, Some(note), screen)
            .await;
    }

    /// Rewrites the orders posted in `c` after one of its settings changed, showing
    /// `header` meanwhile. Returns how it went, to show under the setting.
    async fn rewrite(
        &mut self,
        user: i64,
        lang: Lang,
        c: &Community,
        header: &str,
        screen: Screen,
    ) -> String {
        let t = lang.ui();
        // One edit per second: say so before, it can take a while.
        self.show(user, screen, &format!("{header}\n\n{}", t.rewriting), None)
            .await;
        match self.rewrite_channel(c).await {
            Some(n) => fill(t.rewritten, &[("n", &n.to_string())]),
            None => t.rewrite_failed.to_string(),
        }
    }

    /// The language of the channel's messages. `note` says how changing it went.
    async fn lang_settings(
        &self,
        user: &User,
        lang: Lang,
        id: i64,
        note: Option<String>,
        screen: Screen,
    ) {
        let t = lang.ui();
        let Some(c) = self.managed(user, lang, id, screen).await else {
            return;
        };
        let mut text = fill(
            t.settings_lang,
            &[("channel", &c.title), ("lang", c.lang.name())],
        );
        if let Some(note) = note {
            text.push_str(&format!("\n\n{note}"));
        }
        let choices = Lang::ALL
            .iter()
            .map(|&l| {
                (
                    ticked(l == c.lang, l.name()),
                    format!("c:lang:{id}:{}", l.code()),
                )
            })
            .collect();
        let keyboard = vec![
            choices,
            vec![(t.btn_back.to_string(), format!("c:set:{id}"))],
        ];
        self.show(user.id, screen, &text, Some(&keyboard)).await;
    }

    /// Changes the language of the channel's messages, and rewrites those already posted
    /// so the channel does not mix two languages.
    async fn set_channel_lang(
        &mut self,
        user: &User,
        lang: Lang,
        id: i64,
        post_lang: Lang,
        screen: Screen,
    ) {
        let t = lang.ui();
        let Some(c) = self.managed(user, lang, id, screen).await else {
            return;
        };
        if c.lang == post_lang {
            return;
        }
        if let Err(e) = self.store.set_lang(id, post_lang) {
            tracing::error!("store: {e:#}");
            self.show(user.id, screen, t.err_generic, None).await;
            return;
        }
        tracing::info!(
            "{}: language {} by user {}",
            c.title,
            post_lang.code(),
            user.id
        );

        let header = fill(
            t.settings_lang,
            &[("channel", &c.title), ("lang", post_lang.name())],
        );
        let c = Community {
            lang: post_lang,
            ..c
        };
        let note = self.rewrite(user.id, lang, &c, &header, screen).await;
        self.lang_settings(user, lang, id, Some(note), screen).await;
    }

    async fn directory_settings(&self, user: &User, lang: Lang, id: i64, screen: Screen) {
        let t = lang.ui();
        let Some(c) = self.managed(user, lang, id, screen).await else {
            return;
        };
        let directory = match c.public_since {
            None => t.dir_hidden,
            Some(_) if listed(&c) => t.dir_visible,
            Some(_) => t.dir_visible_waiting,
        };
        let text = fill(
            t.settings_directory,
            &[("channel", &c.title), ("directory", directory)],
        );
        let public = c.public_since.is_some();
        let keyboard = vec![
            vec![
                (ticked(!public, t.btn_dir_hidden), format!("c:pub:{id}:0")),
                (ticked(public, t.btn_dir_visible), format!("c:pub:{id}:1")),
            ],
            vec![(t.btn_back.to_string(), format!("c:set:{id}"))],
        ];
        self.show(user.id, screen, &text, Some(&keyboard)).await;
    }

    /// Shows the channel in the directory, or hides it. Showing it needs a public channel
    /// and an `@name` for whoever linked it, since the directory shows both.
    async fn set_public(&self, user: &User, lang: Lang, id: i64, public: bool, screen: Screen) {
        let t = lang.ui();
        let Some(c) = self.managed(user, lang, id, screen).await else {
            return;
        };
        if c.public_since.is_some() == public {
            return;
        }
        if public {
            let back = vec![vec![(t.btn_back.to_string(), format!("c:sd:{id}"))]];
            let refusal = match usernames(&self.tg, &c).await {
                Ok((None, _)) => Some(t.err_dir_private_channel),
                Ok((_, None)) if user.id == c.created_by => Some(t.err_dir_no_username),
                Ok((_, None)) => Some(t.err_dir_owner_no_username),
                Ok((channel, admin)) => {
                    if let Err(e) =
                        self.store
                            .set_usernames(id, channel.as_deref(), admin.as_deref())
                    {
                        tracing::error!("store: {e:#}");
                        Some(t.err_generic)
                    } else {
                        None
                    }
                }
                Err(e) => {
                    tracing::warn!("{}: directory lookup failed: {e:#}", c.title);
                    Some(t.err_generic)
                }
            };
            if let Some(refusal) = refusal {
                let text = fill(refusal, &[("channel", &c.title)]);
                self.show(user.id, screen, &text, Some(&back)).await;
                return;
            }
        }
        if let Err(e) = self.store.set_public(id, public) {
            tracing::error!("store: {e:#}");
            self.show(user.id, screen, t.err_generic, None).await;
            return;
        }
        tracing::info!(
            "{}: {} the directory by user {}",
            c.title,
            if public { "in" } else { "out of" },
            user.id
        );
        self.directory_settings(user, lang, id, screen).await;
    }

    // --- the directory of communities ---------------------------------------------------

    /// Every channel its admin made visible, in the order they did, for anyone to see.
    async fn directory(&self, user: i64, lang: Lang, page: usize, screen: Screen) {
        let t = lang.ui();
        let entries = self.store.directory().unwrap_or_default();
        if entries.is_empty() {
            self.show(user, screen, t.dir_empty, Some(&back_keyboard(t)))
                .await;
            return;
        }
        let pages = entries.len().div_ceil(DIRECTORY_PAGE);
        let page = page.min(pages - 1);
        let first = page * DIRECTORY_PAGE;

        let mut text = Rich::new(t.dir_header);
        let mut keyboard: Keyboard = Vec::new();
        for (i, c) in entries.iter().enumerate().skip(first).take(DIRECTORY_PAGE) {
            let (channel, admin) = (
                c.channel_username.as_deref().unwrap_or_default(),
                c.admin_username.as_deref().unwrap_or_default(),
            );
            text.push(&format!(
                "\n\n{}. {} — @{channel} — 👤 @{admin}\n{} · {}\n",
                i + 1,
                self.node_name(&c.node),
                side_name(t, c.side),
                c.lang.name(),
            ));
            text.push_node(&c.node, &self.inspect_relays(&c.node), t);
        }
        if pages > 1 {
            text.push(&format!(
                "\n\n{}",
                fill(
                    t.dir_page,
                    &[
                        ("n", &(page + 1).to_string()),
                        ("total", &pages.to_string())
                    ]
                )
            ));
            let mut nav = Vec::new();
            if page > 0 {
                nav.push(("◀️".to_string(), format!("d:p:{}", page - 1)));
            }
            if page + 1 < pages {
                nav.push(("▶️".to_string(), format!("d:p:{}", page + 1)));
            }
            keyboard.push(nav);
        }
        keyboard.extend(back_keyboard(t));
        self.show_rich(user, screen, &text, Some(&keyboard)).await;
    }

    /// The node's own relays, or the bootstrap ones if it published none.
    fn inspect_relays(&self, pubkey: &str) -> Vec<String> {
        self.store
            .node(pubkey)
            .ok()
            .flatten()
            .map(|n| n.relays)
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| self.store.relays().unwrap_or_default())
    }

    fn node_name(&self, pubkey: &str) -> String {
        self.store
            .node(pubkey)
            .ok()
            .flatten()
            .map(|n| display_name(&n, None))
            .unwrap_or_else(|| short_npub(pubkey))
    }

    // --- removing a channel -------------------------------------------------------------

    async fn ask_remove(&self, user: &User, lang: Lang, id: i64, screen: Screen) {
        let t = lang.ui();
        let Ok(Some(c)) = self.store.community(id) else {
            return;
        };
        if !self.may_manage(&c.chat_id, c.created_by, user.id).await {
            self.show(
                user.id,
                screen,
                &fill(t.err_not_allowed, &[("channel", &c.title)]),
                None,
            )
            .await;
            return;
        }
        let keyboard = vec![
            vec![(t.btn_yes_remove.to_string(), format!("c:rmok:{id}"))],
            vec![(t.btn_cancel.to_string(), "menu:list".to_string())],
        ];
        self.show(
            user.id,
            screen,
            &fill(t.confirm_remove, &[("channel", &c.title)]),
            Some(&keyboard),
        )
        .await;
    }

    async fn remove(&mut self, user: &User, lang: Lang, id: i64, screen: Screen) {
        let t = lang.ui();
        let Ok(Some(c)) = self.store.community(id) else {
            return;
        };
        if !self.may_manage(&c.chat_id, c.created_by, user.id).await {
            self.show(
                user.id,
                screen,
                &fill(t.err_not_allowed, &[("channel", &c.title)]),
                None,
            )
            .await;
            return;
        }

        for (node, row) in self.store.published_in_chat(&c.chat_id).unwrap_or_default() {
            retire(&mut self.tg, &self.store, &node, &row).await;
        }
        if let Err(e) = self.store.delete_community(id) {
            tracing::error!("store: {e:#}");
            self.show(user.id, screen, t.err_generic, None).await;
            return;
        }
        tracing::info!("{} unlinked by user {}", c.title, user.id);
        self.refresh_live().await;
        self.show(
            user.id,
            screen,
            &fill(t.removed, &[("channel", &c.title)]),
            Some(&menu_keyboard(t)),
        )
        .await;
    }

    /// Being an administrator of the channel now is what counts. The creator keeps the
    /// right only when Telegram cannot answer for the channel, i.e. the bot is no longer in
    /// it: otherwise a channel the bot was thrown out of could never be removed.
    async fn may_manage(&self, chat_id: &str, created_by: i64, user: i64) -> bool {
        match self.tg.get_chat_member(chat_id, user).await {
            Ok(member) => member.is_admin(),
            Err(_) => created_by == user,
        }
    }

    // --- the bot's rights in a channel --------------------------------------------------

    /// Telegram tells the bot when it is added to, removed from or has its rights changed
    /// in a chat. A linked channel is paused while the bot cannot post and delete there,
    /// and resumed when it can again.
    async fn on_bot_rights(&mut self, change: ChatMemberUpdated) {
        if change.new_chat_member.user.id != self.bot.id {
            return;
        }
        let chat_id = change.chat.id.to_string();
        let Ok(Some(c)) = self.store.community_by_chat(&chat_id) else {
            return;
        };
        let able = missing_right(&change.chat, &change.new_chat_member).is_none();
        if able == c.active {
            return;
        }

        let _ = self.store.set_active(c.id, able);
        let _ = self.store.set_title(c.id, &change.chat.label());
        tracing::info!(
            "{}: {}",
            c.title,
            if able {
                "resumed"
            } else {
                "paused, rights lost"
            }
        );

        let owner_lang = self
            .store
            .user_lang(c.created_by)
            .ok()
            .flatten()
            .unwrap_or(c.lang);
        let notice = if able {
            owner_lang.ui().notice_resumed
        } else {
            owner_lang.ui().notice_paused
        };
        let _ = self
            .tg
            .send_text(
                c.created_by,
                &fill(notice, &[("channel", &change.chat.label())]),
                &[],
                None,
            )
            .await;

        self.refresh_live().await;
        if able && let Ok(Some(node)) = self.store.node(&c.node) {
            let _ = self.reconcile_node(&node).await;
        }
    }

    /// Whether `user` may link `chat`, and whether the bot can work there.
    async fn check_link(&self, chat: &Chat, user: i64, t: &Ui) -> Result<(), Refusal> {
        let label = chat.label();
        let chat_id = chat.id.to_string();
        let with = |s: &str| fill(s, &[("channel", &label)]);

        if chat.kind != "channel" && chat.kind != "supergroup" {
            return Err(t.err_not_channel.to_string());
        }
        // The bot first: in a channel where it is not an administrator, Telegram does not
        // even answer who else is.
        let bot = self
            .tg
            .get_chat_member(&chat_id, self.bot.id)
            .await
            .map_err(|_| with(t.err_bot_not_admin))?;
        if !bot.is_admin() {
            return Err(with(t.err_bot_not_admin));
        }
        if let Some(right) = missing_right(chat, &bot) {
            let right = match right {
                Right::Post => t.right_post,
                Right::Delete => t.right_delete,
            };
            return Err(fill(
                t.err_bot_right,
                &[("channel", &label), ("right", right)],
            ));
        }

        let member = self
            .tg
            .get_chat_member(&chat_id, user)
            .await
            .map_err(|_| with(t.err_user_not_admin))?;
        if !member.is_admin() {
            return Err(with(t.err_user_not_admin));
        }

        if matches!(self.store.community_by_chat(&chat_id), Ok(Some(_))) {
            return Err(with(t.err_already_linked));
        }
        Ok(())
    }

    /// The chat behind a forwarded message, an `@name`, a `t.me/name` link or a numeric id.
    async fn resolve_channel(&self, message: &Message) -> Result<Chat, ChannelInput> {
        if let Some(origin) = &message.forward_origin
            && let Some(chat) = &origin.chat
        {
            // Forwards carry the chat but not always its username; ask for the full one.
            return Ok(self
                .tg
                .get_chat(&chat.id.to_string())
                .await
                .unwrap_or_else(|_| chat.clone()));
        }
        let reference = channel_reference(message.text.as_deref().unwrap_or(""))
            .ok_or(ChannelInput::Unreadable)?;
        self.tg
            .get_chat(&reference)
            .await
            .map_err(|_| ChannelInput::NotFound)
    }
}

enum ChannelInput {
    Unreadable,
    NotFound,
}

fn refusal_for(t: &Ui, input: ChannelInput) -> String {
    match input {
        ChannelInput::Unreadable => t.err_channel_input.to_string(),
        ChannelInput::NotFound => t.err_channel_not_found.to_string(),
    }
}

enum Right {
    Post,
    Delete,
}

/// The right the bot lacks to work in `chat`, if any. In a channel it must be able to post
/// and delete; in a supergroup any member can post, so deleting is what matters.
fn missing_right(chat: &Chat, bot: &ChatMember) -> Option<Right> {
    if bot.status != "administrator" {
        return Some(Right::Post);
    }
    if chat.kind == "channel" && bot.can_post_messages != Some(true) {
        return Some(Right::Post);
    }
    if bot.can_delete_messages != Some(true) {
        return Some(Right::Delete);
    }
    None
}

/// "/nueva@pregonerobot args" → "nueva".
fn command(text: &str) -> Option<&str> {
    let first = text.strip_prefix('/')?.split_whitespace().next()?;
    Some(first.split('@').next().unwrap_or(first))
}

/// What to ask `getChat` for, from what the user typed. Invite links (`t.me/+…`) cannot be
/// resolved by a bot; for a private channel the way is forwarding a message.
fn channel_reference(text: &str) -> Option<String> {
    let text = text.trim();
    let name = text
        .strip_prefix("https://t.me/")
        .or_else(|| text.strip_prefix("http://t.me/"))
        .or_else(|| text.strip_prefix("t.me/"))
        .map(|rest| rest.split(['/', '?']).next().unwrap_or(""))
        .unwrap_or(text);

    if name.starts_with('-') && name[1..].chars().all(|c| c.is_ascii_digit()) && name.len() > 1 {
        return Some(name.to_string());
    }
    let name = name.strip_prefix('@').unwrap_or(name);
    let valid = (5..=32).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then(|| format!("@{name}"))
}

fn side_name(t: &Ui, side: Side) -> &'static str {
    match side {
        Side::All => t.side_all,
        Side::Sell => t.side_sell,
        Side::Buy => t.side_buy,
    }
}

fn links_name(t: &Ui, links: Links) -> &'static str {
    match links {
        Links::Allow => t.links_allow,
        Links::Text => t.links_text,
        Links::Hide => t.links_hide,
    }
}

fn links_button(t: &Ui, links: Links) -> &'static str {
    match links {
        Links::Allow => t.btn_links_allow,
        Links::Text => t.btn_links_text,
        Links::Hide => t.btn_links_hide,
    }
}

/// Whether a visible channel shows in the directory right now: what
/// [`Store::directory`](crate::store::Store::directory) asks.
fn listed(c: &Community) -> bool {
    c.public_since.is_some()
        && c.active
        && c.channel_username.is_some()
        && c.admin_username.is_some()
}

/// A choice's button, with a tick when it is the current one.
fn ticked(current: bool, name: &str) -> String {
    if current {
        format!("✅ {name}")
    } else {
        name.to_string()
    }
}

fn menu_keyboard(t: &Ui) -> Keyboard {
    vec![
        vec![(t.btn_new.to_string(), "menu:new".into())],
        vec![(t.btn_list.to_string(), "menu:list".into())],
        vec![(t.btn_settings.to_string(), "menu:settings".into())],
        vec![
            (t.btn_directory.to_string(), "menu:directory".into()),
            (t.btn_help.to_string(), "menu:help".into()),
        ],
        vec![
            (t.btn_lang.to_string(), "menu:lang".into()),
            (t.btn_version.to_string(), "menu:version".into()),
        ],
    ]
}

fn cancel_keyboard(t: &Ui) -> Keyboard {
    vec![vec![(t.btn_cancel.to_string(), "w:cancel".into())]]
}

fn nav_keyboard(t: &Ui) -> Keyboard {
    vec![vec![
        (t.btn_back.to_string(), "w:back".into()),
        (t.btn_cancel.to_string(), "w:cancel".into()),
    ]]
}

/// With `back` (the texts of the current language), a row to go back to the menu. The
/// first time there is no menu to go back to: the language has to be chosen.
fn lang_keyboard(back: Option<&Ui>) -> Keyboard {
    let mut keyboard = vec![
        Lang::ALL
            .iter()
            .map(|l| (l.name().to_string(), format!("lang:{}", l.code())))
            .collect(),
    ];
    if let Some(t) = back {
        keyboard.push(back_keyboard(t).remove(0));
    }
    keyboard
}

fn back_keyboard(t: &Ui) -> Keyboard {
    vec![vec![(t.btn_back.to_string(), "menu:main".into())]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comes_from_cargo_and_links_its_release() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
        assert_eq!(
            release_url(),
            format!("https://github.com/MostroP2P/pregonero/releases/tag/v{VERSION}")
        );
        for lang in Lang::ALL {
            let t = lang.ui();
            let keyboard = menu_keyboard(t);
            let last = keyboard.last().unwrap();
            assert_eq!(last[0].1, "menu:lang");
            assert_eq!(
                last[1],
                (t.btn_version.to_string(), "menu:version".to_string())
            );
        }
    }

    fn member(status: &str, post: Option<bool>, delete: Option<bool>) -> ChatMember {
        ChatMember {
            status: status.into(),
            user: User {
                id: 1,
                is_bot: true,
                username: None,
                language_code: None,
            },
            can_post_messages: post,
            can_delete_messages: delete,
        }
    }

    fn chat(kind: &str) -> Chat {
        Chat {
            id: -100,
            kind: kind.into(),
            title: Some("T".into()),
            username: None,
        }
    }

    #[test]
    fn a_node_is_its_npub_and_a_link_to_inspect_it() {
        let keys = Keys::generate();
        let npub = keys.public_key().to_bech32().unwrap();
        let mut text = Rich::new("🇨🇺 Kmbalache\n");
        let relays = [
            "wss://relay.mostro.network".to_string(),
            "wss://nos.lol".to_string(),
            "wss://a.example".to_string(),
            "wss://b.example".to_string(),
        ];
        text.push_node(&keys.public_key().to_hex(), &relays, Lang::Es.ui());

        assert_eq!(
            text.text,
            format!("🇨🇺 Kmbalache\n{npub}\n🔍 Ver en Nostr Inspect")
        );
        let units: Vec<u16> = text.text.encode_utf16().collect();
        let piece = |&(o, l, _): &Entity| String::from_utf16(&units[o..o + l]).unwrap();
        assert_eq!(piece(&text.spans[0]), npub);
        assert!(matches!(text.spans[0].2, Style::Code));
        assert_eq!(piece(&text.spans[1]), "🔍 Ver en Nostr Inspect");
        // Three relays at most, each encoded, the commas left as they are.
        let url = format!(
            "https://nostrinspect.com/?relays=wss%3A%2F%2Frelay%2Emostro%2Enetwork,\
             wss%3A%2F%2Fnos%2Elol,wss%3A%2F%2Fa%2Eexample&authors={npub}"
        );
        assert!(matches!(&text.spans[1].2, Style::Link(u) if *u == url));
    }

    #[test]
    fn commands() {
        assert_eq!(command("/nueva"), Some("nueva"));
        assert_eq!(command("/new@pregonerobot"), Some("new"));
        assert_eq!(command("/start abc"), Some("start"));
        assert_eq!(command("hola"), None);
    }

    #[test]
    fn channel_references() {
        assert_eq!(
            channel_reference("@pregonerotest").as_deref(),
            Some("@pregonerotest")
        );
        assert_eq!(
            channel_reference("pregonerotest").as_deref(),
            Some("@pregonerotest")
        );
        assert_eq!(
            channel_reference("https://t.me/pregonerotest/12").as_deref(),
            Some("@pregonerotest")
        );
        assert_eq!(
            channel_reference("t.me/pregonerotest?x=1").as_deref(),
            Some("@pregonerotest")
        );
        assert_eq!(
            channel_reference("-1005935209138").as_deref(),
            Some("-1005935209138")
        );
        assert_eq!(channel_reference("https://t.me/+AbCdEf"), None);
        assert_eq!(channel_reference("@a b"), None);
        assert_eq!(channel_reference("@abc"), None);
        assert_eq!(channel_reference("-"), None);
    }

    #[test]
    fn bot_rights() {
        let channel = chat("channel");
        let group = chat("supergroup");
        assert!(
            missing_right(&channel, &member("administrator", Some(true), Some(true))).is_none()
        );
        assert!(matches!(
            missing_right(&channel, &member("administrator", Some(false), Some(true))),
            Some(Right::Post)
        ));
        assert!(matches!(
            missing_right(&channel, &member("administrator", Some(true), None)),
            Some(Right::Delete)
        ));
        assert!(matches!(
            missing_right(&channel, &member("member", None, None)),
            Some(Right::Post)
        ));
        assert!(matches!(
            missing_right(&channel, &member("left", None, None)),
            Some(Right::Post)
        ));
        // In a supergroup posting needs no right.
        assert!(missing_right(&group, &member("administrator", None, Some(true))).is_none());
        assert!(matches!(
            missing_right(&group, &member("administrator", None, Some(false))),
            Some(Right::Delete)
        ));
    }
}
