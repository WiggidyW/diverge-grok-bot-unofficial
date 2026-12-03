---
{
  "type": "tool",
  "name": "grok-bot-unofficial-tool",
  "description": "Unofficial. Where the Grok Bot agent reaches your own Grok Bot: one routine's webhook, behind its API.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Grok Bot tool is made with.\n\nOne tool is one Grok Bot account: the app signs in once, so each\naccount has a container of its own, and every agent made with the\nsame `account_name` shares it. Each agent template among them is\none Bot of the account, named by the template's `bot_name`: the\ntool reads which from the daemon. A turn is taken from an agent of\nthe image `agent`\nnames, and from no other caller. Any other\nmember is refused, so a misspelled setting is never silently\nignored.\n\n# How it runs\n\nAs a dependency tool of the `grok-bot-unofficial-agent` agent: a\nlazy tool whose scope is `template`, so one container serves every\nagent that declares it with the same account, and runs only while\nsomething uses it: a run, a Bot at its MCP server, a person at its\nfrontend.",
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
  "mode": "lazy",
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
Each agent template among them is one Bot of the account, named by the
template's `bot_name`.

**It is a lazy tool: it runs only while something uses it.** An
agent's run, a Bot at its MCP server, or a person at its frontend
starts its container, and it is stopped once none is left. So:

- **A run may be what starts it.** The Grok Bot app is then not up
  yet: the run waits for the app before it posts anything, so that the
  Bot's answer can be read. It waits for as long as the app is being
  installed and started, with no time limit, so a first message is
  slower than the ones after it and is never refused for that. It is
  refused only for what waiting cannot mend: the app could not be
  installed, it keeps exiting, or it is up and nobody is signed in.
- **The app's sign-in is carried from one container to the next**, in
  the tool's database: you sign in once.
- **What a Bot writes while the tool is stopped is seen by no run.** It
  is in the Grok Bot app when you open it.

Arguments: `{"account_name": "…", "agent": "…"}`.

- **`account_name`** is a name you choose for the account. It is a label and
  not a credential: nothing checks it against the vendor, and nothing is
  done with it yet beyond telling one account's tool from another's.
- **`agent`** is the digest of the agent image the tool serves. The
  agent states its own when it declares the tool. A turn is taken only
  from an agent the daemon attests as made from that image, so agents of
  another image, and another release of the agent's image, have a tool
  and a database of their own.

## It reads the app's traffic

**This is an experimental image, and it reads the Grok Bot app's
traffic.** A proxy inside the container decrypts everything the app
sends and receives. There is no switch to turn it off.

- **What the tool takes from it:** three of the vendor's answers to the
  app: the live stream of every Bot's chat on the account, the list of
  the account's Bots, and the Bot just made. That is how a run knows
  what a Bot wrote and whether it is still working.
- **What it keeps:** nothing. No traffic is written to a file. What is
  read is held in memory: a small record of each of the tool's own
  Bots, and whatever is on its way to an open run.
- **What the proxy sees and passes on unread:** every other request and
  answer, your sign-in token among them. The tool is handed no request
  and no header.
- **What never passes it:** the sign-in page, which you open in your
  own browser, your password with it, and the link to the Bot's cloud
  computer, which is passed through unread.
- **Bots that are not the tool's:** the stream carries every Bot of the
  account. What it says of a Bot the tool does not serve is dropped
  unread.

Whoever can run a command in the container can read the app's traffic
as it passes, as they could read the app's own files.

## Its doors

| door | who may come through | what it is |
|---|---|---|
| `/frontend` | whoever the daemon lets open it: an account, an agent or a tool | the tool's desktop, with the Grok Bot app on it, and the Bots still to set up |
| `POST /api/ping`, `/api/run`, `/api/enqueue` | an agent of the image the tool's `agent` argument names, and nobody else | the agent's ping, its Bot's run, and a message put into that run |
| `/api/mcp` | whoever sends a Bot's key: the agent exposes the tool's API at a public URL | that Bot's own MCP server |
| `POST /api/webhook` | whoever sends a Bot's key | sets that Bot's webhook |

The frontend is not checked by the tool at all: the daemon decides who
may open a tool's frontend, with its own `frontend` grant, before a
request reaches the tool. The API is exposed, so the public reaches
every `/api` path. The three
agent routes refuse it; the MCP server and `/api/webhook` take a Bot's
key and nothing else.

## Its Bots

A Bot is one agent template that declares the tool. Its name is the
template's `bot_name`. The tool is told of none: whenever an agent
pings it, which each agent does from its start until its Bot has a
webhook, it asks
the daemon which agents are attached to it, once, and reads each one's
template.

- **A new template** gets a Bot: a row in the tool's database, with a
  key of its own, made from the system's randomness and never changed.
- **A template no longer attached** loses its Bot: its key and its
  webhook go with it, as if it had never been.
- **One name, one template.** A second template that names a Bot
  another has gets none, and its agent's run says so.
- **Several agents of one template** are one Bot. The Bot's MCP server
  acts as the highest-numbered of them.
- **Nothing is removed on a doubt.** If the daemon refuses the list, or
  it fails, the Bots are left as they are.

Keys and webhooks are kept in the clear in the tool's `template`
database, which outlives the container: each is a credential the tool
has to compare or send as it is.

## What it asks of the daemon

Three grants, declared at its registration:

```json
[{"agents":           {"actions": ["get", "list", "connect"], "within": "attached"}},
 {"agents_templates": {"actions": ["get", "arguments"],       "within": "attached"}},
 {"dependency_tools": {"actions": ["get"],                    "within": "self"}}]
```

- **The agents attached to it:** to list them, and to answer a Bot's
  MCP server as its agent.
- **The templates of those agents**, and no other template: to read
  each one's `bot_name`.
- **Itself:** to read the public address its API is exposed at.

## Each Bot's MCP server

The agent declares the tool with its API exposed on a provider, so the
tool's `/api` has a public URL, and `<that URL>/mcp` is the tool's
`/api/mcp`: an MCP server over streamable HTTP. A Grok Bot adds it as a
custom MCP server, with one HTTP header, `Authorization: Bearer <the
Bot's key>`.

A Grok Bot sends nothing of its own that says which Bot it is, so the
key is the Bot. A request with no key, or one no Bot has, is `401`.

**What it serves is the agent's, not the tool's.** The server answers
from what the daemon serves that Bot's agent: its tools, its resources
and its tools' notifications, asked for over a connect scope on the
agent. While a Bot is using the server, the agent's container is held
up; five minutes after its last request it is let go.

**Every tool's input is wrapped.** Each tool takes an object of exactly
two members:

```json
{"bot_name": "<the Bot's own name>", "arguments": { … }}
```

A call whose `bot_name` is not the Bot's own name, exactly, is refused:
"You are not authorized to use this Bot's tools." The vendor shows
every Bot of an account every MCP server the account has, and nothing
it sends tells one Bot from another. So this is an honor rule: a Bot
that would use another Bot's server has to say it is the other.

- **It holds for tool calls only.** Listing and reading resources take
  no such name, so any Bot of the account that holds a key can read
  that Bot's agent's resources.
- **A call is made once.** If the agent does not answer, the call fails
  and is not made again.
- **The server adds no tool of its own.** The webhook tools below are
  among the agent's tools, so the Bot finds them here.

## Its webhook tools

The tool's own MCP server, the one the daemon reaches at `/mcp`, has
three tools. The tool is the agent's dependency, so the daemon serves
them to the agent, and so the Bot's MCP server shows them to the Bot,
wrapped like every other, under the names the agent sees them by (each
carries the dependency's prefix). **The Bot sets its own webhook** by
calling one there: the call reaches the tool as the Bot's agent, and
acts on that agent's Bot and no other.

| tool | its `arguments` | what it does |
|---|---|---|
| `…set_webhook` | `url`, `key` | Sets the Bot's webhook, replacing any it had |
| `…get_webhook` | none | Says whether one is set, and its address; never the key |
| `…clear_webhook` | none | Forgets it |

`url` is the address the Grok Bot app shows as "POST to" in a routine's
Webhook section, and `key` is the key shown beside it.

**A Bot cannot hand its key to `set_webhook`.** The vendor keeps a
webhook's key as a saved secret: the Bot is told the name of an
environment variable that holds it, never the value, and the vendor
refuses to carry a saved secret in a tool call. A shell command on the
Bot's own computer may send it. So the webhook is also set with one
plain request, at `<the public URL>/webhook`, the tool's `/api/webhook`:

```
POST /api/webhook
Authorization: Bearer <the Bot's key>
Content-Type: application/json

{"url": "<the webhook's address>", "key": "<the webhook's key>"}
```

It answers `200`, `{"set":true,"url":…}`, and never returns the
webhook's key. A body that is not that is `400`.

## The frontend

The frontend is a remote desktop inside the tool's container. It shows
the Grok Bot app, the vendor's own, running here, and nothing else: the
app fills the page, with no taskbar and no window frame.

**Bots to set up.** At the top right of the page is a list of every
Bot that has no webhook yet. Each has its instruction and a **Copy**
button. Paste the instruction to that Bot in the app: it tells the Bot
to add its MCP server, with its key, to make a routine with a webhook,
and to hand the webhook over with one shell command that posts it to
`/api/webhook`. A Bot leaves the list when it has. **The instruction holds the Bot's key**, so whoever can open
the frontend can read every Bot's key.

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

## The agent's routes

A run is a stream, and a message mid-run is a `POST`, as Diverge's own
run and queue are. Every route is the calling agent's Bot's, as the
daemon attests the agent.

| route | what it does |
|---|---|
| `POST /api/ping` | Has the tool look again at which Bots it serves, and answers `{"bot_name": …, "webhook": true or false}` for the caller's. |
| `POST /api/run` | Opens the Bot's run. The body is `{"bot_name": …, "timeout": …, "messages": [{"key": …, "content": […]}]}`. The messages' text is posted to the Bot's webhook as `{"text": "…"}`, and the answer is server-sent events, each one item of what the tool sees of the Bot. It ends once the Bot has been idle for `timeout` seconds. |
| `POST /api/enqueue` | Puts a message, a body of the same shape without `timeout`, into the Bot's open run: posted to the webhook, and a `posted` item on the run's stream. |

### What a run streams

Each event's data is one item: a JSON object with a `type`, the members
that type has, and `at`, when the tool learned of it, in milliseconds.
The items are Grok Bot's own, not Diverge's: the agent converts them.

| `type` | when | members |
|---|---|---|
| `posted` | the webhook accepted one of the run's messages | `key`, `text`, `worker`: the vendor's id of the routine run the post started |
| `message` | the Bot writes a text message | `id`, `request`, `text`, `written_at` |
| `activity` | what the Bot's chat is doing changes | `kind`: `thinking` or `tool`; `tool`; `label`: the line the app shows |
| `approval` | the vendor asks the person to allow something, and again when that is decided | `id`, `surface`, `summary`, `reason`, `caution`, `status`: `pending`, then `approved`; `command` |
| `typed` | a person types to the Bot in the app | `id`, `text`, `written_at` |
| `event` | the vendor records an event in the chat | `event`: the vendor's object |
| `other` | any other kind of chat entry | `kind`, `entry`: the vendor's object |
| `tool_call` | a call reaches the Bot's MCP server | `call`, `name`, `arguments` |
| `tool_result` | that call's result goes back | `call`, `is_error`, `content`, `structured_content` |
| `tool_refused` | a call is refused before it reaches the agent | `call`, `name`, `arguments`: what the Bot gave; `why` |
| `resource_read` | the Bot asks to read one of the agent's resources | `read`, `uri` |
| `resource_result` | that read's answer goes back | `read`, `is_error`, `contents` |
| `error` | the run can no longer see the Bot | `kind`: `unseen` or `unknown`; `message` |

- **A member the vendor did not give is absent.**
- **No item carries a key.** Any bearer token in a text of the
  vendor's is blanked: a person pastes a Bot its key, and an approval
  quotes the command it is asked about.
- **What is not seen:** the Bot's built-in tools (its shell, its files,
  its browser), and what a routine's run does while it works. Of a
  routine's run the tool knows only that it is under way.
- **The Bot answers in its own time.** Each posted message starts a
  routine run of its own, side by side with any other, and the Bot
  writes what each found when it ends. So messages come back in the
  order the runs end, not the order they were posted.

### When a run ends

A run ends, with no last item, once the Bot has been idle for
`timeout` seconds. The Bot is idle when nothing of its is open:

| open | from | until |
|---|---|---|
| its chat is in a turn, or its routines are running | the vendor says so | the vendor says otherwise, or has not said so again for 90 seconds |
| a message was just posted to it | the webhook accepts it | the vendor's next statement of the Bot, or 30 seconds |
| a call or a read at its MCP server | it arrives | its result goes back |
| an approval | the vendor asks for one | it is decided, or the Bot's chat is in a turn again |

Any item sent starts the count again. `timeout` is at least 10. A Bot
waiting for an approval is not idle, for as long as nobody decides it.

**A message put into a run never meets the run's end.** An enqueue
takes a hold on the run before anything is posted, and a run does not
end idle while one is held. With no run open there is no hold: the
answer is `409`, `closed`, and nothing is posted. Once the webhook has
taken the message, the run goes on for its `timeout` at the least.

A run that can no longer see its Bot ends with an `error` item: the
app closed or signed out for a minute (`unseen`), or the app listing no
Bot of that name (`unknown`). Before it, the run takes no more
messages, waits for any being put into it, and sends their `posted`:
the `error` is its last item.

| answer | what it states |
|---|---|
| `400`, `content` | No message, a message with no content, or content that is not text. |
| `400`, `bot_name` | The body's `bot_name` is not the name of the calling agent's Bot. |
| `400`, `timeout` | A run with no `timeout`, or one under 10. |
| `403`, `forbidden` | The caller is not an agent, or is an agent of another image than the one the tool serves. |
| `409`, `unregistered` | The tool is not registered yet. |
| `409`, `unknown_bot` | The daemon shows the tool no template for this agent, or the template names no `bot_name`. |
| `409`, `bot_name_taken` | Another agent template's Bot has this name. |
| `409`, `no_webhook` | The Bot has no webhook yet. What sets one up is on the frontend. |
| `409`, `busy` | The Bot has a run open: a Bot has one run at a time. |
| `409`, `closed` | A message was put into a run, and the Bot has none open. Nothing was posted. |
| `502`, `webhook` | The webhook was not reached, or did not answer `200`. |
| `503`, `store` or `sync` | The tool's database, or the daemon, could not be read. |
| `503`, `unseen` | The app is running and its traffic has not been seen for a minute: nobody is signed in. Sign in at the frontend. |
| `503`, `app` | The app could not be installed or started, or keeps exiting, with why. |

Every refusal's body is JSON, `{"kind": …, "error": …}`.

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

The first four are fixed and come to 0.6 GB, and the caches are bounded
by Chromium. Nothing grows without bound: the app's traffic is read and
not written.

## Memory

The image asks for 2 GiB of memory. A container with the app running
and idle holds 0.4 GB, and its highest so far, the install included, is
0.95 GB, both measured with the app at 1.3.0, in an image that still
had a browser, which was not open. The rest is for the app at work.

## Trying it by hand

With `GROK_BOT_TOOL_UNSTAMPED=1` in its environment the program listens
on every address, and not on the loopback alone, so the image can be tried with a container engine alone:
`podman run --rm -e GROK_BOT_TOOL_UNSTAMPED=1 -p 8080:8080 <image>`,
then open `http://127.0.0.1:8080/frontend/`. Under Diverge the variable
is never set.
