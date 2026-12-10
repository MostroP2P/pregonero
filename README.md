<p align="center">
  <img src="logo/pregonero-256.png" width="128" alt="Pregonero">
</p>

<p align="center"><b>English</b> · <a href="README.es.md">Español</a></p>

# Pregonero

*Pregonero*: the town crier who announced the news in the village square.

Pregonero publishes the orders of [Mostro](https://mostro.network) nodes to Telegram
channels, and deletes each message as soon as its order is no longer available (taken,
canceled or expired).

Any channel admin can set it up from Telegram in a few taps: add the bot to the channel,
pick a Mostro node, done. Pregonero only reads Nostr; it needs no keys from the nodes and
no access to their databases.

## Why

For years, the order channels of the [lnp2pBot](https://github.com/lnp2pBot/bot)
communities were where people in many countries found someone to trade bitcoin with.
Pregonero wants to bring those channels back to life, now on top of
[Mostro](https://mostro.network): the same idea of a peer-to-peer order book in your
community's Telegram channel, but with orders living on Nostr instead of inside a single
bot, so no one server holds the market and anyone can run a node, or a Pregonero.

It started from the
[21Mill/scripts-mostro](https://github.com/21Mill/scripts-mostro), and grew into a tool any
community can use.

## The message

Modelled on the one [lnp2pBot](https://github.com/lnp2pBot/bot) used to publish, in Spanish,
English or Portuguese, chosen per channel:

```
⚡️🍊⚡️🧌 Kmbalache
Selling sats
For 50 - 200 EUR 🇪🇺
Receive payment by Bizum, SEPA
Has 35 successful trades
Has been using Mostro for 300 days
#SELLEUR
Rate: market +2%
4.8 ⭐⭐⭐⭐⭐ (35)
:<order id>:

[ Buy satoshis ]
```

- The first line names the node, so readers always see who the order comes from.
- The text speaks as the maker ("Selling sats") and the button as the taker ("Buy
  satoshis"). The button opens that very order in the Mostro web client, ready to be taken.
- `#SELLEUR` / `#BUYEUR` let readers search the channel for exactly what they want.
- "N successful trades" is the maker's number of reviews. Mostro publishes no count of
  completed trades, and a review can only be left after a trade has finished, so the
  figure may fall short but never overstates.

## For channel admins

The public instances are [@mostropregonerobot](https://t.me/mostropregonerobot) and
[@mostronerobot](https://t.me/mostronerobot): use either as is, or
[run your own](#running-your-own-pregonero).

1. Add the bot as an **administrator** of your channel, with the **Post messages** and
   **Delete messages** rights.
2. Open a private chat with the bot and send `/new` (`/nueva` in Spanish, `/nova` in
   Portuguese).
3. Follow the five steps, all with buttons except two answers. Every step has a **Back**
   button that keeps what you already answered:
   1. Get the channel ready (step 1 above).
   2. Which channel: its `@name` or `t.me/…` link, or forward any message from it (the only
      way for a private channel).
   3. Which node: type its `npub`, or pick one the bot already knows.
   4. Which orders: all, sell orders only or buy orders only.
   5. Which language the channel messages use.
4. Confirm. The pending orders show up in the channel within seconds.

`/mine` (`/mis`) lists your channels and lets you remove one; its order messages are
deleted with it.

**⚙️ Settings** in the menu (`/settings`, `/ajustes`) asks which channel, then shows what can
be changed in it:

- **Links**: what to do with the URLs, domains, @usernames and emails that the order's
  maker writes, for instance in the payment methods, so nobody can use the channel to
  spread malicious links. **Allow** leaves them clickable; **As text** (the default) shows
  them as code, which can be read and copied but not tapped; **Hide** puts "(🔗 see the
  app)" in their place. Changing it also updates the orders already posted, in place and
  without notifying anyone.
- **Directory** (hidden by default): **Visible** lists the channel under **🌍 Communities**,
  with its node and the @username of whoever linked it. The channel must be public and
  that person needs a Telegram username.
- **Message language**: the language of the channel's order messages. Changing it also
  translates the orders already posted, in place and without notifying anyone.

**🌍 Communities** in the menu (`/communities`, `/comunidades`), open to anyone, lists the
visible channels in the order they were made visible: node, channel, admin and npub. A
channel drops out on its own while it is private, its admin has no username or is no
longer an admin, or the bot lacks its rights, and comes back once that is fixed. Pregonero
does not verify these communities: check the node's npub before trading.

The order id at the end of every message is always shown as code, so Telegram does not
mistake its digits for a phone number.

The first time you start the bot it introduces itself with its logo and asks for your
language.

If you take the bot's rights away it stops posting in that channel, and carries on by
itself once you give them back. You get a private message either way.

## Running your own Pregonero

### 1. The Telegram bot

Create a bot with [@BotFather](https://t.me/BotFather) and keep its token.

### 2. Configuration

```bash
cp .env.example .env
chmod 600 .env
```

```bash
TELEGRAM_TOKEN=123456:ABC...
```

That is all. Channels and nodes are added by their admins through the bot and kept in
SQLite. Optional variables:

| Variable | Default | |
|---|---|---|
| `PREGONERO_DB` | `pregonero.db` | SQLite database |
| `PREGONERO_RECONCILE_SECS` | `300` | Seconds between reconciliations |
| `MOSTRO_WEB_APP` | `https://app.mostro.network/#/order_link` | Where the order button leads |
| `RUST_LOG` | `pregonero=info,nostr_sdk=warn` | Log level |

### 3. Run

With Docker, using the image GitHub Actions builds from `main`:

```bash
mkdir pregonero && cd pregonero
curl -O https://raw.githubusercontent.com/Forte11Cuba/pregonero/main/compose.yml
echo "TELEGRAM_TOKEN=123456:ABC..." > .env && chmod 600 .env
docker compose pull
docker compose up -d
docker compose logs -f
```

The database lives in the `pregonero-data` volume. To update: `docker compose pull && docker
compose up -d`. The `relays` subcommand runs inside the container:
`docker compose exec pregonero pregonero relays list`.

Or from source:

```bash
cargo build --release
./target/release/pregonero
```

A sample systemd unit is in [`systemd/pregonero.service`](systemd/pregonero.service).

#### DigitalOcean App Platform

App Platform has no persistent disk, so the database is replicated to a DO Spaces bucket
with [Litestream](https://litestream.io): the image restores it on startup and streams
every write back. Without `LITESTREAM_BUCKET` the image runs pregonero directly, so
Docker Compose is unaffected.

Every Pregonero is its own bot, with its own bucket:

1. Fork this repository: App Platform builds from your fork.
2. Create a private Spaces bucket in the panel, and a key restricted to it:
   ```bash
   doctl spaces keys create pregonero-litestream \
     --grants 'bucket=<your-bucket>;permission=readwrite'
   ```
3. In [`.do/app.yaml`](.do/app.yaml), replace the two `CHANGE-ME` values: `github.repo`
   (your fork) and `LITESTREAM_BUCKET` (your bucket). Change `LITESTREAM_REGION` if the
   bucket is not in `nyc3`.
4. `doctl apps create --spec .do/app.yaml`

Then set the secrets `TELEGRAM_TOKEN`, `LITESTREAM_ACCESS_KEY_ID` and
`LITESTREAM_SECRET_ACCESS_KEY` in the app settings. Keep `instance_count` at 1: two
instances would corrupt the replica and compete for Telegram updates. During a deploy
App Platform briefly runs the old and new containers together; the new one waits
`LITESTREAM_HANDOFF_SECS` before restoring so the old one has stopped and flushed by then.

| Variable | Default | |
|---|---|---|
| `LITESTREAM_BUCKET` | (unset, no replication) | Spaces bucket |
| `LITESTREAM_PATH` | `pregonero` | Prefix inside the bucket, one per deployment |
| `LITESTREAM_REGION` | `nyc3` | Spaces region |
| `LITESTREAM_ENDPOINT` | `<region>.digitaloceanspaces.com` | S3 endpoint |
| `LITESTREAM_HANDOFF_SECS` | `60` | Wait before restoring, so the container being replaced can stop and flush first |

### Relays

Pregonero finds nodes, and falls back for them, through a few bootstrap relays. They are
seeded into the database on first start (`relay.mostro.network`, `nos.lol`,
`relay.damus.io`) and from then on the database rules:

```bash
pregonero relays list
pregonero relays add wss://relay.example.com
pregonero relays remove wss://nos.lol
```

Each node's own relays come from the relay list (NIP-65) it publishes, and are looked up
again every six hours.

## How it works

- **One process.** The same program listens to the nodes on Nostr, posts in the channels
  and talks to admins on Telegram. A channel linked through the wizard is picked up on the
  spot: no restart, nothing to edit by hand.
- **Live:** it listens to the order events (kind 38383) of every linked node and publishes
  or deletes as their status changes. Every event's signature and author are checked; the
  relay is not trusted.
- **Reconciliation:** at startup and every `PREGONERO_RECONCILE_SECS`, it compares what is
  published with what the relays say right now and fixes both directions. This covers
  whatever happened while it was stopped, and NIP-40 expirations, which emit no event.
- **If no relay of a node answers, nothing of that node is touched.** "There are no
  orders" and "nobody answered" are different things; confusing them would empty the
  channel on every relay outage. Each node is handled on its own.
- When relays disagree, the newest revision of each order wins, so a lagging relay cannot
  bring back an order another relay already has as canceled.

## Security

- **Who can link a channel:** whoever is an administrator of it at that moment, checked
  with Telegram every time (as lnp2pBot's `isGroupAdmin`). Removing a channel is checked
  the same way, at the moment of removing; button data is never trusted.
- **The bot's own rights** are checked too: a channel where it cannot post and delete is
  never linked, and one where it loses them is paused.
- **Channels are stored by numeric id**, never by `@name`: a renamed channel keeps
  working, a released name cannot be hijacked, and one channel cannot be linked twice.
- **Only public `wss://` relays.** A node's relay list is whatever its operator signed, so
  local and private addresses are refused, wherever they come from.
- **Any node can be linked.** Pregonero does not vouch for nodes; the first line of every
  message names the node so readers know who they are dealing with.
- The token can post in every channel the bot administers. Keep `.env` private.
- What the bot stores about users and channels is in [PRIVACY.md](PRIVACY.md).

## Development

```bash
cargo test
```

The tests include runs against local `nostr-sdk` relays: an empty order book, a relay that
does not answer, a lagging relay that still lists an order another one has canceled, and
node discovery.

## Acknowledgements

Pregonero grew out of the
[21Mill/scripts-mostro](https://github.com/21Mill/scripts-mostro), the management scripts of
a Spanish Mostro node. The message format and the community setup
follow [lnp2pBot](https://github.com/lnp2pBot/bot).

## License

[MIT](LICENSE)
