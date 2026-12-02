---
{
  "type": "tool",
  "name": "grok-bot-unofficial-tool",
  "description": "Unofficial. Where the Grok Bot agent reaches your own Grok Bot: one routine's webhook, behind its API.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Grok Bot tool is made with.\n\nOne tool is one Grok Bot account: the app signs in once, so each\naccount has a container of its own, and every agent made with the\nsame `account_name` shares it. Which Bot of the account an agent's turns\nreach is said by the webhook set for that agent, through the tool's\nMCP server. A turn is taken from an agent of the image `agent`\nnames, and from no other caller. Any other\nmember is refused, so a misspelled setting is never silently\nignored.\n\n# How it runs\n\nAs a dependency tool of the `grok-bot-unofficial-agent` agent: an\neager tool whose scope is `template`, so one container serves every\nagent that declares it with the same account.",
    "type": "object",
    "properties": {
      "account_name": {
        "description": "A name for the Grok Bot account, chosen by whoever makes the\nagents: any text that is not empty. It is a label and not a\ncredential, and nothing checks it against the vendor. It tells\none account's tool from another's, and nothing else is done\nwith it yet.",
        "type": "string",
        "minLength": 1
      },
      "agent": {
        "description": "The digest of the agent image the tool serves,\n`<algorithm>:<hex>`. The agent states its own when it declares\nthe tool. A turn is taken only from an agent the daemon attests\nas made from the image of this digest.",
        "type": "string",
        "minLength": 1
      }
    },
    "additionalProperties": false,
    "required": [
      "account_name",
      "agent"
    ]
  },
  "memory": 2147483648,
  "disk": 4294967296,
  "mode": "eager",
  "scope": "template",
  "frontend": true,
  "api": true
}
---
# Grok Bot tool (unofficial)

The tool of a **`grok-bot-unofficial-agent`** agent: where that agent
reaches **your own Grok Bot**. This image is not made, endorsed or
supported by the makers of Grok Bot. You need your own Grok Bot
account, and its terms apply to you.

**One tool is one Grok Bot account.** The app signs in once, so each
account has a container of its own, and every agent made with the same
`account_name` shares it. Nothing is made by hand: the agent declares this
image as its dependency with its account, and the daemon deploys it.
Which Bot of the account an agent reaches is the webhook set for that
agent, through the tool's MCP server.

Arguments: `{"account_name": "…", "agent": "…"}`.

- **`account_name`** is a name you choose for the account. It is a label and
  not a credential: nothing checks it against the vendor, and nothing is
  done with it yet beyond telling one account's tool from another's.
- **`agent`** is the digest of the agent image the tool serves. The
  agent states its own when it declares the tool. A turn is taken only
  from an agent the daemon attests as made from that image, so agents of
  another image, and another release of the agent's image, have a tool
  and a database of their own.

## It records the app's traffic

**This is an experimental image, and it logs everything the Grok Bot
app sends and receives.** A proxy inside the container decrypts the
app's traffic and writes it to files beneath `/var/log/grok-bot-tool`.
There is no switch to turn it off.

- **What is in the log:** every request and response of the app, with
  headers and bodies. That includes your sign-in token and every
  message you and the Bot exchange.
- **What is not:** the sign-in page, which you open in your own
  browser, your password with it, and the link to the Bot's cloud computer, which is passed
  through unread.
- **Where it stays:** in the container. No page and no API serves it.
  Whoever can run a command in the container or copy its files can
  read it.
- **Why:** to learn how the app receives the Bot's reply, so that a
  run can carry it.

Do not use this image with an account whose contents you are not
willing to have written to that file.

## Its doors

| door | who may come through | what it is |
|---|---|---|
| `/api/mcp` | anyone: the agent exposes the tool's API at a public URL | a stand-in for the MCP server the Bot will connect to; see below |
| `/frontend` | a person: a request the daemon stamps as a client | the tool's desktop, with the Grok Bot app on it |
| `POST /api/run` | an agent of the image the tool's `agent` argument names, and nobody else | one turn: the agent's messages in, the chunks of its run out |

It declares no permission: it asks the daemon nothing.

## The public MCP path

The agent declares the tool with its API exposed on a provider, so the
tool's `/api` has a public URL, and `<that URL>/mcp` is the tool's
`/api/mcp`. **It is a stand-in for now.** It serves no tool. It writes
every request it is sent (the method, the path, every header and the
body) to the container's log and to `/var/log/grok-bot-tool/mcp.log`,
and answers with an error that says so. It is there to learn what a
Grok Bot sends when it adds the server. A header a caller sends, a
credential among them, is written as it came.

`POST /api/run` is under the same public URL. It refuses the public:
only an agent of the tool's `agent` image is taken.

## Its MCP tools

An agent's turns go to one routine's webhook. That webhook is set here,
by a call made **as the agent**, and kept in the tool's database, so it
outlives the container. Each tool acts on the calling agent's own
webhook and on no other's.

| tool | takes | what it does |
|---|---|---|
| `set_webhook` | `url`, `key` | Sets the agent's webhook, replacing any it had |
| `get_webhook` | nothing | Says whether one is set, and its address; never the key |
| `clear_webhook` | nothing | Forgets it |

`url` is the address the Grok Bot app shows as "POST to" in the
routine's Webhook section, and `key` is the key shown beside it. To get
them, ask your Bot in the Grok Bot app to add a webhook trigger to a
routine; the routine's instruction decides what the Bot does with what
it is sent.

