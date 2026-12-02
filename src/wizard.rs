//! The private conversation with the bot: menu, the five-step wizard that links a channel
//! to a Mostro node, the list of one's channels and their settings, and the bot's own
//! rights in each channel.
//!
//! Who may do what is always checked against Telegram at the moment of acting, never
//! remembered: being an administrator of the channel *now* is what allows linking or
//! removing it (lnp2pBot's `isGroupAdmin`). The ids that come back in button data are only
//! hints; every action looks the community up again and checks again.
//!
//! Unlike lnp2pBot, the bot's own rights are checked too: a channel where it cannot post
//! and delete is never linked, and one where it loses them is paused until they return.

use nostr_sdk::prelude::*;

use crate::app::{App, FETCH_TIMEOUT, display_name, retire, short_npub};
use crate::i18n::{Lang, Ui, fill};
use crate::nostr::discover_node;
use crate::store::{Links, NewCommunity, Node, Side};
use crate::telegram::{
    CallbackQuery, Chat, ChatMember, ChatMemberUpdated, Keyboard, Message, Photo, Update, User,
};

/// Shown the first time someone starts the bot. In the binary, so it does not depend on
/// where the program runs from.
const LOGO: &[u8] = include_bytes!("../logo/pregonero-start.jpg");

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
        let sent = match screen {
            Screen::Edit(message_id) => self.tg.edit_text(user, message_id, text, keyboard).await,
            Screen::New => self.tg.send_text(user, text, keyboard).await.map(|_| ()),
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
                "ayuda" | "help" | "ajuda" => self.help(user.id, lang, Screen::New).await,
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
            "menu:help" => self.help(user.id, lang, screen).await,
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
                } else if let Some((id, links)) = data
                    .strip_prefix("c:links:")
                    .and_then(|s| s.split_once(':'))
                    .and_then(|(id, l)| Some((id.parse().ok()?, Links::from_code(l)?)))
                {
                    self.set_links(&user, lang, id, links, screen).await;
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

    async fn settings(&self, user: &User, lang: Lang, id: i64, screen: Screen) {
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
        let node = self.store.node(&c.node).ok().flatten();
        let node = node
            .map(|n| display_name(&n, None))
            .unwrap_or_else(|| short_npub(&c.node));
        let text = fill(
            t.settings,
            &[
                ("channel", &c.title),
                ("node", &node),
                ("side", side_name(t, c.side)),
                ("lang", c.lang.name()),
                ("links", links_name(t, c.links)),
            ],
        );
        // One button per choice, the current one ticked.
        let links = Links::ALL
            .iter()
            .map(|&l| {
                let name = links_button(t, l);
                let label = if l == c.links {
                    format!("✅ {name}")
                } else {
                    name.to_string()
                };
                (label, format!("c:links:{id}:{}", l.code()))
            })
            .collect();
        let keyboard = vec![
            links,
            vec![(t.btn_back.to_string(), "menu:settings".to_string())],
        ];
        self.show(user.id, screen, &text, Some(&keyboard)).await;
    }

    async fn set_links(&self, user: &User, lang: Lang, id: i64, links: Links, screen: Screen) {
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
        if c.links == links {
            return;
        }
        if let Err(e) = self.store.set_links(id, links) {
            tracing::error!("store: {e:#}");
            self.show(user.id, screen, t.err_generic, None).await;
            return;
        }
        tracing::info!("{}: links {} by user {}", c.title, links.code(), user.id);
        self.settings(user, lang, id, screen).await;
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

fn menu_keyboard(t: &Ui) -> Keyboard {
    vec![
        vec![(t.btn_new.to_string(), "menu:new".into())],
        vec![(t.btn_list.to_string(), "menu:list".into())],
        vec![(t.btn_settings.to_string(), "menu:settings".into())],
        vec![
            (t.btn_help.to_string(), "menu:help".into()),
            (t.btn_lang.to_string(), "menu:lang".into()),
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
