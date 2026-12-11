//! Every text pregonero shows, in Spanish, English and Portuguese.
//!
//! Two sets: `Ui` for the private conversation with the bot (wizard, menus, notices) and
//! `Post` for the order messages published in channels, which follow lnp2pBot's wording
//! (`locales/es.yaml`, `en.yaml` and `pt.yaml` of lnp2pBot/bot). Placeholders are `{name}`
//! and are filled with [`fill`].
//!
//! Portuguese is Brazilian. lnp2pBot's `rate` reads "Avaliar" (to rate someone) where the
//! message means the price rate, so it is "Taxa" here.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    Es,
    En,
    Pt,
}

impl Lang {
    /// In the order they are offered.
    pub const ALL: [Lang; 3] = [Lang::Es, Lang::En, Lang::Pt];

    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "es",
            Lang::En => "en",
            Lang::Pt => "pt",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "es" => Some(Lang::Es),
            "en" => Some(Lang::En),
            "pt" => Some(Lang::Pt),
            _ => None,
        }
    }

    /// From Telegram's `language_code` ("es", "es-419", "pt-br", "en-US"…). English
    /// otherwise.
    pub fn guess(language_code: Option<&str>) -> Self {
        match language_code {
            Some(c) if c.starts_with("es") => Lang::Es,
            Some(c) if c.starts_with("pt") => Lang::Pt,
            _ => Lang::En,
        }
    }

    /// Its own name, with a flag.
    pub fn name(self) -> &'static str {
        match self {
            Lang::Es => "🇪🇸 Español",
            Lang::En => "🇺🇸 English",
            Lang::Pt => "🇵🇹 Português",
        }
    }

    pub fn ui(self) -> &'static Ui {
        match self {
            Lang::Es => &UI_ES,
            Lang::En => &UI_EN,
            Lang::Pt => &UI_PT,
        }
    }

    pub fn post(self) -> &'static Post {
        match self {
            Lang::Es => &POST_ES,
            Lang::En => &POST_EN,
            Lang::Pt => &POST_PT,
        }
    }
}

/// Replaces each `{key}` in `template` with its value.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (key, value) in values {
        out = out.replace(&format!("{{{key}}}"), value);
    }
    out
}

pub struct Ui {
    pub welcome: &'static str,
    pub help: &'static str,
    pub choose_lang: &'static str,
    pub lang_set: &'static str,
    pub btn_new: &'static str,
    pub btn_list: &'static str,
    pub btn_help: &'static str,
    pub btn_lang: &'static str,
    pub btn_version: &'static str,
    pub version: &'static str,
    pub version_notes: &'static str,
    pub version_source: &'static str,
    pub btn_continue: &'static str,
    pub btn_cancel: &'static str,
    pub btn_back: &'static str,
    pub btn_confirm: &'static str,
    pub step_prepare: &'static str,
    pub step_channel: &'static str,
    pub step_node: &'static str,
    pub known_nodes: &'static str,
    pub searching_node: &'static str,
    pub node_chosen: &'static str,
    pub step_side: &'static str,
    pub btn_side_all: &'static str,
    pub btn_side_sell: &'static str,
    pub btn_side_buy: &'static str,
    pub side_all: &'static str,
    pub side_sell: &'static str,
    pub side_buy: &'static str,
    pub step_post_lang: &'static str,
    pub summary: &'static str,
    pub done: &'static str,
    pub published: &'static str,
    pub cancelled: &'static str,
    pub nothing_to_cancel: &'static str,
    pub list_empty: &'static str,
    pub list_header: &'static str,
    pub paused: &'static str,
    pub btn_settings: &'static str,
    pub pick_channel: &'static str,
    pub btn_settings_of: &'static str,
    pub settings: &'static str,
    pub btn_settings_links: &'static str,
    pub btn_settings_directory: &'static str,
    pub settings_links: &'static str,
    pub settings_directory: &'static str,
    pub btn_settings_lang: &'static str,
    pub settings_lang: &'static str,
    pub rewriting: &'static str,
    pub rewritten: &'static str,
    pub rewrite_failed: &'static str,
    pub links_allow: &'static str,
    pub links_text: &'static str,
    pub links_hide: &'static str,
    pub btn_links_allow: &'static str,
    pub btn_links_text: &'static str,
    pub btn_links_hide: &'static str,
    pub dir_hidden: &'static str,
    pub dir_visible: &'static str,
    pub dir_visible_waiting: &'static str,
    pub btn_dir_hidden: &'static str,
    pub btn_dir_visible: &'static str,
    pub err_dir_private_channel: &'static str,
    pub err_dir_no_username: &'static str,
    pub err_dir_owner_no_username: &'static str,
    pub btn_directory: &'static str,
    pub dir_header: &'static str,
    pub dir_empty: &'static str,
    pub dir_page: &'static str,
    pub inspect: &'static str,
    pub btn_remove: &'static str,
    pub confirm_remove: &'static str,
    pub btn_yes_remove: &'static str,
    pub removed: &'static str,
    pub notice_paused: &'static str,
    pub notice_resumed: &'static str,
    pub right_post: &'static str,
    pub right_delete: &'static str,
    pub err_channel_input: &'static str,
    pub err_channel_not_found: &'static str,
    pub err_not_channel: &'static str,
    pub err_user_not_admin: &'static str,
    pub err_bot_not_admin: &'static str,
    pub err_bot_right: &'static str,
    pub err_already_linked: &'static str,
    pub err_bad_npub: &'static str,
    pub err_node_not_found: &'static str,
    pub err_not_allowed: &'static str,
    pub err_generic: &'static str,
    pub err_use_buttons: &'static str,
}

