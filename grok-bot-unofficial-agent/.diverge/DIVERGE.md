---
{
  "type": "agent",
  "name": "grok-bot-unofficial-agent",
  "description": "Unofficial. Hands each message to your own Grok Bot, through its own tool, and streams back what the Bot writes and does. Text only.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Which Grok Bot the agent is: the account it belongs to, its name,\nwhere it is reached from outside, and whom the agent may ask to\nset it up. Every argument is required, and any other is refused.",
    "type": "object",
    "properties": {
      "account_name": {
        "description": "A name for the Grok Bot account the agent's Bot belongs to,\nchosen by whoever makes the agents: any text that is not empty.\nIt is a label and not a credential. Agents with the same\naccount share one tool; a different account is a different\ntool.",
        "type": "string",
        "minLength": 1
      },
      "bot_name": {
        "description": "The name of the agent's Bot, as the Grok Bot app shows it: any\ntext that is not empty. One name is one agent template's: a\nsecond template that names a Bot another has is refused by the\ntool. The tool reads it from the template, the Bot gives it\nwith every tool it calls, and the agent sends it with every\nturn. Nothing checks it against the vendor.",
        "type": "string",
        "minLength": 1
      },
      "provider": {
        "description": "The provider the tool's API is exposed on, at a public URL: its\nidentity, as the civilization knows it. It must be connected and\noffer `expose`, or the agent is not registered. The last part\nof the URL is the civilization's to derive. Agents that name another\nprovider have another tool.",
        "$ref": "#/$defs/Peer"
      },
      "requests": {
        "description": "Whom the agent may ask to set its Bot up, and to allow what the\nvendor has stopped: a list, each an object of one member, named\nfor a kind, whose value is how far into the kind the agent\nreaches, as `{\"accounts\": \"any\"}`. While its Bot has no webhook\nthe agent makes a request, and it reaches whoever these reach,\nand nobody else. With none, nobody is asked, and the agent only\nwaits for the Bot to be set up.",
        "type": "array",
        "items": {
          "$ref": "#/$defs/Request"
        }
      }
    },
    "additionalProperties": false,
    "required": [
      "account_name",
      "bot_name",
      "provider",
      "requests"
    ],
    "examples": [
      {
        "account_name": "my Grok Bot account",
        "bot_name": "Scout",
        "provider": {
          "issuer": "https://identity.diverge.network",
          "subject": "ronald.provider"
        },
        "requests": [
          {
            "accounts": "any"
          }
        ]
      }
    ],
    "$defs": {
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
      "Request": {
        "description": "Some of what a civilization has that the agent may make a request of: an\nobject of one member, named for the kind, whose value is how far\ninto the kind the agent reaches, as the civilization states a reach of\nthat kind.\n\n```json\n{\"accounts\": \"any\"}\n{\"agents\": {\"any_tags\": [\"oncall\"]}}\n```\n\nIt is the civilization's own grant to make a request, with the one action\nthis agent has a use for left unsaid.",
        "oneOf": [
          {
            "description": "Accounts, which are people at their viewers: `\"any\"`, a list as\n`{\"identities\": [{\"issuer\": \"…\", \"subject\": \"…\"}]}`, or tags.",
            "type": "object",
            "properties": {
              "accounts": {
                "$ref": "#/$defs/Reach_AccountsListed"
              }
            },
            "required": [
              "accounts"
            ],
            "additionalProperties": false
          },
          {
            "description": "Agents: `\"any\"`, a list as `{\"agents\": [{\"template\": \"…\",\n\"index\": 0}]}`, or tags.",
            "type": "object",
            "properties": {
              "agents": {
                "$ref": "#/$defs/AgentsWithin"
              }
            },
            "required": [
              "agents"
            ],
            "additionalProperties": false
          },
          {
            "description": "Tools: `\"any\"`, `\"attached\"` for the tools the agent has, a\nlist as `{\"tools\": [{\"template\": \"…\", \"owner\": \"template\"}]}`,\nor tags.",
            "type": "object",
            "properties": {
              "tools": {
                "$ref": "#/$defs/ToolsWithin"
              }
            },
            "required": [
              "tools"
            ],
            "additionalProperties": false
          }
        ]
      },
      "Reach_AccountsListed": {
        "anyOf": [
          {
            "type": "string",
            "const": "any"
          },
          {
            "$ref": "#/$defs/AccountsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "AccountsListed": {
        "description": "Exactly the accounts listed, as a grant's `within` names them: the\nobject `{\"identities\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is an account by its identity, the issuer and the subject the civilization admits it by.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "identities": {
            "description": "The accounts reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Peer"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "identities"
        ]
      },
      "Tags": {
        "description": "Which of a kind a grant reaches, by their tags: those carrying\nevery one of `all_tags` and any one of `any_tags`. A member that\nis empty is absent, and passes everything; both empty is every one\nof the kind, which `\"any\"` says more plainly. Read as a TEST, as\nthe civilization reads a `within`: a thing passes when it passes every\nmember given. The two words are the ones every list filter of the\ncivilization's already has, so a grant here and a grant of the civilization's\nread tags the same way. No other member decodes: a `within` that\nnamed something beside its tags would otherwise read as no tags at\nall, which is everything, and a grant must never widen by being\nmisread. Naming records is the other form of a\n[`Reach`](super::Reach), and is never written with this one.",
        "type": "object",
        "properties": {
          "all_tags": {
            "description": "Every one of these among the thing's tags. Absent when empty,\nand then any tags.",
            "type": "array",
            "items": {
              "type": "string"
            }
          },
          "any_tags": {
            "description": "Any one of these among the thing's tags; with `all_tags`, both\nhold. Absent when empty, and then any tags.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "additionalProperties": false
      },
      "AgentsWithin": {
        "anyOf": [
          {
            "type": "string",
            "const": "any"
          },
          {
            "type": "string",
            "const": "attached"
          },
          {
            "type": "string",
            "const": "self"
          },
          {
            "type": "string",
            "const": "never_active"
          },
          {
            "$ref": "#/$defs/AgentsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "AgentsListed": {
        "description": "Exactly the agents listed, as a grant's `within` names them: the\nobject `{\"agents\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a [`Key`]: the template and index that are one agent's on the civilization holding it.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "agents": {
            "description": "The agents reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Key"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "agents"
        ]
      },
      "Key": {
        "description": "One agent a grant reaches, by what names it once and for all on the\ncivilization that holds it: the template it was made from and its number\namong every agent that civilization ever made from that template. The\npair is given to nothing else ever, so a listed agent that is\ndeleted is reached by nothing after. No name is carried: a name is\noptional and may be given again, and a grant must not come to reach\nanother agent by one being renamed. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the agent was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The agent's number among all agents the civilization ever made from\nthat template.",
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
      "ToolsWithin": {
        "anyOf": [
          {
            "type": "string",
            "const": "any"
          },
          {
            "type": "string",
            "const": "attached"
          },
          {
            "type": "string",
            "const": "self"
          },
          {
            "$ref": "#/$defs/ToolsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "ToolsListed": {
        "description": "Exactly the tools listed, as a grant's `within` names them: the\nobject `{\"tools\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a\n[`Key`]: the tool's template and whose the tool is.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "tools": {
            "description": "The tools reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/ToolKey"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "tools"
        ]
      },
      "ToolKey": {
        "description": "One tool a grant reaches, by what names it once and for\nall on the civilization that holds it: the tool template it is made\nfrom, and whose it is. One JSON object,\n`{\"template\":…,\"owner\":…}`. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The tool template, by id.",
            "type": "string"
          },
          "owner": {
            "description": "Whose the tool is: see [`Owner`].",
            "$ref": "#/$defs/ToolKeyOwner"
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "owner"
        ]
      },
      "ToolKeyOwner": {
        "description": "Whose a listed tool is: the one agent it is for, or\nnobody in particular. Externally tagged on the wire, snake case:\n`{\"agent\":{\"template\":…,\"index\":…}}`, or the string `\"template\"`. An\nagent is named by its template and index and never by its name,\nwhich may be given again. A tool another civilization runs has no form\nhere: no list names one.",
        "oneOf": [
          {
            "description": "The one agent, once and for all: a tool's whose\ntemplate's image's `scope` is `instance`.",
            "type": "object",
            "properties": {
              "agent": {
                "$ref": "#/$defs/Key"
              }
            },
            "required": [
              "agent"
            ],
            "additionalProperties": false
          },
          {
            "description": "Nobody in particular: a tool's whose template's image's\n`scope` is `template`.",
            "type": "string",
            "const": "template"
          }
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

## What you need

- **A Grok Bot account.**
- **A provider that is connected and offers `expose`.** The Bot reaches
  the agent's tools at a public URL, which the provider gives.
- **A provider that pulls from `registry.diverge.network`**, which the
  default one does.
- **Room for the agent's tool.** The agent brings a second container,
  `grok-bot-unofficial-tool`, which runs the Grok Bot app. You do not
  install it or make it: it comes with the agent. It asks for 2 GiB of
  memory and 4 GiB of disk.

## Set it up

1. Make an agent template of this image with the arguments below, and
   one agent of the template:

   ```bash
   diverge run agents templates create '{
     "image": {"digest": "sha256:<this image's digest>",
               "references": [{"registry": "registry.diverge.network", "name": "ronald/grok-bot-unofficial-agent"}]},
     "extra_memory": 0,
     "extra_disk": 0,
     "arguments": {
       "account_name": "<a name for the account>",
       "bot_name": "<the Bot's name>",
       "provider": {"issuer": "<the provider's issuer>", "subject": "<the provider's subject>"},
       "requests": [{"accounts": "any"}]
     }
   }'
   # {"created":"<agent template id>"}
   diverge run agents create '{"template":"<agent template id>","name":"<name>"}'
   ```

2. Message the agent. The message waits: the Bot is not connected yet.
3. A request arrives, in the Diverge viewer or wherever you listen for
   requests. Open its link. It shows a remote desktop with the Grok
   Bot app on it. The first time, the app is downloaded from the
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
   while it does, allow it. Within a few seconds the request is
   withdrawn and your waiting message goes through. The request takes
   no answer: only the Bot connected ends it.

**Another Bot of the same account:** make another template with the
same `account_name` and a different `bot_name`, then do steps 5 to 7.
It uses the same desktop and the same sign-in.

## Arguments

```json
{
  "account_name": "<a name for the account>",
  "bot_name": "<the Bot's name>",
  "provider": { "issuer": "…", "subject": "…" },
  "requests": [{ "accounts": "any" }]
}
```

- **`account_name`** is a name you choose for the Grok Bot account. It
  is a label and not a credential. Give every agent of one account the
  same name, and each account a different one: agents with the same
  name share one desktop and one sign-in.
- **`bot_name`** is the Bot's name, exactly as the Grok Bot app shows
  it. One template is one Bot. Two templates cannot name the same Bot.
- **`provider`** is the provider that gives the public URL, by its
  identity as the civilization knows it.
- **`requests`** is whom the agent may ask for help: to set the Bot
  up, and to allow something the vendor has stopped. Each entry is an
  object of one member, named for a kind, `accounts`, `agents` or
  `tools`, whose value is any reach Diverge has for that kind, as
  `{"agents": {"any_tags": ["oncall"]}}`. The example asks every
  account. An empty list asks nobody: the agent then only waits, and
  you open the desktop yourself.

Every argument is required, and any other is refused. Nothing secret
is among them.

**More tools for the Bot.** The Bot can use every tool the agent has.
Give the agent one with the tool's template id:

```bash
diverge run agents edit '{"agent":{"name":"<name>"},"patch":[{"op":"add","path":"/tools/<tool template id>","value":{}}]}'
```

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
  still one Bot.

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
  approval is decided, or until the agent loses its connection to its
  tool.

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
  can read each Bot's key from the page. Diverge decides who that is,
  by its `frontend` grant. Grant it with care.
- **Everyone who opens the desktop shares it**, clipboard included.
- **Bots of one account are not walled off from each other.** The
  vendor shows every Bot of an account the same connections. A Bot is
  held to its own agent's tools only by having to state its own name.
- **What the agent itself may do:** call its own tool's API, and make
  the requests its `requests` argument grants. Nothing else.

## If something is wrong

| what you see | what to do |
|---|---|
| A message waits and nothing happens | The Bot is not connected. Open the request's link and do steps 5 to 7 of the setup. |
| The run fails, and says nobody is signed in | Open the desktop and sign in, as in step 4. |
| The run fails, and says the app could not be installed or keeps exiting | The tool's container must reach the vendor's download hosts and the Debian mirrors. The message says what failed. |
| The run fails, and says the Bot's name is taken | Another template names the same Bot. Give this one a different `bot_name`. |
| The run fails, and says the webhook could not be called | Check in the app that the Bot's routine, and its webhook, are still there. |
| No request arrives | The `requests` argument reaches nobody who is listening. |
