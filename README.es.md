<p align="center">
  <img src="logo/pregonero-256.png" width="128" alt="Pregonero">
</p>

<p align="center"><a href="README.md">English</a> · <b>Español</b></p>

# Pregonero

*Pregonero*: el que anunciaba las noticias en la plaza del pueblo.

Pregonero publica las órdenes de nodos [Mostro](https://mostro.network) en canales de
Telegram, y borra cada mensaje en cuanto su orden deja de estar disponible (tomada,
cancelada o caducada).

Cualquier admin de un canal lo configura desde Telegram en unos pocos toques: añade el bot
al canal, elige un nodo Mostro y listo. Pregonero solo lee Nostr: no necesita claves de los
nodos ni acceso a sus bases de datos.

## Por qué

Durante años, los canales de órdenes de las comunidades de
[lnp2pBot](https://github.com/lnp2pBot/bot) fueron el sitio donde gente de muchos países
encontraba con quién intercambiar bitcoin. Pregonero quiere devolverles la vida, ahora sobre
[Mostro](https://mostro.network): la misma idea de un libro de órdenes P2P en el canal de
Telegram de tu comunidad, pero con las órdenes viviendo en Nostr y no dentro de un solo bot.
Así ningún servidor es dueño del mercado, y cualquiera puede correr un nodo, o un Pregonero.

Empezó a partir del proyecto
[21Mill/scripts-mostro](https://github.com/21Mill/scripts-mostro), y creció hasta ser una
herramienta que cualquier comunidad puede usar.

## El mensaje

Basado en el que publicaba [lnp2pBot](https://github.com/lnp2pBot/bot), en español, inglés o
portugués, a elegir para cada canal:

```
⚡️🍊⚡️🧌 Kmbalache
Vendiendo sats
Por 50 - 200 EUR 🇪🇺
Recibo pago por Bizum, SEPA
Tiene 35 operaciones exitosas
Usa Mostro hace 300 días
#SELLEUR
Tasa: mercado +2%
4.8 ⭐⭐⭐⭐⭐ (35)
:<id de la orden>:

[ Comprar satoshis ]
```

- La primera línea dice el nodo, para que quien lee sepa siempre de dónde viene la orden.
- El texto habla como quien creó la orden ("Vendiendo sats") y el botón como quien la toma
  ("Comprar satoshis"). El botón abre esa misma orden en el cliente web de Mostro, lista para
  tomar.
- `#SELLEUR` / `#BUYEUR` permiten buscar en el canal exactamente lo que se quiere.
- "N operaciones exitosas" es el número de valoraciones de quien creó la orden. Mostro no
  publica cuántas operaciones ha completado cada persona, y solo se puede valorar a alguien
  al terminar una operación, así que la cifra puede quedarse corta pero nunca exagera.

## Para admins de canales

Las instancias públicas son [@mostropregonerobot](https://t.me/mostropregonerobot) y
[@mostronerobot](https://t.me/mostronerobot): usa cualquiera tal cual, o
[corre la tuya](#correr-tu-propio-pregonero).

1. Añade el bot como **administrador** de tu canal, con los permisos **Publicar mensajes**
   y **Eliminar mensajes**.
2. Abre un chat privado con el bot y envía `/nueva` (`/new` en inglés, `/nova` en
   portugués).
3. Sigue los cinco pasos, todos con botones salvo dos respuestas. Cada paso tiene un botón
   **Atrás** que conserva lo que ya respondiste:
   1. Prepara el canal (el punto 1 de arriba).
   2. Qué canal: su `@nombre` o su enlace `t.me/…`, o reenvía cualquier mensaje suyo (la
      única forma si es privado).
   3. Qué nodo: escribe su `npub`, o elige uno que el bot ya conozca.
   4. Qué órdenes: todas, solo ventas o solo compras.
   5. En qué idioma salen los mensajes en el canal.
4. Confirma. Las órdenes pendientes aparecen en el canal en unos segundos.

`/mis` (`/mine`) muestra tus canales y te deja quitar uno; con él se borran sus mensajes de
órdenes.

**⚙️ Ajustes** en el menú (`/ajustes`, `/settings`) pregunta qué canal y muestra lo que se
puede cambiar en él:

- **Enlaces**: qué hacer con las URLs, dominios, @usuarios y emails que escriba quien crea
  la orden, por ejemplo en los métodos de pago, para que nadie use el canal para difundir
  enlaces maliciosos. **Permitir** los deja pulsables; **Como texto** (por defecto) los
  muestra como código, que se lee y se copia pero no se pulsa; **Ocultar** pone
  «(🔗 ver en la app)» en su lugar. Al cambiarlo también se actualizan las órdenes ya
  publicadas, en su sitio y sin avisar a nadie.
- **Directorio** (oculto por defecto): **Visible** pone el canal en **🌍 Comunidades**, con
  su nodo y el @usuario de quien lo añadió. El canal tiene que ser público y esa persona
  necesita un nombre de usuario en Telegram.
- **Idioma de los mensajes**: en qué idioma salen las órdenes en el canal. Al cambiarlo
  también se traducen las ya publicadas, en su sitio y sin avisar a nadie.

**🌍 Comunidades** en el menú (`/comunidades`, `/communities`), abierto a cualquiera,
muestra los canales visibles por orden de llegada: nodo, canal, admin y npub. Un canal sale
solo de la lista mientras sea privado, su admin no tenga nombre de usuario o haya dejado de
ser admin, o el bot no tenga permisos, y vuelve cuando se arregla. Pregonero no verifica
estas comunidades: comprueba el npub del nodo antes de operar.

El id de la orden, al final de cada mensaje, sale siempre como código, para que Telegram no
confunda sus cifras con un número de teléfono.

La primera vez que inicias el bot, se presenta con su logo y te pregunta el idioma.

Si le quitas los permisos al bot, deja de publicar en ese canal, y sigue solo en cuanto se
los devuelves. En los dos casos te avisa por privado.

## Correr tu propio Pregonero

### 1. El bot de Telegram

Crea un bot con [@BotFather](https://t.me/BotFather) y guarda su token.

### 2. Configuración

```bash
cp .env.example .env
chmod 600 .env
```

```bash
TELEGRAM_TOKEN=123456:ABC...
```

Eso es todo. Los canales y los nodos los añaden sus admins a través del bot y se guardan en
SQLite. Variables opcionales:

| Variable | Por defecto | |
|---|---|---|
| `PREGONERO_DB` | `pregonero.db` | Base de datos SQLite |
| `PREGONERO_RECONCILE_SECS` | `300` | Segundos entre reconciliaciones |
| `MOSTRO_WEB_APP` | `https://mostro.network/app/#/order_link` | Adónde lleva el botón de la orden |
| `RUST_LOG` | `pregonero=info,nostr_sdk=warn` | Nivel de log |

### 3. Arrancar

Con Docker, usando la imagen que GitHub Actions construye desde `main`:

```bash
mkdir pregonero && cd pregonero
curl -O https://raw.githubusercontent.com/Forte11Cuba/pregonero/main/compose.yml
echo "TELEGRAM_TOKEN=123456:ABC..." > .env && chmod 600 .env
docker compose pull
docker compose up -d
docker compose logs -f
```

La base de datos vive en el volumen `pregonero-data`. Para actualizar: `docker compose pull
&& docker compose up -d`. El subcomando `relays` se ejecuta dentro del contenedor:
`docker compose exec pregonero pregonero relays list`.

O desde el código:

```bash
cargo build --release
./target/release/pregonero
```

Hay una unidad de systemd de ejemplo en
[`systemd/pregonero.service`](systemd/pregonero.service).

#### DigitalOcean App Platform

App Platform no tiene disco persistente, así que la base de datos se replica a un bucket
de DO Spaces con [Litestream](https://litestream.io): la imagen la restaura al arrancar y
envía cada escritura de vuelta. Sin `LITESTREAM_BUCKET` la imagen arranca pregonero
directamente, así que Docker Compose no cambia.

Cada Pregonero es su propio bot, con su propio bucket:

1. Haz un fork de este repositorio: App Platform construye desde tu fork.
2. Crea un bucket privado de Spaces en el panel y una key limitada a él:
   ```bash
   doctl spaces keys create pregonero-litestream \
     --grants 'bucket=<tu-bucket>;permission=readwrite'
   ```
3. En [`.do/app.yaml`](.do/app.yaml), reemplaza los dos valores `CHANGE-ME`: `github.repo`
   (tu fork) y `LITESTREAM_BUCKET` (tu bucket). Cambia `LITESTREAM_REGION` si el bucket
   no está en `nyc3`.
4. `doctl apps create --spec .do/app.yaml`

Después define los secretos `TELEGRAM_TOKEN`, `LITESTREAM_ACCESS_KEY_ID` y
`LITESTREAM_SECRET_ACCESS_KEY` en la configuración de la app. Deja `instance_count` en 1:
dos instancias corromperían la réplica y competirían por las actualizaciones de Telegram.
Durante un deploy App Platform corre brevemente el contenedor viejo y el nuevo a la vez; el
nuevo espera `LITESTREAM_HANDOFF_SECS` antes de restaurar para que el viejo ya se haya
detenido y vaciado.

| Variable | Por defecto | |
|---|---|---|
| `LITESTREAM_BUCKET` | (sin definir, sin réplica) | Bucket de Spaces |
| `LITESTREAM_PATH` | `pregonero` | Prefijo dentro del bucket, uno por despliegue |
| `LITESTREAM_REGION` | `nyc3` | Región de Spaces |
| `LITESTREAM_ENDPOINT` | `<región>.digitaloceanspaces.com` | Endpoint S3 |
| `LITESTREAM_HANDOFF_SECS` | `60` | Espera antes de restaurar, para que el contenedor reemplazado se detenga y vacíe primero |

### Relays

Pregonero encuentra los nodos, y los usa como respaldo, a través de unos pocos relays
básicos. Se cargan en la base de datos la primera vez que arranca (`relay.mostro.network`,
`nos.lol`, `relay.damus.io`) y a partir de ahí manda la base de datos:

```bash
pregonero relays list
pregonero relays add wss://relay.example.com
pregonero relays remove wss://nos.lol
```

Los relays propios de cada nodo salen de la lista de relays (NIP-65) que publica, y se
vuelven a consultar cada seis horas.

## Cómo funciona

- **Un solo proceso.** El mismo programa escucha a los nodos en Nostr, publica en los
  canales y habla con los admins en Telegram. Un canal vinculado con el wizard se activa en
  el momento: sin reiniciar y sin editar nada a mano.
- **En directo:** escucha los eventos de órdenes (kind 38383) de cada nodo vinculado y
  publica o borra según cambia su estado. Se comprueban la firma y el autor de cada evento:
  no se confía en el relay.
- **Reconciliación:** al arrancar y cada `PREGONERO_RECONCILE_SECS`, compara lo publicado
  con lo que dicen los relays en ese momento y corrige en los dos sentidos. Cubre lo que
  pasó con el bot parado y las caducidades NIP-40, que no emiten ningún evento.
- **Si no contesta ningún relay de un nodo, no se toca nada de ese nodo.** "No hay órdenes"
  y "nadie ha contestado" son cosas distintas; confundirlas vaciaría el canal en cada caída
  de los relays. Cada nodo va por su lado.
- Cuando los relays no coinciden, gana la versión más reciente de cada orden, así que un
  relay atrasado no puede resucitar una orden que otro ya tiene como cancelada.

## Seguridad

- **Quién puede vincular un canal:** quien sea administrador de ese canal en ese momento,
  comprobado con Telegram cada vez (como el `isGroupAdmin` de lnp2pBot). Quitar un canal se
  comprueba igual, en el momento de quitarlo; nunca se confía en los datos de los botones.
- **También se comprueban los permisos del propio bot:** un canal donde no puede publicar y
  borrar nunca se vincula, y uno donde los pierde queda en pausa.
- **Los canales se guardan por su id numérico**, nunca por `@nombre`: un canal que cambia
  de nombre sigue funcionando, un nombre liberado no se puede secuestrar, y un canal no se
  puede vincular dos veces.
- **Solo relays `wss://` públicos.** La lista de relays de un nodo es lo que su operador
  firmó, así que se rechazan las direcciones locales y privadas, vengan de donde vengan.
- **Se puede vincular cualquier nodo.** Pregonero no responde por los nodos; la primera
  línea de cada mensaje dice el nodo para que quien lee sepa con quién trata.
- El token puede publicar en todos los canales donde el bot es admin. Mantén el `.env` en
  privado.
- Qué guarda el bot sobre usuarios y canales está en [PRIVACY.md](PRIVACY.md).

## Desarrollo

```bash
cargo test
```

Los tests incluyen pruebas contra relays locales de `nostr-sdk`: un libro de órdenes vacío,
un relay que no contesta, un relay atrasado que todavía da por pendiente una orden que otro
ya canceló, y el descubrimiento de nodos.

## Agradecimientos

Pregonero nació del proyecto
[21Mill/scripts-mostro](https://github.com/21Mill/scripts-mostro), los scripts de gestión de
un nodo Mostro español. El formato del mensaje y la configuración de
comunidades siguen a [lnp2pBot](https://github.com/lnp2pBot/bot).

## Licencia

[MIT](LICENSE)