pub struct Post {
    pub selling: &'static str,
    pub buying: &'static str,
    pub selling_amount: &'static str,
    pub buying_amount: &'static str,
    pub for_amount: &'static str,
    pub receive_by: &'static str,
    pub pay_by: &'static str,
    pub trades: &'static str,
    pub age_one: &'static str,
    pub age_many: &'static str,
    pub rate_market: &'static str,
    pub price: &'static str,
    pub btn_buy: &'static str,
    pub btn_sell: &'static str,
    /// In place of a hidden link.
    pub link_hidden: &'static str,
    /// Thousands separator and decimal mark.
    pub thousands: char,
    pub decimal: char,
}

static POST_ES: Post = Post {
    selling: "Vendiendo sats",
    buying: "Comprando sats",
    selling_amount: "Vendiendo {amount} sats",
    buying_amount: "Comprando {amount} sats",
    for_amount: "Por {amount}",
    receive_by: "Recibo pago por {methods}",
    pay_by: "Pago por {methods}",
    trades: "Tiene {n} operaciones exitosas",
    age_one: "Usa Mostro hace 1 día",
    age_many: "Usa Mostro hace {n} días",
    rate_market: "Tasa: mercado",
    price: "Precio",
    btn_buy: "Comprar satoshis",
    btn_sell: "Vender satoshis",
    link_hidden: "(🔗 ver en la app)",
    thousands: '.',
    decimal: ',',
};

static POST_EN: Post = Post {
    selling: "Selling sats",
    buying: "Buying sats",
    selling_amount: "Selling {amount} sats",
    buying_amount: "Buying {amount} sats",
    for_amount: "For {amount}",
    receive_by: "Receive payment by {methods}",
    pay_by: "Pay by {methods}",
    trades: "Has {n} successful trades",
    age_one: "Has been using Mostro for 1 day",
    age_many: "Has been using Mostro for {n} days",
    rate_market: "Rate: market",
    price: "Price",
    btn_buy: "Buy satoshis",
    btn_sell: "Sell satoshis",
    link_hidden: "(🔗 see the app)",
    thousands: ',',
    decimal: '.',
};

static POST_PT: Post = Post {
    selling: "Vendendo sats",
    buying: "Comprando sats",
    selling_amount: "Vendendo {amount} sats",
    buying_amount: "Comprando {amount} sats",
    for_amount: "Por {amount}",
    receive_by: "Receber pagamento por {methods}",
    pay_by: "Pagar por {methods}",
    trades: "Tem {n} negociações de sucesso",
    age_one: "Usa o Mostro há 1 dia",
    age_many: "Usa o Mostro há {n} dias",
    rate_market: "Taxa: mercado",
    price: "Preço",
    btn_buy: "Compre satoshis",
    btn_sell: "Venda satoshis",
    link_hidden: "(🔗 veja no app)",
    thousands: '.',
    decimal: ',',
};

