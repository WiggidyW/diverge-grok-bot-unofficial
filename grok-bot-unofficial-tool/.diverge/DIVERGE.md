---
{
  "type": "tool",
  "name": "grok-bot-unofficial-tool",
  "description": "Unofficial. Where the Grok Bot agent reaches your own Grok Bot: one routine's webhook, behind its API.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Which Grok Bot account the tool is for, and which agent image it\nserves. A Grok Bot agent gives both: you do not write them.",
    "type": "object",
    "properties": {
      "account_name": {
        "description": "A name for the Grok Bot account, chosen by whoever makes the\nagents: any text that is not empty. It is a label and not a\ncredential. It tells one account's tool from another's.",
        "type": "string",
        "minLength": 1
      },
      "agent": {
        "description": "The digest of the agent image the tool serves, as `sha256:…`.\nOnly agents made from that image reach their Bots through this\ntool.",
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

The container that runs the Grok Bot app for a
**`grok-bot-unofficial-agent`** agent. It shows you the app on a
remote desktop, and it is how that agent reaches **your own Grok
Bot**.

Source: [github.com/WiggidyW/diverge-grok-bot-unofficial](https://github.com/WiggidyW/diverge-grok-bot-unofficial), in the folder [`grok-bot-unofficial-tool`](https://github.com/WiggidyW/diverge-grok-bot-unofficial/tree/main/grok-bot-unofficial-tool).

This image is not made, endorsed or supported by the makers of Grok
Bot. You need your own Grok Bot account, and its terms apply to you.

## You do not make this tool

Make a `grok-bot-unofficial-agent` agent. This tool comes with it,
made with the arguments the agent gives it. That agent's document has
the setup, step by step.

- **One tool is one Grok Bot account.** Every agent made with the same
  `account_name` shares one container, one desktop and one sign-in.
- **It runs while something uses it:** an agent, which watches its Bot
  for as long as it exists, a Bot calling its agent's tools, or a
  person at the desktop. It is stopped once none is left, and started
  again by the next.
- **You sign in once.** The sign-in is kept in the tool's database and
  carried to the next container.

## What it needs

- **2 GiB of memory and 4 GiB of disk.**
- **The vendor's download hosts and the Debian mirrors, reachable.**
  The Grok Bot app is the vendor's software and is not in this image.
  A starting container fetches it, which takes a few minutes the first
  time. Later containers install from a copy kept in the tool's
  database, while that is still the vendor's current release.
- **A provider that offers `expose`.** The tool's API has a public
  URL, which is where a Bot reaches its agent's tools.

## The desktop

The tool's frontend is a remote desktop that shows the Grok Bot app
and nothing else. Open it from the link in the agent's request.

- **To sign in:** choose to sign in in the app, then press **Open in
  your browser** on the bar that appears, and finish in your own
  browser. The container has no browser of its own: every link the app
  opens is offered to you that way.
- **To connect a Bot:** at the top right, **Bots to set up** lists
  every Bot not connected yet. Press **Copy** beside one and paste the
  instruction to that Bot in the app. The Bot does the rest, and
  leaves the list when it has. If the app asks you to allow a command
  while it does, allow it.
- **To allow something the vendor has stopped:** decide it in the app,
  as you would on your own computer.
- **Copy and paste** work with your own computer's clipboard, with
  Ctrl+V or, on a Mac, Command+V. Text only.
- **Not there yet:** sound, and sending files through the page.

## What to know before you rely on it

- **It reads the Grok Bot app's traffic.** A proxy inside the
  container decrypts everything the app sends and receives. There is
  no switch to turn it off: it is how a run knows what a Bot wrote and
  whether it is still working.
  - **What the tool reads:** the Bots' chats, and the list of the
    account's Bots. Of a Bot no agent names, nothing is kept.
  - **What it writes to disk:** none of it.
  - **What passes unread:** everything else, your sign-in token
    included.
  - **What never passes it:** your password. You sign in in your own
    browser.
- **Whoever can open the desktop can use the signed-in account.** The
  tool checks nobody at the desktop: Diverge decides who may open it,
  by its `frontend` grant.
- **Whoever can open the desktop can read each Bot's key.** The
  instruction under **Bots to set up** holds it. A Bot's key lets its
  holder call that Bot's agent's tools.
- **Everyone who opens the desktop shares it**, and its clipboard.
- **The API is public, and locked.** The agent's routes take only an
  agent of the image the tool was made for, as the civilization attests it.
  A Bot's routes take only that Bot's key.
- **Bots of one account are not walled off from each other.** The
  vendor shows every Bot of an account the same connections, and tells
  the tool nothing of which Bot is calling. A Bot is held to its own
  agent's tools only by having to state its own name with each call.
- **Keys and webhooks are kept in the clear** in the tool's database.
- **What a Bot writes while no agent watches it reaches no run,** and
  neither does what was written before the tool started. It is in the
  Grok Bot app when you open it.

## Arguments

The agent gives these. You do not write them.

```json
{"account_name": "…", "agent": "…"}
```

- **`account_name`** is the agent's own `account_name`: which Grok Bot
  account the tool is for.
- **`agent`** is the digest of the agent image the tool serves. Agents
  of another image, or of another release of the agent, have a tool
  and a sign-in of their own.

## What it is allowed to do

- **Read and list the agents that have it, and call their tools as
  them:** to know its Bots, and to serve each Bot its own agent's
  tools.
- **Read those agents' templates, arguments included**, and no other
  template: to read each `bot_name`.
- **Read its own record:** to learn the public URL of its API.
