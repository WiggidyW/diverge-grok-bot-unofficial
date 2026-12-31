---
{
  "type": "agent",
  "name": "grok-bot-unofficial-agent",
  "description": "Unofficial. Hands each message to your own Grok Bot, through its own tool, and streams back what the Bot writes and does. Text only.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Which Grok Bot the agent is, the tool that reaches it, and whom the\nagent may ask for help with it.",
    "type": "object",
    "properties": {
      "bot_name": {
        "description": "The Bot's name, exactly as the Grok Bot app shows it. One agent\ntemplate is one Bot.",
        "type": "string",
        "minLength": 1
      },
      "grok_bot_tool": {
        "description": "The `grok-bot-unofficial-tool` that reaches the Bot, by its tool\ntemplate's id. List the same id in the agent template's `tools`.",
        "type": "string",
        "pattern": "^[0-9a-f]{64}$"
      },
      "requests": {
        "description": "Whom the agent may ask to set its Bot up, and to allow what the\nvendor has stopped: the word `\"all\"`, or an object that says\nwhich accounts, which agents and which tools. Where it names\nnobody, nobody is asked.",
        "$ref": "#/$defs/Targets"
      }
    },
    "additionalProperties": false,
    "required": [
      "bot_name",
      "grok_bot_tool",
      "requests"
    ],
    "examples": [
      {
        "bot_name": "Scout",
        "grok_bot_tool": "0000000000000000000000000000000000000000000000000000000000000000",
        "requests": {
          "accounts": "all",
          "agents": {
            "instances": [],
            "tags": []
          },
          "tools": {
            "instances": [],
            "tags": []
          }
        }
      }
    ],
    "$defs": {
      "Targets": {
        "description": "Everyone, or those an object names.",
        "anyOf": [
          {
            "description": "Every account, agent and tool.",
            "$ref": "#/$defs/All"
          },
          {
            "description": "Those of each kind that its member names.",
            "$ref": "#/$defs/Only"
          }
        ]
      },
      "All": {
        "description": "The word `\"all\"`.",
        "oneOf": [
          {
            "description": "Every one there is.",
            "type": "string",
            "const": "all"
          }
        ]
      },
      "Only": {
        "description": "Some accounts, agents and tools. Every member is required.",
        "type": "object",
        "properties": {
          "accounts": {
            "description": "The accounts: people, and programs that act as one.",
            "$ref": "#/$defs/AllOrAccounts"
          },
          "agents": {
            "description": "The agents.",
            "$ref": "#/$defs/AllOrAgents"
          },
          "tools": {
            "description": "The tools.",
            "$ref": "#/$defs/AllOrTools"
          }
        },
        "additionalProperties": false,
        "required": [
          "accounts",
          "agents",
          "tools"
        ]
      },
      "AllOrAccounts": {
        "description": "All of a kind, or some of it.",
        "anyOf": [
          {
            "description": "Every one of the kind.",
            "$ref": "#/$defs/All"
          },
          {
            "description": "Those either list names.",
            "$ref": "#/$defs/Accounts"
          }
        ]
      },
      "Accounts": {
        "description": "Some accounts. Both lists are required, and may be empty.",
        "type": "object",
        "properties": {
          "identities": {
            "description": "These accounts.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Peer"
            }
          },
          "tags": {
            "description": "The accounts that carry any one of these tags.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "identities",
          "tags"
        ]
      },
      "Peer": {
        "description": "The identity the other end's token established: its issuer and its\nsubject, as its [`Authenticator`](super::Authenticator) verified\nthem.\n\nThe one identity of every party: a civilization's account, a provider a\ncivilization is connected to, a civilization a provider serves. On the wire, as\nJSON, `{\"issuer\": …, \"subject\": …}`.",
        "type": "object",
        "properties": {
          "issuer": {
            "description": "The token's `iss`.",
            "type": "string"
          },
          "subject": {
            "description": "The token's `sub`.",
            "type": "string"
          }
        },
        "required": [
          "issuer",
          "subject"
        ]
      },
      "AllOrAgents": {
        "description": "All of a kind, or some of it.",
        "anyOf": [
          {
            "description": "Every one of the kind.",
            "$ref": "#/$defs/All"
          },
          {
            "description": "Those either list names.",
            "$ref": "#/$defs/Agents"
          }
        ]
      },
      "Agents": {
        "description": "Some agents. Both lists are required, and may be empty.",
        "type": "object",
        "properties": {
          "instances": {
            "description": "These agents.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/ExactAgent"
            }
          },
          "tags": {
            "description": "The agents that carry any one of these tags.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "instances",
          "tags"
        ]
      },
      "ExactAgent": {
        "description": "One agent, by the template it was made from and its number among\nevery agent the civilization ever made from that template. The pair is\ngiven to nothing else ever, so one that is deleted is named by\nnothing after. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the agent was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The agent's number among all agents the civilization ever made\nfrom that template.",
            "type": "integer",
            "format": "uint64",
            "minimum": 0
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "index"
        ]
      },
      "AllOrTools": {
        "description": "All of a kind, or some of it.",
        "anyOf": [
          {
            "description": "Every one of the kind.",
            "$ref": "#/$defs/All"
          },
          {
            "description": "Those either list names.",
            "$ref": "#/$defs/Tools"
          }
        ]
      },
      "Tools": {
        "description": "Some tools. Both lists are required, and may be empty.",
        "type": "object",
        "properties": {
          "instances": {
            "description": "These tools.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Tool"
            }
          },
          "tags": {
            "description": "The tools that carry any one of these tags.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "instances",
          "tags"
        ]
      },
      "Tool": {
        "description": "One tool.",
        "type": "object",
        "properties": {
          "template": {
            "description": "Its tool template, by id.",
            "type": "string"
          },
          "owner": {
            "description": "The agent whose own it is. Absent for a shared tool, which is no\none agent's.",
            "anyOf": [
              {
                "$ref": "#/$defs/ExactAgent"
              },
              {
                "type": "null"
              }
            ]
          }
        },
        "additionalProperties": false,
        "required": [
          "template"
        ]
      }
    }
  },
  "memory": 268435456,
  "disk": 1073741824,
  "mode": "eager",
  "chat": {
    "prompt_modalities": {
      "image": false,
      "audio": false,
      "file": false
    }
  },
  "structured_decisions": false
}
---
# Grok Bot agent (unofficial)

