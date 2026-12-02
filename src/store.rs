//! Everything pregonero remembers, in SQLite.
//!
//! SQLite instead of a JSON file: a crash halfway through rewriting the file would leave it
//! corrupt, the bot would start with no memory and publish every order a second time.
//!
//! - `relays`: the bootstrap relays, used to find nodes and as a fallback for them.
//! - `nodes`: Mostro nodes someone has linked, with their name and relays (NIP-65).
//! - `communities`: one channel linked to one node, with which orders, which language,
//!   what to do with links written by the orders' makers, and whether it is listed in the
//!   directory of communities.
//! - `users`: the language each person talks to the bot in.
//! - `published`: which Telegram message announces which order in which channel.
//!
//! Chat ids are always the numeric id, stored as text. An `@name` can change or be taken by
//! someone else; the id cannot, and one chat can never be linked twice under two spellings.

use std::path::Path;

use anyhow::Result;
use mostro_core::order::Kind as OrderKind;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::i18n::Lang;

pub struct Store {
    conn: Connection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Sell,
    Buy,
    All,
}

impl Side {
    pub fn accepts(self, kind: OrderKind) -> bool {
        matches!(
            (self, kind),
            (Side::All, _) | (Side::Sell, OrderKind::Sell) | (Side::Buy, OrderKind::Buy)
        )
    }

    pub fn code(self) -> &'static str {
        match self {
            Side::Sell => "sell",
            Side::Buy => "buy",
            Side::All => "all",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "sell" => Some(Side::Sell),
            "buy" => Some(Side::Buy),
            "all" => Some(Side::All),
            _ => None,
        }
    }
}

/// What a channel does with the links (URLs, domains, @names, emails) that an order's maker
/// writes, in the payment methods for instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    /// Left as they are: Telegram makes them clickable.
    Allow,
    /// Shown as code, which Telegram never turns into a link. The default.
    Text,
    /// Replaced by a note pointing to the app.
    Hide,
}

impl Links {
    pub const ALL: [Links; 3] = [Links::Allow, Links::Text, Links::Hide];

