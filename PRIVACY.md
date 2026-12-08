# Privacy policy

*Español más abajo.*

Pregonero is a Telegram bot that publishes the orders of Mostro nodes in Telegram
channels. This policy covers the public instances,
[@mostropregonerobot](https://t.me/mostropregonerobot) and
[@mostronerobot](https://t.me/mostronerobot), and any instance run with this code
unchanged; whoever runs an instance is responsible for it.

## What is stored

- **Your Telegram user id and the language you chose**, so the bot answers in that
  language.
- **For each channel you link:** the channel's id and title, the Mostro node it shows, which
  orders and in which language, your user id as the one who linked it, and the date.
- **Which message announces which order in which channel**, so it can be deleted when the
  order is no longer available.

Nothing else. The bot does not store the content of your messages, and a wizard you leave
halfway is kept in memory only, never on disk.

## What is public

Order messages are posted in the channels you link, which are as public as you made them.
Their content comes from public Nostr events signed by the Mostro node.

## Who sees it

The data stays on the server that runs the instance and is not shared with anyone. To
check whether you are an administrator of a channel, the bot asks Telegram.

## Removing your data

Remove a channel with `/mine` (`/mis`): its record and its order messages are deleted. To
have your user id and language removed too, contact the operator of the instance.

---

# Política de privacidad

Pregonero es un bot de Telegram que publica las órdenes de nodos Mostro en canales de
Telegram. Esta política se aplica a las instancias públicas,
[@mostropregonerobot](https://t.me/mostropregonerobot) y
[@mostronerobot](https://t.me/mostronerobot), y a cualquier instancia que use
este código sin cambios; quien la opera es responsable de ella.

## Qué se guarda

- **Tu id de usuario de Telegram y el idioma que elegiste**, para que el bot te conteste en
  ese idioma.
- **Por cada canal que vinculas:** su id y su título, el nodo Mostro que muestra, qué
  órdenes y en qué idioma, tu id como quien lo vinculó, y la fecha.
- **Qué mensaje anuncia qué orden en qué canal**, para poder borrarlo cuando la orden deja
  de estar disponible.

Nada más. El bot no guarda el contenido de tus mensajes, y un wizard que dejas a medias se
queda solo en memoria, nunca en disco.

## Qué es público

Los mensajes de órdenes se publican en los canales que vinculas, que son tan públicos como
tú los hayas hecho. Su contenido sale de eventos públicos de Nostr firmados por el nodo
Mostro.

## Quién lo ve

Los datos se quedan en el servidor que corre la instancia y no se comparten con nadie.
Para comprobar si eres administrador de un canal, el bot se lo pregunta a Telegram.

## Borrar tus datos

Quita un canal con `/mis` (`/mine`): se borran su registro y sus mensajes de órdenes. Para
que se borren también tu id y tu idioma, contacta con quien opera la instancia.