An agent whose replies come from **your own Grok Bot**. You message
the agent, the message goes to your Bot, and what the Bot writes comes
back as the agent's output.

Source: [github.com/WiggidyW/diverge-grok-bot-unofficial](https://github.com/WiggidyW/diverge-grok-bot-unofficial), in the folder [`grok-bot-unofficial-agent`](https://github.com/WiggidyW/diverge-grok-bot-unofficial/tree/main/grok-bot-unofficial-agent).

This image is not made, endorsed or supported by the makers of Grok
Bot. You need your own Grok Bot account, and its terms apply to you.

## Before you start

- **A Grok Bot account.**
- **A provider that is connected and offers `expose`.** The Bot reaches
  the agent's tools at a public URL, which the provider gives.
- **Room for the Grok Bot tool**, which runs the Grok Bot app: 2 GiB of
  memory and 4 GiB of disk, once for each account.

## Set it up

1. Make the account's tool template, of
   [`grok-bot-unofficial-tool`](https://diverge.network/registry/ronald/grok-bot-unofficial-tool),
   here its version 1.0.7, released with this agent:

   ```json
   {
     "image": {"digest": "sha256:597e8ae321bbfdf507e3b80308d262b7bb91eb254365d6a1bfd060c33df36241",
               "references": [{"registry": "registry.diverge.network", "name": "ronald/grok-bot-unofficial-tool"}]},
     "extra_memory": 0,
     "extra_disk": 0,
     "arguments": {"account_name": "<a name for the account>"},
     "expose": [{"door": "api", "provider": {"issuer": "<the provider's issuer>", "subject": "<the provider's subject>"}}],
     "authorizer": "admin"
   }
   ```

2. Make an agent template of this image, with that template's id in two
   places, and one agent from it:

   ```json
   {
     "type": "agent",
     "image": {"digest": "sha256:<this image's digest>",
               "references": [{"registry": "registry.diverge.network", "name": "ronald/grok-bot-unofficial-agent"}]},
     "extra_memory": 0,
     "extra_disk": 0,
     "arguments": {
       "bot_name": "<the Bot's name>",
       "grok_bot_tool": "<the tool template's id>",
       "requests": {"accounts": "all",
                    "agents": {"instances": [], "tags": []},
                    "tools": {"instances": [], "tags": []}}
     },
     "authorizer": "admin",
     "tools": ["<the tool template's id>"]
   }
   ```

   `"admin"` lets the agent and the tool do anything on your
   civilization. To allow each only what it needs, name an authorizer
   tool of yours: see [What it is allowed to do](#what-it-is-allowed-to-do),
   and the same part of the tool's document.
3. A request arrives, in the Diverge viewer or wherever you look at
   your requests. Open its link. It shows a remote desktop with the
   Grok Bot app on it. The first time, the app is downloaded from the
   vendor, which takes a few minutes; the page says so.
4. Sign in. Choose to sign in in the app, press **Open in your
   browser** on the bar that appears, and finish in your own browser.
   You do this once for an account.
5. In the app, make a Bot whose name is exactly the template's
   `bot_name`, if there is none.
6. At the top right of the page, under **Bots to set up**, press
   **Copy** beside the Bot, and paste the instruction to that Bot in
   the app.
7. The Bot connects itself. If the app asks you to allow a command
   while it does, allow it. The request is then withdrawn, and any
   message you sent the agent meanwhile goes through. The request
   takes no answer: only the Bot connected ends it.

**Another Bot of the same account:** make another agent template with
the same `grok_bot_tool` and a different `bot_name`, then do steps 5 to
7. It uses the same desktop and the same sign-in.

## Arguments

All three are required.

- **`bot_name`** is the Bot's name, exactly as the Grok Bot app shows
  it. One template is one Bot.
- **`grok_bot_tool`** is the id of the account's tool template. List
  the same id in the agent template's `tools`: the Bot sets itself up
  with the tool, and the tool's public URL is open only while an agent
  has it.
- **`requests`** is whom the agent may ask for help: to set the Bot
  up, and to decide what the vendor has stopped. It is `"all"`, for
  everyone, or an object of all three of these, each `"all"` or an
  object of two lists. Either list may be empty:

  | member | its lists |
  |---|---|
  | `accounts`: people, and programs that act as one | `identities`, each `{"issuer": "…", "subject": "…"}`, and `tags` |
  | `agents` | `instances`, each `{"template": "<agent template id>", "index": 1}`, and `tags` |
  | `tools` | `instances`, each `{"template": "<tool template id>"}` for a shared tool, with `"owner": {"template": "<agent template id>", "index": 1}` for one agent's own, and `tags` |

  The example asks every account, and no agent or tool. With every
  list empty it asks nobody: the agent then only waits, and you open
  the tool's page yourself.

**More tools for the Bot.** The Bot can use every tool the agent has.
List them in the template's `tools`, or attach them to the agent.

**A new agent for the same Bot**, of a new release of this image or
with other arguments: delete the old agent first, and keep the same
`bot_name` and `grok_bot_tool`. The new agent has the Bot at once, with
nothing to set up again. While the old agent exists, the new one is
refused the name.

## Using it

- **Text only.** A message carrying an image, audio or a file is
  refused, not trimmed.
- **The Bot answers in its own time.** Each message starts work of its
  own in the Bot, and replies come back in the order the work
  finishes, not the order you sent the messages.
- **A run ends ten seconds after the Bot goes idle.** A message sent
  during a run joins that run.
- **What the Bot does on its own is reported too.** The agent keeps
  watching the Bot for as long as it exists. When the Bot does
  something with no run open, someone typing to it in the app or work
  it does by itself, the agent starts a run of its own for it, which
  ends ten seconds after the Bot goes idle again.
- **Only what happens while the agent is connected is reported.**
  Nothing from before the tool started, or from while the agent is
  restarting or reconnecting, is reported later.
- **A problem with the app ends the run.** If the app is signed out or
  stops being seen, the run ends with an error, once, until it is
  seen again.
- **The Bot can use the agent's tools.** Whatever tools and resources
  Diverge serves this agent, the Bot can call and read. Each call and
  its result appear in the agent's output.
- **Make one agent of a template.** Several agents of one template are
  still one Bot, and one of them at a time can watch it.

### When the Bot needs your approval

The vendor stops some of what a Bot does until a person allows it in
the Grok Bot app. When that happens the agent makes a request, with
what the Bot wants to do and a link to the desktop.

- **Decide it in the app**, on the desktop. The request is then
  withdrawn and the Bot goes on.
- **The request takes no answer.** Only deciding the approval in the
  app ends it.
- **A pending approval does not keep a run open.** The run ends ten
  seconds after the Bot goes idle; the request stays until the
  approval is decided, or until the agent loses its connection to the
  tool.
- **If the authorizer refuses the request**, the agent says so in a
  notification and does not ask again. Decide the approval on the
  desktop.

## What the agent emits

| what happens | what the agent emits |
|---|---|
| The Bot takes one of your messages | a user text message, under the message's key |
| The Bot writes | an assistant text message |
| A person types to the Bot in the app | a user text message with no key |
| The Bot calls one of the agent's tools | an assistant tool call, and its tool response |
| The Bot reads one of the agent's resources | an assistant tool call named `resources/read`, and its tool response |
| The Bot's activity changes, or anything else is seen | a notification whose message is `{"kind": …, "value": …}` |
| The Bot can no longer be seen | an error notification, fatal where it ends the run |

**What is not shown:** the Bot's own tools (its shell, its files, its
browser), and what it does between taking a message and writing its
reply.

## What to know before you rely on it

- **The tool reads the Grok Bot app's traffic.** A proxy inside the
  tool's container decrypts what the app sends and receives. That is
  how the agent knows what the Bot wrote. The tool reads the Bots'
  chats and the list of Bots, and writes none of it to disk. Everything
  else passes unread, your sign-in token included. Your password never
  passes it: you sign in in your own browser.
- **Whoever can open the desktop can use your Grok Bot account**, and
  can read each Bot's key from the page. Your civilization decides who
  that is. Allow it with care.
- **Everyone who opens the desktop shares it**, clipboard included.
- **Bots of one account are not walled off from each other.** The
  vendor shows every Bot of an account the same connections. A Bot is
  held to its own agent's tools only by having to state its own name.

## What it is allowed to do

What its template's `authorizer` allows. It makes these requests, and
gives a justification with each:

| request | what for |
|---|---|
| `tools/api`, of the tool `grok_bot_tool` names | to wait for the Bot to be set up, to watch it, and to send it messages |
| `requests/create` | to have a person set the Bot up, and decide an approval it is waiting on |
| `accounts/list`, `agents/list` or `tools/list` | only where `requests` says `"all"` of that kind and not of the others: to find them |

- **An authorizer tool** of yours that allows these, and no more, is
  the safe choice.
- **`"admin"`** allows them, and everything else on your civilization.
- **`"none"`** keeps the agent from its Bot, so every run fails.

The Bot uses the agent's tools through the tool, so it is the tool's
own authorizer that allows that, and the authorizers of those tools
that decide what they may do.

## What it keeps

Nothing. The conversation is the Bot's, in your Grok Bot account. The
sign-in and the Bot's setup are kept by the tool.

## If something is wrong

| what you see | what to do |
|---|---|
| A message waits and nothing happens | The Bot is not connected. Open the request's link and do steps 4 to 7 of the setup. |
| No request arrives | `requests` names nobody who looks at their requests. |
| The run fails with "not authorized to use its Grok Bot tool" | The agent's `authorizer` refused, and what it said follows. Allow `tools/api` on the tool, and message the agent again. |
| The run fails with "not authorized to" make a request | The agent's `authorizer` refused, and what it said follows. Allow `requests/create`, or have `requests` name nobody, and message the agent again. |
| The run fails with "no tool made from the template" | List the tool's template in the agent template's `tools`. |
| The run fails, and says the `bot_name` is taken | An agent of another template is that Bot. Delete that agent, or give this one a different `bot_name`. |
| The run fails, and says the agent that has the `bot_name` could not be looked for | The tool's `authorizer` refused, and what it said follows. Allow it `agents/list`. |
| The run fails, and says nobody is signed in | Open the desktop and sign in, as in step 4. |
| The run fails, and says the app could not be installed or keeps exiting | The tool's container must reach the vendor's download hosts and the Debian mirrors. The message says what failed. |
| The run fails, and says the webhook could not be called | Check in the app that the Bot's routine, and its webhook, are still there. |