    pub fn code(self) -> &'static str {
        match self {
            Links::Allow => "allow",
            Links::Text => "text",
            Links::Hide => "hide",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "allow" => Some(Links::Allow),
            "text" => Some(Links::Text),
            "hide" => Some(Links::Hide),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Hex public key.
    pub pubkey: String,
    pub name: Option<String>,
    /// From the node's NIP-65 list, already filtered to public `wss://`.
    pub relays: Vec<String>,
    pub refreshed_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Community {
    pub id: i64,
    pub chat_id: String,
    pub title: String,
    pub node: String,
    pub side: Side,
    pub lang: Lang,
    pub created_by: i64,
    /// False while the bot lacks the rights to post or delete in the chat.
    pub active: bool,
    pub links: Links,
    /// When its admin made it visible in the directory; `None` while it is hidden.
    pub public_since: Option<i64>,
    /// The channel's `@name` and that of whoever linked it, as last seen. Either is `None`
    /// when it has none (or the person no longer administers the channel); the directory
    /// leaves the channel out until both are back.
    pub channel_username: Option<String>,
    pub admin_username: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Published {
    pub order_id: String,
    pub chat_id: String,
    pub message_id: i64,
}

pub struct NewCommunity<'a> {
    pub chat_id: &'a str,
    pub title: &'a str,
    pub node: &'a str,
    pub side: Side,
    pub lang: Lang,
    pub created_by: i64,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS meta (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS relays (
                 url TEXT PRIMARY KEY
             );
             CREATE TABLE IF NOT EXISTS nodes (
                 pubkey       TEXT PRIMARY KEY,
                 name         TEXT,
                 relays       TEXT    NOT NULL DEFAULT '[]',
                 refreshed_at INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS communities (
                 id         INTEGER PRIMARY KEY,
                 chat_id    TEXT    NOT NULL UNIQUE,
                 title      TEXT    NOT NULL,
                 node       TEXT    NOT NULL REFERENCES nodes(pubkey),
                 side       TEXT    NOT NULL,
                 lang       TEXT    NOT NULL,
                 created_by INTEGER NOT NULL,
                 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
                 active     INTEGER NOT NULL DEFAULT 1,
                 links      TEXT    NOT NULL DEFAULT 'text',
                 public_since     INTEGER,
                 channel_username TEXT,
                 admin_username   TEXT
             );
             CREATE TABLE IF NOT EXISTS users (
                 id   INTEGER PRIMARY KEY,
                 lang TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS published (
                 mostro       TEXT    NOT NULL,
                 order_id     TEXT    NOT NULL,
                 chat_id      TEXT    NOT NULL,
                 message_id   INTEGER NOT NULL,
                 published_at INTEGER NOT NULL DEFAULT (unixepoch()),
                 PRIMARY KEY (mostro, order_id, chat_id)
             );",
        )?;
        // Databases created before a column existed get it, with its default for every
        // channel.
        for (column, definition) in [
            ("links", "TEXT NOT NULL DEFAULT 'text'"),
            ("public_since", "INTEGER"),
            ("channel_username", "TEXT"),
            ("admin_username", "TEXT"),
        ] {
            let exists: bool = conn.query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info('communities') WHERE name = ?1",
                [column],
                |r| r.get(0),
            )?;
            if !exists {
                conn.execute(
                    &format!("ALTER TABLE communities ADD COLUMN {column} {definition}"),
                    [],
                )?;
            }
        }
        Ok(Self { conn })
    }

    // --- meta ---------------------------------------------------------------------------

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // --- relays -------------------------------------------------------------------------

    /// Fills `relays` the first time only. Seeding again on every start would bring back
    /// relays the operator removed on purpose.
    pub fn seed_relays(&self, defaults: &[&str]) -> Result<()> {
        let seeded: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'relays_seeded'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if seeded.is_none() {
            for url in defaults {
                self.add_relay(url)?;
            }
            self.conn.execute(
                "INSERT INTO meta (key, value) VALUES ('relays_seeded', '1')",
                [],
            )?;
        }
        Ok(())
    }

    pub fn relays(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT url FROM relays ORDER BY url")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// True if it was not there yet.
    pub fn add_relay(&self, url: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("INSERT OR IGNORE INTO relays (url) VALUES (?1)", [url])?
            > 0)
    }

    /// True if it was there.
    pub fn remove_relay(&self, url: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM relays WHERE url = ?1", [url])?
            > 0)
    }

    // --- nodes --------------------------------------------------------------------------

    pub fn upsert_node(&self, node: &Node) -> Result<()> {
        self.conn.execute(
            "INSERT INTO nodes (pubkey, name, relays, refreshed_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(pubkey) DO UPDATE SET
                 name = COALESCE(excluded.name, nodes.name),
                 relays = excluded.relays,
                 refreshed_at = excluded.refreshed_at",
            params![
                node.pubkey,
                node.name,
                serde_json::to_string(&node.relays)?,
                node.refreshed_at
            ],
        )?;
        Ok(())
    }

    /// Updates the name only, as seen in a live order.
    pub fn set_node_name(&self, pubkey: &str, name: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE nodes SET name = ?2 WHERE pubkey = ?1",
            params![pubkey, name],
        )?;
        Ok(())
    }

    pub fn node(&self, pubkey: &str) -> Result<Option<Node>> {
        Ok(self
            .conn
            .query_row(
                "SELECT pubkey, name, relays, refreshed_at FROM nodes WHERE pubkey = ?1",
                [pubkey],
                node_row,
            )
            .optional()?)
    }

