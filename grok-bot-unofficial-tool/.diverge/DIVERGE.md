---
{
  "type": "tool",
  "name": "grok-bot-unofficial-tool",
  "description": "Unofficial. Signs in to your own Grok Bot account, and lets Grok Bot agents use its Bots.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Which Grok Bot account the tool is for.",
    "type": "object",
    "properties": {
      "account_name": {
        "description": "A name you choose for the Grok Bot account: any text that is not\nempty. It is a label and not a credential. It tells one account's\ntool from another's.",
        "type": "string",
        "minLength": 1
      }
    },
    "additionalProperties": false,
    "required": [
      "account_name"
    ],
    "examples": [
      {
        "account_name": "my Grok Bot account"
      }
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

Runs the Grok Bot app, signed in to **your own Grok Bot account**, for
[`grok-bot-unofficial-agent`](https://diverge.network/registry/ronald/grok-bot-unofficial-agent)
agents. It shows you the app on a remote desktop, and it is how each
of those agents reaches its Bot.

Source: [github.com/WiggidyW/diverge-grok-bot-unofficial](https://github.com/WiggidyW/diverge-grok-bot-unofficial), in the folder [`grok-bot-unofficial-tool`](https://github.com/WiggidyW/diverge-grok-bot-unofficial/tree/main/grok-bot-unofficial-tool).

This image is not made, endorsed or supported by the makers of Grok
Bot. You need your own Grok Bot account, and its terms apply to you.

## Setting it up

Make one tool template for each Grok Bot account:

```json
{
  "image": {"digest": "sha256:<this image's digest>",
            "references": [{"registry": "registry.diverge.network", "name": "ronald/grok-bot-unofficial-tool"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"account_name": "<a name for the account>"},
  "expose": [{"door": "api", "provider": {"issuer": "<the provider's issuer>", "subject": "<the provider's subject>"}}],
  "authorizer": "admin"
}
```

Then give the template's id to each Grok Bot agent of the account, in
two places of the agent's template: its `grok_bot_tool` argument, and
its `tools`. That image's document has the rest of the setup, step by
step.

- **`account_name`** is a name you choose for the Grok Bot account. It
  is a label and not a credential.
- **`expose`** gives the tool's API a public URL, on a provider that
  offers `expose`. That is where a Bot reaches its agent's tools, so a
  Bot cannot be set up without it. The URL is open while an agent has
  the tool.
- **`authorizer`** decides what the tool may do: read
  [What it is allowed to do](#what-it-is-allowed-to-do) before you
  choose it.
- **You sign in once for each template.** The tool keeps the sign-in
  for its template, so a template changed in anything, its authorizer
  included, is another tool, with another sign-in and every Bot to be
  set up again.

## What it needs

- **2 GiB of memory and 4 GiB of disk.**
- **The vendor's download hosts and the Debian mirrors, reachable.**
  The Grok Bot app is the vendor's software and is not in this image.
  A starting container fetches it, which takes a few minutes the first
  time. Later containers install from a copy kept in the tool's
  database, while that is still the vendor's current release.

It runs while something uses it: an agent, which watches its Bot for
as long as it exists, a Bot calling its agent's tools, or a person at
the desktop.

## The desktop

The tool's frontend is a remote desktop that shows the Grok Bot app
and nothing else. Open it from the link in the agent's request.

- **To sign in:** choose to sign in in the app, then press **Open in
  your browser** on the bar that appears, and finish in your own
  browser. The container has no browser of its own: every link the app
  opens is offered to you that way.
- **To connect a Bot:** at the top right, **Bots to set up** lists
  every Bot an agent waits for that is not connected yet. Press **Copy** beside one and paste the
  instruction to that Bot in the app. The Bot does the rest, and
  leaves the list when it has. A Bot with no instruction says why:
  see [If it does not work](#if-it-does-not-work). If the app asks you to allow a command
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
  tool checks nobody at the desktop: your civilization decides who may
  open it.
- **Whoever can open the desktop can read each Bot's key.** The
  instruction under **Bots to set up** holds it. A Bot's key lets its
  holder call that Bot's agent's tools.
- **Everyone who opens the desktop shares it**, and its clipboard.
- **The API's URL is public, and locked.** The public reaches a Bot's
  part of it only, and only with that Bot's key.
- **Any agent allowed to use the tool's API can use a Bot of the
  account.** Your civilization decides which agents are, by each one's
  own authorizer.
- **Bots of one account are not walled off from each other.** The
  vendor shows every Bot of an account the same connections, and tells
  the tool nothing of which Bot is calling. A Bot is held to its own
  agent's tools only by having to state its own name with each call.
- **Keys and webhooks are kept in the clear** in the tool's database.
- **What a Bot writes while no agent watches it reaches no run,** and
  neither does what was written before the tool started. It is in the
  Grok Bot app when you open it.

## Which agent has which Bot

- **One agent template is one Bot**, by the `bot_name` it gives.
- **A name in use is refused to another template**, for as long as the
  template that has it has an agent.
- **A Bot goes on with a new agent.** Once every agent of the old
  template is deleted, the next agent of the same `bot_name` has the
  Bot, already set up.

## What it is allowed to do

What its template's `authorizer` allows. It makes these requests, and
gives a justification with each:

| request | what for |
|---|---|
| `agents/connect`, to an agent whose Bot is calling | to let the Bot list and use that agent's tools and resources |
| `tools/get`, of itself | to learn its public URL, for the instruction you paste to a Bot |
| `agents/list`, of one agent template | to see whether the agent that had a `bot_name` still exists, when another asks for the same one |

- **`agents/connect` is a powerful thing to allow.** It lets the tool
  use everything that agent's tools offer, as the agent. Allow it for
  the Grok Bot agents and no others.
- **An authorizer tool** of yours that allows these, and no more, is
  the safe choice.
- **`"admin"`** allows them, and everything else on your civilization.
- **`"none"`** leaves the Bots without their agents' tools, and without
  the URL they are set up with, so no Bot can be set up.

## What it keeps

The sign-in, a copy of the app, and each Bot's key and webhook, for as
long as the template exists.

## If it does not work

| what you see | why | what to do |
|---|---|---|
| No instruction, and "is not authorized to read its own public URL" | The `authorizer` refused, and what it said follows | Allow `tools/get`, and load the page again |
| No instruction, and "does not expose its `api`" | The template has no `expose` | Make a template that has it |
| No instruction, and "public URL is not open yet" | The provider does not give the URL now, for the reason that follows | Connect a provider that offers `expose`; the page asks again by itself |
| A Bot says it is "not authorized to let the Bot use its agent's tools" | The `authorizer` refused, and what it said follows | Allow `agents/connect` to that agent |
| The page says the app could not be installed | The container cannot reach the vendor or the Debian mirrors | Let it |