static UI_ES: Ui = Ui {
    welcome: "¡Hola! Soy Pregonero 🔔🧌\n\n\
        Publico las órdenes de un nodo Mostro en tu canal de Telegram y las borro en cuanto \
        dejan de estar disponibles.\n\n\
        ¿Qué quieres hacer?",
    help: "Cómo funciona\n\n\
        1. Añade a @{bot} como administrador de tu canal, con los permisos «Publicar \
        mensajes» y «Eliminar mensajes».\n\
        2. Pulsa «Añadir canal» y sigue los pasos.\n\
        3. Listo: las órdenes del nodo aparecerán en tu canal y se borrarán solas cuando se \
        tomen, se cancelen o caduquen.\n\n\
        Si me quitas los permisos dejo de publicar, y sigo solo cuando me los devuelves.\n\n\
        Comandos\n\
        /nueva – añadir un canal\n\
        /mis – ver tus canales\n\
        /ajustes – configurar un canal\n\
        /comunidades – ver las comunidades\n\
        /idioma – cambiar el idioma\n\
        /version – ver la versión del bot\n\
        /cancelar – cancelar lo que estés haciendo\n\
        /ayuda – esta ayuda",
    choose_lang: "Elige el idioma · Choose your language · Escolha o idioma",
    lang_set: "Hablaremos en español.",
    btn_new: "➕ Añadir canal",
    btn_list: "📋 Mis canales",
    btn_help: "❓ Ayuda",
    btn_lang: "🌐 Idioma",
    btn_version: "ℹ️ Versión",
    version: "🔔🧌 Pregonero v{version}",
    version_notes: "📝 Novedades de esta versión",
    version_source: "💻 Código fuente",
    btn_continue: "Continuar ▶️",
    btn_cancel: "✖️ Cancelar",
    btn_back: "◀️ Atrás",
    btn_confirm: "✅ Confirmar",
    step_prepare: "Paso 1 de 5 · Prepara tu canal\n\n\
        Añade a @{bot} como administrador de tu canal con estos permisos:\n\
        • Publicar mensajes\n\
        • Eliminar mensajes\n\n\
        Cuando esté hecho, pulsa «Continuar».",
    step_channel: "Paso 2 de 5 · ¿Qué canal?\n\n\
        Envíame su @nombre o su enlace t.me/…, o reenvíame cualquier mensaje del canal \
        (si es privado, esta es la única forma).",
    step_node: "Paso 3 de 5 · ¿Qué nodo Mostro?\n\n\
        Escribe el npub del nodo cuyas órdenes quieres publicar.",
    known_nodes: "O elige uno que ya conozco:",
    searching_node: "Buscando el nodo en Nostr…",
    node_chosen: "Nodo: {node}",
    step_side: "Paso 4 de 5 · ¿Qué órdenes publico en {channel}?",
    btn_side_all: "Todas",
    btn_side_sell: "Solo ventas",
    btn_side_buy: "Solo compras",
    side_all: "todas",
    side_sell: "solo ventas",
    side_buy: "solo compras",
    step_post_lang: "Paso 5 de 5 · ¿En qué idioma salen los mensajes en el canal?",
    summary: "Revisa y confirma\n\n\
        Canal: {channel}\n\
        Nodo: {node}\n\
        Órdenes: {side}\n\
        Idioma: {lang}",
    done: "¡Listo! {channel} ya está vinculado. Publicando las órdenes pendientes…",
    published: "{channel}: {n} órdenes publicadas.",
    cancelled: "Cancelado.",
    nothing_to_cancel: "No hay nada que cancelar.",
    list_empty: "Todavía no tienes canales. Usa /nueva para añadir uno.",
    list_header: "Tus canales",
    paused: "pausado, me faltan permisos",
    btn_settings: "⚙️ Ajustes",
    pick_channel: "Ajustes\n\n¿Qué canal quieres configurar?",
    btn_settings_of: "📢 {channel}",
    settings: "Ajustes de {channel}\n\n\
        Nodo: {node}\n\
        Órdenes: {side}\n\
        Idioma: {lang}\n\n\
        ¿Qué quieres cambiar?",
    btn_settings_links: "🔗 Enlaces: {links}",
    btn_settings_directory: "🌍 Directorio: {directory}",
    btn_settings_lang: "🌐 Idioma de los mensajes: {lang}",
    settings_lang: "🌐 Idioma de los mensajes en {channel}: {lang}\n\n\
        Al cambiarlo también traduzco las órdenes que ya están publicadas: se quedan en su \
        sitio y no avisan a nadie.",
    rewriting: "⏳ Actualizando las órdenes publicadas…",
    rewritten: "✅ {n} órdenes actualizadas.",
    rewrite_failed: "⚠️ No pude consultar las órdenes en Nostr: las ya publicadas siguen como \
        estaban. Las nuevas salen con el cambio.",
    settings_links: "🔗 Enlaces en {channel}: {links}\n\n\
        Son las URLs, @usuarios y emails que escribe quien crea la orden, por ejemplo en los \
        métodos de pago, y pueden llevar a estafas.\n\
        • Permitir: se pueden pulsar.\n\
        • Como texto: se leen, pero no se pueden pulsar.\n\
        • Ocultar: en su lugar sale «ver en la app».\n\
        Al cambiarlo también actualizo las órdenes que ya están publicadas: se quedan en su \
        sitio y no avisan a nadie.",
    settings_directory: "🌍 Directorio para {channel}: {directory}\n\n\
        Visible pone tu canal, tu @usuario y el nodo en «Comunidades», a la vista de \
        cualquiera. El canal tiene que ser público y tú necesitas un nombre de usuario en \
        Telegram.",
    links_allow: "se pueden pulsar",
    links_text: "como texto",
    links_hide: "ocultos",
    btn_links_allow: "Permitir",
    btn_links_text: "Como texto",
    btn_links_hide: "Ocultar",
    dir_hidden: "oculto",
    dir_visible: "visible",
    dir_visible_waiting: "visible, pero ahora no sale: el canal dejó de ser público, \
        quien lo añadió no tiene @usuario o me faltan permisos",
    btn_dir_hidden: "Oculto",
    btn_dir_visible: "Visible",
    err_dir_private_channel: "{channel} es privado. Solo los canales públicos (con @nombre) \
        pueden salir en el directorio.",
    err_dir_no_username: "Para salir en el directorio necesitas un nombre de usuario en \
        Telegram (Ajustes → Nombre de usuario). Ponlo y vuelve a pulsar «Visible».",
    err_dir_owner_no_username: "El directorio muestra a quien añadió {channel}, y esa \
        persona ya no es administradora o no tiene nombre de usuario en Telegram.",
    btn_directory: "🌍 Comunidades",
    dir_header: "Comunidades que usan Pregonero\n\n\
        Canales que sus admins han hecho visibles, por orden de llegada. Pregonero no los \
        verifica: comprueba el npub del nodo antes de operar.",
    dir_empty: "Todavía no hay comunidades en el directorio.",
    dir_page: "Página {n} de {total}",
    inspect: "🔍 Ver en Nostr Inspect",
    btn_remove: "🗑 Quitar {channel}",
    confirm_remove: "¿Quitar {channel}? Borraré los mensajes de órdenes que haya publicado allí.",
    btn_yes_remove: "Sí, quitar",
    removed: "{channel} quitado.",
    notice_paused: "He perdido los permisos en {channel}, así que dejo de publicar ahí. \
        Cuando me los devuelvas, sigo solo.",
    notice_resumed: "Vuelvo a tener permisos en {channel}: sigo publicando.",
    right_post: "Publicar mensajes",
    right_delete: "Eliminar mensajes",
    err_channel_input: "No reconozco ese canal. Envíame su @nombre o su enlace t.me/…, o reenvíame un mensaje suyo.",
    err_channel_not_found: "No encuentro ese canal. Si es privado, reenvíame un mensaje suyo.",
    err_not_channel: "Eso no es un canal ni un grupo.",
    err_user_not_admin: "Tienes que ser administrador de {channel} para vincularlo.",
    err_bot_not_admin: "No soy administrador de {channel}. Añádeme como administrador y vuelve a enviármelo.",
    err_bot_right: "Me falta el permiso «{right}» en {channel}. Dámelo y vuelve a enviármelo.",
    err_already_linked: "{channel} ya está vinculado a Pregonero.",
    err_bad_npub: "Eso no es un npub válido.",
    err_node_not_found: "No encuentro ese nodo Mostro en Nostr. Comprueba el npub.",
    err_not_allowed: "Solo un administrador de {channel} puede hacer eso.",
    err_generic: "Algo ha fallado. Inténtalo de nuevo.",
    err_use_buttons: "Usa los botones de arriba, o /cancelar.",
};