    /// Nodes with at least one active community: the ones to listen to.
    pub fn nodes_in_use(&self) -> Result<Vec<Node>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT pubkey, name, relays, refreshed_at FROM nodes
             WHERE pubkey IN (SELECT node FROM communities WHERE active = 1)
             ORDER BY pubkey",
        )?;
        let rows = stmt.query_map([], node_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every node someone has linked, for the wizard's quick picks.
    pub fn linked_nodes(&self) -> Result<Vec<Node>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT pubkey, name, relays, refreshed_at FROM nodes
             WHERE pubkey IN (SELECT node FROM communities)
             ORDER BY name, pubkey",
        )?;
        let rows = stmt.query_map([], node_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // --- communities --------------------------------------------------------------------

    /// `None` if the chat is already linked.
    pub fn insert_community(&self, c: &NewCommunity) -> Result<Option<i64>> {
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO communities (chat_id, title, node, side, lang, created_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                c.chat_id,
                c.title,
                c.node,
                c.side.code(),
                c.lang.code(),
                c.created_by
            ],
        )?;
        Ok((inserted > 0).then(|| self.conn.last_insert_rowid()))
    }

    pub fn community(&self, id: i64) -> Result<Option<Community>> {
        Ok(self
            .conn
            .query_row(&community_sql("WHERE id = ?1"), [id], community_row)
            .optional()?)
    }

    pub fn community_by_chat(&self, chat_id: &str) -> Result<Option<Community>> {
        Ok(self
            .conn
            .query_row(
                &community_sql("WHERE chat_id = ?1"),
                [chat_id],
                community_row,
            )
            .optional()?)
    }

    pub fn active_communities_of(&self, node: &str) -> Result<Vec<Community>> {
        self.communities("WHERE node = ?1 AND active = 1 ORDER BY id", params![node])
    }

    pub fn communities_created_by(&self, user: i64) -> Result<Vec<Community>> {
        self.communities("WHERE created_by = ?1 ORDER BY id", params![user])
    }

    pub fn set_active(&self, id: i64, active: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE communities SET active = ?2 WHERE id = ?1",
            params![id, active],
        )?;
        Ok(())
    }

    /// Shows the channel in the directory from now on, or hides it.
    pub fn set_public(&self, id: i64, public: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE communities SET public_since = CASE WHEN ?2 THEN unixepoch() END WHERE id = ?1",
            params![id, public],
        )?;
        Ok(())
    }

    pub fn set_usernames(&self, id: i64, channel: Option<&str>, admin: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE communities SET channel_username = ?2, admin_username = ?3 WHERE id = ?1",
            params![id, channel, admin],
        )?;
        Ok(())
    }

    /// Channels made visible, whether they show right now or not, to keep their names fresh.
    pub fn public_communities(&self) -> Result<Vec<Community>> {
        self.communities("WHERE public_since IS NOT NULL ORDER BY id", [])
    }

    /// What the directory shows: visible channels that are working, are public and have an
    /// admin with a username, in the order they were made visible.
    pub fn directory(&self) -> Result<Vec<Community>> {
        self.communities(
            "WHERE public_since IS NOT NULL AND active = 1
                 AND channel_username IS NOT NULL AND admin_username IS NOT NULL
             ORDER BY public_since, id",
            [],
        )
    }

    pub fn set_lang(&self, id: i64, lang: Lang) -> Result<()> {
        self.conn.execute(
            "UPDATE communities SET lang = ?2 WHERE id = ?1",
            params![id, lang.code()],
        )?;
        Ok(())
    }

    pub fn set_links(&self, id: i64, links: Links) -> Result<()> {
        self.conn.execute(
            "UPDATE communities SET links = ?2 WHERE id = ?1",
            params![id, links.code()],
        )?;
        Ok(())
    }

    /// Keeps the stored title in line with the chat's.
    pub fn set_title(&self, id: i64, title: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE communities SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        Ok(())
    }

    pub fn delete_community(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM communities WHERE id = ?1", [id])?;
        Ok(())
    }

    fn communities(&self, filter: &str, args: impl rusqlite::Params) -> Result<Vec<Community>> {
        let mut stmt = self.conn.prepare_cached(&community_sql(filter))?;
        let rows = stmt.query_map(args, community_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // --- users --------------------------------------------------------------------------

    pub fn user_lang(&self, user: i64) -> Result<Option<Lang>> {
        let code: Option<String> = self
            .conn
            .query_row("SELECT lang FROM users WHERE id = ?1", [user], |r| r.get(0))
            .optional()?;
        Ok(code.as_deref().and_then(Lang::from_code))
    }

    pub fn set_user_lang(&self, user: i64, lang: Lang) -> Result<()> {
        self.conn.execute(
            "INSERT INTO users (id, lang) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET lang = excluded.lang",
            params![user, lang.code()],
        )?;
        Ok(())
    }

    // --- published ----------------------------------------------------------------------

    pub fn insert_published(
        &self,
        mostro: &str,
        order_id: &str,
        chat_id: &str,
        message_id: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO published (mostro, order_id, chat_id, message_id) VALUES (?1, ?2, ?3, ?4)",
            params![mostro, order_id, chat_id, message_id],
        )?;
        Ok(())
    }

    pub fn remove_published(&self, mostro: &str, order_id: &str, chat_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM published WHERE mostro = ?1 AND order_id = ?2 AND chat_id = ?3",
            params![mostro, order_id, chat_id],
        )?;
        Ok(())
    }

    /// Everything published for one node in its active communities. Messages in a paused
    /// community are left out on purpose: they must be neither kept up to date nor
    /// deleted until the bot has its rights back.
    pub fn published_for(&self, mostro: &str) -> Result<Vec<Published>> {
        self.published(
            "WHERE mostro = ?1 AND chat_id IN (SELECT chat_id FROM communities WHERE active = 1)",
            params![mostro],
        )
    }

    /// Every message announcing one order, in whatever channels.
    pub fn published_for_order(
        &self,
        mostro: &str,
        order_id: &str,
    ) -> Result<Vec<(String, Published)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT mostro, order_id, chat_id, message_id FROM published WHERE mostro = ?1 AND order_id = ?2",
        )?;
        let rows = stmt.query_map(params![mostro, order_id], |r| {
            Ok((r.get(0)?, published_row(r, 1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Messages whose chat is no longer linked at all: a community was removed and some of
    /// its messages could not be deleted then. With their node, to delete them.
    pub fn orphaned(&self) -> Result<Vec<(String, Published)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT mostro, order_id, chat_id, message_id FROM published
             WHERE chat_id NOT IN (SELECT chat_id FROM communities)",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, published_row(r, 1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn published_in_chat(&self, chat_id: &str) -> Result<Vec<(String, Published)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT mostro, order_id, chat_id, message_id FROM published WHERE chat_id = ?1",
        )?;
        let rows = stmt.query_map([chat_id], |r| Ok((r.get(0)?, published_row(r, 1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn published(&self, filter: &str, args: impl rusqlite::Params) -> Result<Vec<Published>> {
        let sql = format!("SELECT order_id, chat_id, message_id FROM published {filter}");
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(args, |r| published_row(r, 0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn community_sql(filter: &str) -> String {
    format!(
        "SELECT id, chat_id, title, node, side, lang, created_by, active, links,
                public_since, channel_username, admin_username
         FROM communities {filter}"
    )
}

fn community_row(r: &Row) -> rusqlite::Result<Community> {
    let side: String = r.get(4)?;
    let lang: String = r.get(5)?;
    Ok(Community {
        id: r.get(0)?,
        chat_id: r.get(1)?,
        title: r.get(2)?,
        node: r.get(3)?,
        side: Side::from_code(&side).unwrap_or(Side::All),
        lang: Lang::from_code(&lang).unwrap_or(Lang::Es),
        created_by: r.get(6)?,
        active: r.get(7)?,
        links: Links::from_code(&r.get::<_, String>(8)?).unwrap_or(Links::Text),
        public_since: r.get(9)?,
        channel_username: r.get(10)?,
        admin_username: r.get(11)?,
    })
}

fn node_row(r: &Row) -> rusqlite::Result<Node> {
    let relays: String = r.get(2)?;
    Ok(Node {
        pubkey: r.get(0)?,
        name: r.get(1)?,
        relays: serde_json::from_str(&relays).unwrap_or_default(),
        refreshed_at: r.get(3)?,
    })
}

fn published_row(r: &Row, at: usize) -> rusqlite::Result<Published> {
    Ok(Published {
        order_id: r.get(at)?,
        chat_id: r.get(at + 1)?,
        message_id: r.get(at + 2)?,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn node(pubkey: &str) -> Node {
        Node {
            pubkey: pubkey.into(),
            name: Some("N".into()),
            relays: vec!["wss://r.example".into()],
            refreshed_at: 1,
        }
    }

    pub fn new_community<'a>(chat_id: &'a str, node: &'a str, side: Side) -> NewCommunity<'a> {
        NewCommunity {
            chat_id,
            title: "T",
            node,
            side,
            lang: Lang::Es,
            created_by: 7,
        }
    }

    #[test]
    fn relays_are_seeded_once() {
        let s = Store::in_memory().unwrap();
        s.seed_relays(&["wss://a.example", "wss://b.example"])
            .unwrap();
        assert!(s.remove_relay("wss://a.example").unwrap());
        s.seed_relays(&["wss://a.example", "wss://b.example"])
            .unwrap();
        assert_eq!(s.relays().unwrap(), ["wss://b.example"]);
    }

    #[test]
    fn a_chat_is_linked_once() {
        let s = Store::in_memory().unwrap();
        s.upsert_node(&node("n1")).unwrap();
        assert!(
            s.insert_community(&new_community("-100", "n1", Side::All))
                .unwrap()
                .is_some()
        );
        assert!(
            s.insert_community(&new_community("-100", "n1", Side::Sell))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn nodes_in_use_follow_active_communities() {
        let s = Store::in_memory().unwrap();
        s.upsert_node(&node("n1")).unwrap();
        s.upsert_node(&node("n2")).unwrap();
        let id = s
            .insert_community(&new_community("-100", "n1", Side::All))
            .unwrap()
            .unwrap();
        assert_eq!(s.nodes_in_use().unwrap().len(), 1);
        s.set_active(id, false).unwrap();
        assert!(s.nodes_in_use().unwrap().is_empty());
        assert_eq!(s.linked_nodes().unwrap().len(), 1);
    }

    #[test]
    fn upsert_keeps_a_known_name() {
        let s = Store::in_memory().unwrap();
        s.upsert_node(&node("n1")).unwrap();
        s.upsert_node(&Node {
            name: None,
            ..node("n1")
        })
        .unwrap();
        assert_eq!(s.node("n1").unwrap().unwrap().name.as_deref(), Some("N"));
    }

    #[test]
    fn published_skips_paused_and_finds_orphans() {
        let s = Store::in_memory().unwrap();
        s.upsert_node(&node("n1")).unwrap();
        let live = s
            .insert_community(&new_community("-1", "n1", Side::All))
            .unwrap()
            .unwrap();
        let paused = s
            .insert_community(&new_community("-2", "n1", Side::All))
            .unwrap()
            .unwrap();
        s.set_active(paused, false).unwrap();
        s.insert_published("n1", "o", "-1", 1).unwrap();
        s.insert_published("n1", "o", "-2", 2).unwrap();
        s.insert_published("n1", "o", "-3", 3).unwrap();

        let chats: Vec<String> = s
            .published_for("n1")
            .unwrap()
            .into_iter()
            .map(|p| p.chat_id)
            .collect();
        assert_eq!(chats, ["-1"]);
        let orphans: Vec<String> = s
            .orphaned()
            .unwrap()
            .into_iter()
            .map(|(_, p)| p.chat_id)
            .collect();
        assert_eq!(orphans, ["-3"]);
        assert_eq!(s.published_for_order("n1", "o").unwrap().len(), 3);

        s.delete_community(live).unwrap();
        assert_eq!(s.orphaned().unwrap().len(), 2);
    }

    #[test]
    fn links_are_text_unless_changed() {
        let s = Store::in_memory().unwrap();
        s.upsert_node(&node("n1")).unwrap();
        let id = s
            .insert_community(&new_community("-100", "n1", Side::All))
            .unwrap()
            .unwrap();
        assert_eq!(s.community(id).unwrap().unwrap().links, Links::Text);
        s.set_lang(id, Lang::Pt).unwrap();
        assert_eq!(s.community(id).unwrap().unwrap().lang, Lang::Pt);
        s.set_links(id, Links::Hide).unwrap();
        assert_eq!(s.community(id).unwrap().unwrap().links, Links::Hide);
    }

    #[test]
    fn old_databases_get_links() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE communities (
                 id INTEGER PRIMARY KEY, chat_id TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
                 node TEXT NOT NULL, side TEXT NOT NULL, lang TEXT NOT NULL,
                 created_by INTEGER NOT NULL, created_at INTEGER NOT NULL DEFAULT 0,
                 active INTEGER NOT NULL DEFAULT 1
             );
             INSERT INTO communities (chat_id, title, node, side, lang, created_by)
             VALUES ('-100', 'T', 'n1', 'all', 'es', 7);",
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        assert_eq!(
            s.community_by_chat("-100").unwrap().unwrap().links,
            Links::Text
        );
    }

    #[test]
    fn the_directory_shows_only_what_is_ready() {
        let s = Store::in_memory().unwrap();
        s.upsert_node(&node("n1")).unwrap();
        let a = s
            .insert_community(&new_community("-1", "n1", Side::All))
            .unwrap()
            .unwrap();
        let b = s
            .insert_community(&new_community("-2", "n1", Side::All))
            .unwrap()
            .unwrap();
        let ids = |s: &Store| -> Vec<i64> { s.directory().unwrap().iter().map(|c| c.id).collect() };

        // Hidden by default.
        s.set_usernames(a, Some("chan_a"), Some("admin_a")).unwrap();
        assert!(ids(&s).is_empty());

        s.set_public(a, true).unwrap();
        s.set_public(b, true).unwrap();
        assert_eq!(ids(&s), [a], "b has no usernames yet");
        assert_eq!(s.public_communities().unwrap().len(), 2);

        s.set_usernames(b, Some("chan_b"), Some("admin_b")).unwrap();
        assert_eq!(ids(&s), [a, b]);

        // The admin dropped their username, or the bot lost its rights.
        s.set_usernames(a, Some("chan_a"), None).unwrap();
        assert_eq!(ids(&s), [b]);
        s.set_usernames(a, Some("chan_a"), Some("admin_a")).unwrap();
        s.set_active(b, false).unwrap();
        assert_eq!(ids(&s), [a]);

        s.set_public(a, false).unwrap();
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn user_language() {
        let s = Store::in_memory().unwrap();
        assert_eq!(s.user_lang(1).unwrap(), None);
        s.set_user_lang(1, Lang::En).unwrap();
        assert_eq!(s.user_lang(1).unwrap(), Some(Lang::En));
    }
}