From the command line, as the agent (the tool's name there carries the
dependency's prefix, which `list-tools` shows):

```
diverge run agents connect list-tools '{"agent":{"name":"<agent>"}}'
diverge run agents connect call-tool --name <prefix>_set_webhook --arguments '{"url":"…","key":"…"}' '{"agent":{"name":"<agent>"}}'
```

The key is stored in the clear in the tool's database: it is a
credential the tool has to send as it is.

## The frontend

The frontend is a remote desktop inside the tool's container. It shows
the Grok Bot app, the vendor's own, running here, and nothing else: the
app fills the page, with no taskbar and no window frame.

**The container has no browser.** When the app opens a link, its
sign-in page above all, the frontend's page shows a bar that says so,
with the link's host and a button, **Open in your browser**. The link
opens in the browser on your own computer, by your own click.

To sign in: open the frontend, wait for the Grok Bot window, choose to
sign in, press **Open in your browser** on the bar that appears, and
finish there. The app in the container is signed in when you have.

- **Only `http` and `https` links are offered.** Anything else the app
  tries to open is dropped.
- **A link is offered to everyone who has the frontend open**, until one
  of them opens or dismisses it.

- **Everyone who opens the frontend sees the same desktop**, and whoever
  can open it can use the signed-in account.
- **An app that exits is started again** after a few seconds.
- **The sign-in is kept in the container** and is lost if the container
  is replaced.
- **Copy and paste are your own computer's.** Text you copy in the app
  is put on your computer's clipboard. A paste, with Ctrl+V or, on a
  Mac, Command+V, pastes what is on your computer's clipboard, whenever
  you copied it. Text only: no images and no files.
- **A paste from one of the app's own menus** has your clipboard's text
  in the Diverge viewer, which tells the page your clipboard, and
  elsewhere only where your browser lets the page read it. Where it
  does not, paste with the keys.
- **Everyone with the frontend open shares the clipboard too**: what one
  person copies in the app is put on the clipboard of each.
- **Not there yet:** sound, and sending files through the page.

## A turn

The agent posts JSON,
`{"bot_name":…,"messages":[{"key":…,"content":[…]}]}`. `bot_name` is the
name of the agent's Bot: it is required, and the tool does nothing with
it yet. The tool looks up the webhook set for the calling agent, joins the
messages' text, calls the webhook with `{"text": "…"}`, and answers
only once the webhook has.

| answer | what it states |
|---|---|
| `200`, server-sent events | The webhook accepted the message. Each event's data is one chunk of the agent's run: the messages' parts, then one line stating that the message was delivered. The stream stays open for ten seconds and ends. |
| `400`, `{"kind":"content",…}` | No message, a message with no content, or content that is not text. |
| `403`, `{"kind":"forbidden",…}` | The caller is not an agent, or is an agent of another image than the one the tool serves. |
| `409`, `{"kind":"unregistered",…}` | The tool is not registered yet. |
| `409`, `{"kind":"no_webhook",…}` | No webhook is set for the calling agent. Set one with `set_webhook`. |
| `503`, `{"kind":"store",…}` | The tool's database could not be read. |
| `502`, `{"kind":"webhook",…}` | The webhook was not reached, or did not answer `200`. No run started. |

The webhook returns no reply, so a turn carries none: the Bot's answer
appears in the Grok Bot app.

## The app is not in the image

The Grok Bot desktop app is the vendor's software and this image does
not contain it. The program fetches the current release from the vendor
when the container starts, so a starting container needs the vendor's
download hosts and the Debian mirrors reachable. That takes a few
minutes, and the frontend says so while it does.

Once the app has run well (still up after a minute, with a window), the
package it was installed from is kept in the tool's `template` database,
which is the account's own. A later container installs from that copy
when it is still the vendor's current release, or when the vendor's
release feed cannot be reached, and fetches afresh otherwise. The rest of the
desktop (the display, the noVNC web client) is Debian's own software
and is in the image.

## Disk

The image asks for 4 GiB of disk, which is what a container writes on
top of the image. The sizes are measured with the app at 1.3.0, except
the package lists and the caches' ceiling, which are estimates:

| What | Size |
|---|---|
| The installed app | 390 MB |
| Its package, while it is installed | 120 MB |
| The package lists `apt-get` fetches, when the package is fetched | 70 MB |
| The app's own files at first start | 21 MB |
| The app's caches, at the most Chromium, which the app is built on, lets them grow | up to 1 GB |
| The traffic log | 15 MB an hour with the app idle |

The first four are fixed and come to 0.6 GB. The caches are bounded by
Chromium. The traffic log is the one thing that grows without bound,
and has what is left: over 2.4 GB, which is days of it.

## Memory

The image asks for 2 GiB of memory. A container with the app running
and idle holds 0.4 GB, and its highest so far, the install included, is
0.95 GB, both measured with the app at 1.3.0, in an image that still
had a browser, which was not open. The rest is for the app at work.

## Trying it by hand

With `GROK_BOT_TOOL_UNSTAMPED=1` in its environment the program listens
on every address and takes a frontend request with no stamp as a
person's, so the image can be tried with a container engine alone:
`podman run --rm -e GROK_BOT_TOOL_UNSTAMPED=1 -p 8080:8080 <image>`,
then open `http://127.0.0.1:8080/frontend/`. Under Diverge the variable
is never set.