static UI_EN: Ui = Ui {
    welcome: "Hi! I'm Pregonero 🔔🧌\n\n\
        I publish the orders of a Mostro node in your Telegram channel and delete them as \
        soon as they are no longer available.\n\n\
        What would you like to do?",
    help: "How it works\n\n\
        1. Add @{bot} as an administrator of your channel, with the \"Post messages\" and \
        \"Delete messages\" rights.\n\
        2. Tap \"Add channel\" and follow the steps.\n\
        3. Done: the node's orders show up in your channel and are deleted on their own when \
        they are taken, canceled or expire.\n\n\
        If you take my rights away I stop posting, and carry on by myself once you give them \
        back.\n\n\
        Commands\n\
        /new – add a channel\n\
        /mine – see your channels\n\
        /settings – configure a channel\n\
        /communities – see the communities\n\
        /language – change the language\n\
        /version – see the bot's version\n\
        /cancel – cancel what you are doing\n\
        /help – this help",
    choose_lang: "Elige el idioma · Choose your language · Escolha o idioma",
    lang_set: "We'll talk in English.",
    btn_new: "➕ Add channel",
    btn_list: "📋 My channels",
    btn_help: "❓ Help",
    btn_lang: "🌐 Language",
    btn_version: "ℹ️ Version",
    version: "🔔🧌 Pregonero v{version}",
    version_notes: "📝 What's new in this version",
    version_source: "💻 Source code",
    btn_continue: "Continue ▶️",
    btn_cancel: "✖️ Cancel",
    btn_back: "◀️ Back",
    btn_confirm: "✅ Confirm",
    step_prepare: "Step 1 of 5 · Get your channel ready\n\n\
        Add @{bot} as an administrator of your channel with these rights:\n\
        • Post messages\n\
        • Delete messages\n\n\
        Once done, tap \"Continue\".",
    step_channel: "Step 2 of 5 · Which channel?\n\n\
        Send me its @name or its t.me/… link, or forward me any message from the channel \
        (the only way if it is private).",
    step_node: "Step 3 of 5 · Which Mostro node?\n\n\
        Type the npub of the node whose orders you want to publish.",
    known_nodes: "Or pick one I already know:",
    searching_node: "Looking for the node on Nostr…",
    node_chosen: "Node: {node}",
    step_side: "Step 4 of 5 · Which orders should I post in {channel}?",
    btn_side_all: "All",
    btn_side_sell: "Sell orders only",
    btn_side_buy: "Buy orders only",
    side_all: "all",
    side_sell: "sell orders only",
    side_buy: "buy orders only",
    step_post_lang: "Step 5 of 5 · Which language should the channel messages use?",
    summary: "Check and confirm\n\n\
        Channel: {channel}\n\
        Node: {node}\n\
        Orders: {side}\n\
        Language: {lang}",
    done: "Done! {channel} is now linked. Publishing the pending orders…",
    published: "{channel}: {n} orders published.",
    cancelled: "Cancelled.",
    nothing_to_cancel: "There is nothing to cancel.",
    list_empty: "You have no channels yet. Use /new to add one.",
    list_header: "Your channels",
    paused: "paused, I'm missing rights",
    btn_settings: "⚙️ Settings",
    pick_channel: "Settings\n\nWhich channel do you want to configure?",
    btn_settings_of: "📢 {channel}",
    settings: "Settings for {channel}\n\n\
        Node: {node}\n\
        Orders: {side}\n\
        Language: {lang}\n\n\
        What would you like to change?",
    btn_settings_links: "🔗 Links: {links}",
    btn_settings_directory: "🌍 Directory: {directory}",
    btn_settings_lang: "🌐 Message language: {lang}",
    settings_lang: "🌐 Message language in {channel}: {lang}\n\n\
        Changing it also translates the orders already posted: they keep their place and \
        notify nobody.",
    rewriting: "⏳ Updating the posted orders…",
    rewritten: "✅ {n} orders updated.",
    rewrite_failed: "⚠️ I couldn't fetch the orders from Nostr: those already posted stay as \
        they were. New ones come out with the change.",
    settings_links: "🔗 Links in {channel}: {links}\n\n\
        These are the URLs, @usernames and emails the order's maker writes, in the payment \
        methods for instance, and they can lead to scams.\n\
        • Allow: they can be tapped.\n\
        • As text: they can be read but not tapped.\n\
        • Hide: \"see the app\" is shown instead.\n\
        Changing it also updates the orders already posted: they keep their place and notify \
        nobody.",
    settings_directory: "🌍 Directory for {channel}: {directory}\n\n\
        Visible puts your channel, your @username and the node in \"Communities\", for anyone \
        to see. The channel must be public and you need a Telegram username.",
    links_allow: "can be tapped",
    links_text: "as text",
    links_hide: "hidden",
    btn_links_allow: "Allow",
    btn_links_text: "As text",
    btn_links_hide: "Hide",
    dir_hidden: "hidden",
    dir_visible: "visible",
    dir_visible_waiting: "visible, but not showing now: the channel is no longer public, \
        whoever linked it has no @username, or I'm missing rights",
    btn_dir_hidden: "Hidden",
    btn_dir_visible: "Visible",
    err_dir_private_channel: "{channel} is private. Only public channels (with an @name) \
        can be in the directory.",
    err_dir_no_username: "To be in the directory you need a Telegram username (Settings → \
        Username). Set one and tap \"Visible\" again.",
    err_dir_owner_no_username: "The directory shows whoever linked {channel}, and that \
        person is no longer an administrator or has no Telegram username.",
    btn_directory: "🌍 Communities",
    dir_header: "Communities using Pregonero\n\n\
        Channels their admins have made visible, in order of arrival. Pregonero does not \
        verify them: check the node's npub before trading.",
    dir_empty: "There are no communities in the directory yet.",
    dir_page: "Page {n} of {total}",
    inspect: "🔍 View on Nostr Inspect",
    btn_remove: "🗑 Remove {channel}",
    confirm_remove: "Remove {channel}? I'll delete the order messages I posted there.",
    btn_yes_remove: "Yes, remove",
    removed: "{channel} removed.",
    notice_paused: "I lost my rights in {channel}, so I've stopped posting there. Give them \
        back and I'll carry on by myself.",
    notice_resumed: "I have my rights back in {channel}: posting again.",
    right_post: "Post messages",
    right_delete: "Delete messages",
    err_channel_input: "I don't recognise that channel. Send me its @name or t.me/… link, or forward me one of its messages.",
    err_channel_not_found: "I can't find that channel. If it is private, forward me one of its messages.",
    err_not_channel: "That is neither a channel nor a group.",
    err_user_not_admin: "You must be an administrator of {channel} to link it.",
    err_bot_not_admin: "I'm not an administrator of {channel}. Add me as one and send it again.",
    err_bot_right: "I'm missing the \"{right}\" right in {channel}. Grant it and send it again.",
    err_already_linked: "{channel} is already linked to Pregonero.",
    err_bad_npub: "That is not a valid npub.",
    err_node_not_found: "I can't find that Mostro node on Nostr. Check the npub.",
    err_not_allowed: "Only an administrator of {channel} can do that.",
    err_generic: "Something went wrong. Please try again.",
    err_use_buttons: "Use the buttons above, or /cancel.",
};

static UI_PT: Ui = Ui {
    welcome: "Olá! Eu sou o Pregonero 🔔🧌\n\n\
        Publico as ordens de um nó Mostro no seu canal do Telegram e as apago assim que \
        deixam de estar disponíveis.\n\n\
        O que você quer fazer?",
    help: "Como funciona\n\n\
        1. Adicione @{bot} como administrador do seu canal, com as permissões «Publicar \
        mensagens» e «Apagar mensagens».\n\
        2. Toque em «Adicionar canal» e siga os passos.\n\
        3. Pronto: as ordens do nó aparecerão no seu canal e serão apagadas sozinhas quando \
        forem aceitas, canceladas ou expirarem.\n\n\
        Se você tirar minhas permissões, paro de publicar, e volto sozinho quando você as \
        devolver.\n\n\
        Comandos\n\
        /nova – adicionar um canal\n\
        /meus – ver seus canais\n\
        /ajustes – configurar um canal\n\
        /comunidades – ver as comunidades\n\
        /idioma – mudar o idioma\n\
        /version – ver a versão do bot\n\
        /cancelar – cancelar o que você estiver fazendo\n\
        /ajuda – esta ajuda",
    choose_lang: "Elige el idioma · Choose your language · Escolha o idioma",
    lang_set: "Vamos conversar em português.",
    btn_new: "➕ Adicionar canal",
    btn_list: "📋 Meus canais",
    btn_help: "❓ Ajuda",
    btn_lang: "🌐 Idioma",
    btn_version: "ℹ️ Versão",
    version: "🔔🧌 Pregonero v{version}",
    version_notes: "📝 Novidades desta versão",
    version_source: "💻 Código-fonte",
    btn_continue: "Continuar ▶️",
    btn_cancel: "✖️ Cancelar",
    btn_back: "◀️ Voltar",
    btn_confirm: "✅ Confirmar",
    step_prepare: "Passo 1 de 5 · Prepare seu canal\n\n\
        Adicione @{bot} como administrador do seu canal com estas permissões:\n\
        • Publicar mensagens\n\
        • Apagar mensagens\n\n\
        Quando estiver pronto, toque em «Continuar».",
    step_channel: "Passo 2 de 5 · Qual canal?\n\n\
        Envie o @nome ou o link t.me/… dele, ou encaminhe qualquer mensagem do canal \
        (se for privado, esta é a única forma).",
    step_node: "Passo 3 de 5 · Qual nó Mostro?\n\n\
        Escreva o npub do nó cujas ordens você quer publicar.",
    known_nodes: "Ou escolha um que eu já conheço:",
    searching_node: "Procurando o nó no Nostr…",
    node_chosen: "Nó: {node}",
    step_side: "Passo 4 de 5 · Quais ordens publico em {channel}?",
    btn_side_all: "Todas",
    btn_side_sell: "Só vendas",
    btn_side_buy: "Só compras",
    side_all: "todas",
    side_sell: "só vendas",
    side_buy: "só compras",
    step_post_lang: "Passo 5 de 5 · Em que idioma saem as mensagens no canal?",
    summary: "Revise e confirme\n\n\
        Canal: {channel}\n\
        Nó: {node}\n\
        Ordens: {side}\n\
        Idioma: {lang}",
    done: "Pronto! {channel} já está vinculado. Publicando as ordens pendentes…",
    published: "{channel}: {n} ordens publicadas.",
    cancelled: "Cancelado.",
    nothing_to_cancel: "Não há nada para cancelar.",
    list_empty: "Você ainda não tem canais. Use /nova para adicionar um.",
    list_header: "Seus canais",
    paused: "pausado, faltam permissões",
    btn_settings: "⚙️ Ajustes",
    pick_channel: "Ajustes\n\nQual canal você quer configurar?",
    btn_settings_of: "📢 {channel}",
    settings: "Ajustes de {channel}\n\n\
        Nó: {node}\n\
        Ordens: {side}\n\
        Idioma: {lang}\n\n\
        O que você quer mudar?",
    btn_settings_links: "🔗 Links: {links}",
    btn_settings_directory: "🌍 Diretório: {directory}",
    btn_settings_lang: "🌐 Idioma das mensagens: {lang}",
    settings_lang: "🌐 Idioma das mensagens em {channel}: {lang}\n\n\
        Ao mudá-lo, também traduzo as ordens já publicadas: elas ficam no mesmo lugar e não \
        notificam ninguém.",
    rewriting: "⏳ Atualizando as ordens publicadas…",
    rewritten: "✅ {n} ordens atualizadas.",
    rewrite_failed: "⚠️ Não consegui consultar as ordens no Nostr: as já publicadas \
        continuam como estavam. As novas saem com a mudança.",
    settings_links: "🔗 Links em {channel}: {links}\n\n\
        São as URLs, @usuários e e-mails que quem cria a ordem escreve, por exemplo nos \
        métodos de pagamento, e podem levar a golpes.\n\
        • Permitir: podem ser tocados.\n\
        • Como texto: podem ser lidos, mas não tocados.\n\
        • Ocultar: no lugar aparece «veja no app».\n\
        Ao mudá-lo, também atualizo as ordens já publicadas: elas ficam no mesmo lugar e não \
        notificam ninguém.",
    settings_directory: "🌍 Diretório para {channel}: {directory}\n\n\
        Visível coloca seu canal, seu @usuário e o nó em «Comunidades», à vista de \
        qualquer pessoa. O canal precisa ser público e você precisa de um nome de usuário no \
        Telegram.",
    links_allow: "podem ser tocados",
    links_text: "como texto",
    links_hide: "ocultos",
    btn_links_allow: "Permitir",
    btn_links_text: "Como texto",
    btn_links_hide: "Ocultar",
    dir_hidden: "oculto",
    dir_visible: "visível",
    dir_visible_waiting: "visível, mas agora não aparece: o canal deixou de ser público, \
        quem o adicionou não tem @usuário ou me faltam permissões",
    btn_dir_hidden: "Oculto",
    btn_dir_visible: "Visível",
    err_dir_private_channel: "{channel} é privado. Só canais públicos (com @nome) podem \
        aparecer no diretório.",
    err_dir_no_username: "Para aparecer no diretório você precisa de um nome de usuário no \
        Telegram (Configurações → Nome de usuário). Defina um e toque em «Visível» de novo.",
    err_dir_owner_no_username: "O diretório mostra quem adicionou {channel}, e essa pessoa \
        não é mais administradora ou não tem nome de usuário no Telegram.",
    btn_directory: "🌍 Comunidades",
    dir_header: "Comunidades que usam o Pregonero\n\n\
        Canais que seus admins tornaram visíveis, por ordem de chegada. O Pregonero não os \
        verifica: confira o npub do nó antes de negociar.",
    dir_empty: "Ainda não há comunidades no diretório.",
    dir_page: "Página {n} de {total}",
    inspect: "🔍 Ver no Nostr Inspect",
    btn_remove: "🗑 Remover {channel}",
    confirm_remove: "Remover {channel}? Vou apagar as mensagens de ordens que publiquei lá.",
    btn_yes_remove: "Sim, remover",
    removed: "{channel} removido.",
    notice_paused: "Perdi as permissões em {channel}, então parei de publicar lá. \
        Quando você as devolver, continuo sozinho.",
    notice_resumed: "Tenho de novo as permissões em {channel}: continuo publicando.",
    right_post: "Publicar mensagens",
    right_delete: "Apagar mensagens",
    err_channel_input: "Não reconheço esse canal. Envie o @nome ou o link t.me/… dele, ou encaminhe uma mensagem dele.",
    err_channel_not_found: "Não encontro esse canal. Se for privado, encaminhe uma mensagem dele.",
    err_not_channel: "Isso não é um canal nem um grupo.",
    err_user_not_admin: "Você precisa ser administrador de {channel} para vinculá-lo.",
    err_bot_not_admin: "Não sou administrador de {channel}. Me adicione como administrador e envie de novo.",
    err_bot_right: "Falta a permissão «{right}» em {channel}. Me dê e envie de novo.",
    err_already_linked: "{channel} já está vinculado ao Pregonero.",
    err_bad_npub: "Isso não é um npub válido.",
    err_node_not_found: "Não encontro esse nó Mostro no Nostr. Confira o npub.",
    err_not_allowed: "Só um administrador de {channel} pode fazer isso.",
    err_generic: "Algo deu errado. Tente de novo.",
    err_use_buttons: "Use os botões acima, ou /cancelar.",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_replaces_every_placeholder() {
        assert_eq!(
            fill("{a} y {b} y {a}", &[("a", "1"), ("b", "2")]),
            "1 y 2 y 1"
        );
    }

    #[test]
    fn every_language_has_a_code() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
    }

    #[test]
    fn guess_from_telegram() {
        assert_eq!(Lang::guess(Some("es-419")), Lang::Es);
        assert_eq!(Lang::guess(Some("pt-br")), Lang::Pt);
        assert_eq!(Lang::guess(Some("fr")), Lang::En);
        assert_eq!(Lang::guess(None), Lang::En);
    }
}
