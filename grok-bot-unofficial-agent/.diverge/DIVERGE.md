---
{
  "type": "agent",
  "name": "grok-bot-unofficial-agent",
  "description": "Unofficial. Hands each message to your own Grok Bot, through its own tool, and streams back what the Bot writes and does. Text only.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Grok Bot agent is made with.\n\nThe agent is a thin wrapper: Grok Bot is reached from a tool\ncontainer of its own, the `grok-bot-unofficial-tool` image, which\nthe agent declares as its one dependency. Which image that is, the\nagent's own image states: a release of the agent is for one release\nof the tool, by its digest. The agent must be told which account it\nis for. One tool is one Grok Bot account: every agent of one image\nmade with the same `account_name` shares one container, and agents\nof another account have another. Every member is required, and any other member is refused,\nso a misspelled setting is never silently ignored.\n\nAn agent template is one Bot, named by `bot_name`. Which Bot the\nagent's turns reach is that Bot's webhook, which the Bot sets\nitself, in the tool, once a person has given it the instruction\nthe tool's frontend shows.",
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
        "description": "The provider the tool's API is exposed on, at a public URL: its\nidentity, as the daemon knows it. It must be connected and\noffer `expose`, or the agent is not registered. The last part\nof the URL is the daemon's to derive. Agents that name another\nprovider have another tool.",
        "$ref": "#/$defs/Peer"
      },
      "requests": {
        "description": "Whom the agent may ask to set its Bot up: the grants it holds\nfor that, each a [`Request`]. While its Bot has no webhook the\nagent makes a request of everyone, and it reaches whoever these\ngrants reach, and nobody else. With none, nobody is asked, and\nthe agent only waits for the Bot to be set up.",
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
    "$defs": {
      "Peer": {
        "description": "The identity the other end's token established: its issuer and its\nsubject, as its [`Authenticator`](super::Authenticator) verified\nthem.\n\nThe one identity of every party: a daemon's account, a provider a\ndaemon is connected to, a daemon a provider serves. On the wire, as\nJSON, `{\"issuer\": …, \"subject\": …}`.",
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
        "description": "One grant to make a request: of the accounts, the agents, the\nstandalone tools or the dependency tools it reaches.\n\nIt is the daemon's own grant, held to the one action this agent\nhas a use for. On the wire it is what the daemon's is: an object of\none member, named for the kind, holding `actions` and `within`.\n\n```json\n{\"accounts\": {\"actions\": [\"request\"], \"within\": \"any\"}}\n{\"agents\": {\"actions\": [\"request\"], \"within\": {\"any_tags\": [\"oncall\"]}}}\n```\n\n`within` is the daemon's reach for that kind, as it is: `\"any\"`,\nthe tags object, the kind's own list, and the kind's own words.",
        "oneOf": [
          {
            "description": "Of accounts.",
            "type": "object",
            "properties": {
              "accounts": {
                "$ref": "#/$defs/RequestOverReach_AccountsListed"
              }
            },
            "required": [
              "accounts"
            ],
            "additionalProperties": false
          },
          {
            "description": "Of agents.",
            "type": "object",
            "properties": {
              "agents": {
                "$ref": "#/$defs/RequestOverAgentsWithin"
              }
            },
            "required": [
              "agents"
            ],
            "additionalProperties": false
          },
          {
            "description": "Of standalone tools.",
            "type": "object",
            "properties": {
              "standalone_tools": {
                "$ref": "#/$defs/RequestOverStandaloneToolsWithin"
              }
            },
            "required": [
              "standalone_tools"
            ],
            "additionalProperties": false
          },
          {
            "description": "Of dependency tools.",
            "type": "object",
            "properties": {
              "dependency_tools": {
                "$ref": "#/$defs/RequestOverDependencyToolsWithin"
              }
            },
            "required": [
              "dependency_tools"
            ],
            "additionalProperties": false
          }
        ]
      },
      "RequestOverReach_AccountsListed": {
        "description": "What a [`Request`] holds of its kind: the action, and how far it\nreaches. Any other member is refused.",
        "type": "object",
        "properties": {
          "actions": {
            "description": "The actions granted: `request`, and no other.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Action"
            },
            "minItems": 1
          },
          "within": {
            "description": "How far the grant reaches, as the daemon states a reach of\nthis kind.",
            "$ref": "#/$defs/Reach_AccountsListed"
          }
        },
        "additionalProperties": false,
        "required": [
          "actions",
          "within"
        ]
      },
      "Action": {
        "description": "The one action a [`Request`] grants. Snake case on the wire:\n`\"request\"`.",
        "oneOf": [
          {
            "description": "Make a request of them.",
            "type": "string",
            "const": "request"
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
        "description": "Exactly the accounts listed, as a grant's `within` names them: the\nobject `{\"identities\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is an account by its identity, the issuer and the subject the daemon admits it by.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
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
        "description": "Which of a kind a grant reaches, by their tags: those carrying\nevery one of `all_tags` and any one of `any_tags`. A member that\nis empty is absent, and passes everything; both empty is every one\nof the kind, which `\"any\"` says more plainly. Read as a TEST, as\nthe daemon reads a `within`: a thing passes when it passes every\nmember given. The two words are the ones every list filter of the\ndaemon's already has, so a grant here and a grant of the daemon's\nread tags the same way. No other member decodes: a `within` that\nnamed something beside its tags would otherwise read as no tags at\nall, which is everything, and a grant must never widen by being\nmisread. Naming records is the other form of a\n[`Reach`](super::Reach), and is never written with this one.",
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
      "RequestOverAgentsWithin": {
        "description": "What a [`Request`] holds of its kind: the action, and how far it\nreaches. Any other member is refused.",
        "type": "object",
        "properties": {
          "actions": {
            "description": "The actions granted: `request`, and no other.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Action"
            },
            "minItems": 1
          },
          "within": {
            "description": "How far the grant reaches, as the daemon states a reach of\nthis kind.",
            "$ref": "#/$defs/AgentsWithin"
          }
        },
        "additionalProperties": false,
        "required": [
          "actions",
          "within"
        ]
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
        "description": "Exactly the agents listed, as a grant's `within` names them: the\nobject `{\"agents\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a [`Key`]: the template and index that are one agent's on the daemon holding it.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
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
        "description": "One agent a grant reaches, by what names it once and for all on the\ndaemon that holds it: the template it was made from and its number\namong every agent that daemon ever made from that template. The\npair is given to nothing else ever, so a listed agent that is\ndeleted is reached by nothing after. No name is carried: a name is\noptional and may be given again, and a grant must not come to reach\nanother agent by one being renamed. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the agent was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The agent's number among all agents the daemon ever made from\nthat template.",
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
      "RequestOverStandaloneToolsWithin": {
        "description": "What a [`Request`] holds of its kind: the action, and how far it\nreaches. Any other member is refused.",
        "type": "object",
        "properties": {
          "actions": {
            "description": "The actions granted: `request`, and no other.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Action"
            },
            "minItems": 1
          },
          "within": {
            "description": "How far the grant reaches, as the daemon states a reach of\nthis kind.",
            "$ref": "#/$defs/StandaloneToolsWithin"
          }
        },
        "additionalProperties": false,
        "required": [
          "actions",
          "within"
        ]
      },
      "StandaloneToolsWithin": {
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
            "$ref": "#/$defs/StandaloneToolsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "StandaloneToolsListed": {
        "description": "Exactly the standalone tools listed, as a grant's `within` names them: the\nobject `{\"tools\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a [`Key`]: the template and index that are one tool's on the daemon holding it.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "tools": {
            "description": "The standalone tools reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/StandaloneToolKey"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "tools"
        ]
      },
      "StandaloneToolKey": {
        "description": "One standalone tool a grant reaches, by what names it once and for\nall on the daemon that holds it: the template it was made from and\nits number among every tool that daemon ever made from that\ntemplate. The pair is given to nothing else ever, so a listed tool\nthat is deleted is reached by nothing after. No name is carried: a\nname is optional and may be given again, and a grant must not come\nto reach another tool by one being renamed. No other member\ndecodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the tool was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The tool's number among all tools the daemon ever made from\nthat template.",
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
      "RequestOverDependencyToolsWithin": {
        "description": "What a [`Request`] holds of its kind: the action, and how far it\nreaches. Any other member is refused.",
        "type": "object",
        "properties": {
          "actions": {
            "description": "The actions granted: `request`, and no other.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Action"
            },
            "minItems": 1
          },
          "within": {
            "description": "How far the grant reaches, as the daemon states a reach of\nthis kind.",
            "$ref": "#/$defs/DependencyToolsWithin"
          }
        },
        "additionalProperties": false,
        "required": [
          "actions",
          "within"
        ]
      },
      "DependencyToolsWithin": {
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
            "$ref": "#/$defs/DependencyToolsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "DependencyToolsListed": {
        "description": "Exactly the dependency tools listed, as a grant's `within` names them: the\nobject `{\"tools\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a [`Key`]: the dependency template and whose the tool is.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "tools": {
            "description": "The dependency tools reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/DependencyToolKey"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "tools"
        ]
      },
      "DependencyToolKey": {
        "description": "One dependency tool a grant reaches, by what names it once and for\nall on the daemon that holds it: the dependency template it runs\nfrom, and whose it is. One JSON object,\n`{\"template\":…,\"owner\":…}`. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The dependency template, by id.",
            "type": "string"
          },
          "owner": {
            "description": "Whose the tool is: see [`Owner`].",
            "$ref": "#/$defs/DependencyToolKeyOwner"
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "owner"
        ]
      },
      "DependencyToolKeyOwner": {
        "description": "Whose a listed dependency tool is: the one agent it is for, or\nnobody in particular. Externally tagged on the wire, snake case:\n`{\"agent\":{\"template\":…,\"index\":…}}`, or the string `\"template\"`. An\nagent is named by its template and index and never by its name,\nwhich may be given again.",
        "oneOf": [
          {
            "description": "The one agent, once and for all: a tool's whose\ntemplate's `scope` is `instance`.",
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
            "description": "Every agent that declares the template: a tool's whose\ntemplate's `scope` is `template`.",
            "type": "string",
            "const": "template"
          }
        ]
      }
    }
  },
  "memory": 268435456,
  "disk": 1073741824,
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

An agent that hands its messages to **your own Grok Bot**. This image
is not made, endorsed or supported by the makers of Grok Bot. You need
your own Grok Bot account, and its terms apply to you.

The agent is a thin wrapper. Grok Bot is reached from a second
container, the **`grok-bot-unofficial-tool`** tool, which this agent
declares as its one dependency and reaches over the tool's API.

- **One tool is one Grok Bot account.** Every agent of this image made
  with the same `account_name` shares one tool container; agents of
  another account have another. That matches the app, which signs in
  once.
- **Which tool, the image states.** A release of this agent is for one
  release of `grok-bot-unofficial-tool`, named by its digest in the
  agent's own program, and fetched from
  `registry.diverge.network/ronald/grok-bot-unofficial-tool`. It is no
  argument: there is nothing to get wrong.
- **The tool is lazy.** It runs only while something uses it. A run
  that starts it waits for the Grok Bot app to come up before it posts,
  so a first message is slower than the ones after it.
- **One agent template is one Bot**, named by `bot_name`. Make one
  agent of a template: several are still one Bot.
- **Which Bot** the agent speaks to is that Bot's webhook, which the
  Bot sets itself, in the tool. A person gives it the instruction once.
- **A run** opens the Bot's run in the tool, which posts the messages'
  text to the webhook and then streams what it sees of the Bot. The
  agent emits each thing the tool sees as the Diverge chunks it is. A
  message sent during a run is put into it.
- **A run ends ten seconds after the Bot goes idle**: not in a turn,
  no routine of its running, no call of its waiting, no approval
  pending.
- **A Bot not set up yet holds every message.** From the moment it is
  registered the agent pings its tool every three seconds. While the
  Bot has no webhook, no run opens: a message waits, and is not
  refused. The agent goes on by itself once the Bot has set its
  webhook.
- **Meanwhile it asks.** While it waits, the agent keeps a request
  standing with whoever its `requests` grants reach: one sentence, and
  a link that opens the tool's frontend. It needs no answer: the agent
  withdraws it once the Bot is set up, and makes it again if someone
  answers and the Bot still is not.
- **An approval is asked for too.** When the vendor stops the Bot
  until a person allows something, the agent makes a request of it,
  with the same link. See below.
- **The Bot uses the agent's tools.** The tool serves each Bot an MCP
  server of its own, which answers with what the daemon serves this
  agent. See the tool's document.
- **Text only.** A message carrying an image, audio or a file is
  refused, not trimmed.
- **A failure is known at once.** If the webhook cannot be called, the
  run is refused with why, and nothing is streamed.

## What a run emits

The tool streams what it sees of the Bot in Grok Bot's own terms, one
item at a time (see the tool's document). The agent emits each as
this:

| the tool's item | what the agent emits |
|---|---|
| `posted`: the webhook took a message | a user text message, under the message's key |
| `message`: the Bot wrote | an assistant text message |
| `typed`: a person typed to the Bot in the app | a user text message with an empty key |
| `tool_call`, `tool_result`: the Bot called one of the agent's tools | an assistant tool call, and its tool response |
| `tool_refused`: a call the tool turned away | an assistant tool call, and at once its tool response, an error saying why |
| `resource_read`, `resource_result`: the Bot read one of the agent's resources | an assistant tool call named `resources/read`, with `{"uri": …}`, and its tool response, the contents as embedded resources |
| `activity`, `event`, `other`, `error` | a notification whose message is `{"kind": …, "value": …}` |
| `approval` | no chunk: a request, below |

- **A notification's `kind`** is the item's type, and its `value` the
  rest of the item: for `activity`, `{"kind": "thinking" or "tool",
  "tool": …, "label": …}`; for `event`, the vendor's event; for
  `other`, `{"kind": <the vendor's kind>, "entry": …}`; for `error`,
  `{"kind": "unseen" or "unknown", "message": …}`.
- **An `error` is fatal only where nothing follows it.** The agent
  holds it: where another item comes after, the error is emitted
  first, not fatal; where the tool's stream ends on it, it is emitted
  fatal.
- **Anything the agent does not know** is a notification of kind
  `unknown`, with the tool's item whole.
- **What is not seen:** the Bot's own tools (its shell, its files, its
  browser), and what a routine of its does while it works.

## Approvals

The vendor stops some of what a Bot does until a person allows it in
the Grok Bot app. The run stays open while one is pending.

- **The agent makes a request**, to whoever its `requests` grants
  reach: that an approval is required for the Bot, the vendor's
  summary and reason, the command in question, and a link that opens
  the tool's frontend, where the app is.
- **Deciding it in the app withdraws the request.**
- **Answering the request decides nothing.** One that is answered,
  with the approval still pending, is made again three seconds later,
  and so on until the approval is decided.
- **The run ending withdraws it.**

## Arguments

```json
{
  "account_name": "<a name for the account>",
  "bot_name": "<the Bot's name>",
  "provider": { "issuer": "…", "subject": "…" },
  "requests": [
    {"accounts":         {"actions": ["request"], "within": "any"}},
    {"agents":           {"actions": ["request"], "within": "any"}},
    {"standalone_tools": {"actions": ["request"], "within": "any"}},
    {"dependency_tools": {"actions": ["request"], "within": "any"}}
  ]
}
```

- **`account_name`** is a name you choose for the Grok Bot account the
  Bot belongs to. It is a label and not a credential. Give every agent
  of one account the same name, and each account a different one.
- **`bot_name`** is the name of the agent's Bot. One name is one agent
  template's: the tool refuses a second template that names a Bot
  another has. The Bot gives it with every tool it calls.
- **`provider`** is the provider the tool's API is exposed on, at a
  public URL, by its identity as the daemon knows it. It must be
  connected and offer `expose`, or the agent is not registered. The
  daemon derives the last part of the URL, which
  `diverge run dependency-tools list` shows. Agents that name another
  provider have another tool.
- **`requests`** is whom the agent may ask, to set its Bot up and to
  decide an approval: a list of
  Diverge's own grants, each over accounts, agents, standalone tools or
  dependency tools, with `request` as its only action and any reach
  Diverge has as its `within` (`"any"`, tags, a list, or the kind's own
  words). The example above asks everyone on the daemon. An empty list
  asks nobody, and the agent only waits. **Only request grants fit**:
  the schema admits nothing else, so a template that tries to give the
  agent another power here does not register.

No webhook is among the arguments, so nothing secret is in the agent's
template.

## What it asks of the daemon

Declared at its registration:

```json
[{"dependency_tools": {"actions": ["api"], "within": "attached"}}]
```

- **`api` over the dependency tools attached to it**, which is its tool
  and nothing else. This one is the image's own.
- **Each grant of `requests`**, as the template states it. Nothing else.

## Setting it up

1. Use a provider that pulls from `registry.diverge.network`, which
   the default one does: the tool's image is fetched from there by its
   digest.
2. Make an agent template of this image with the arguments above, and
   one agent of the template.
3. Start the agent, by messaging it. The message waits: the Bot has no
   webhook yet.
4. A request arrives, in the Diverge viewer or wherever you listen for
   them. Its link opens the tool's frontend.
5. Sign in to the Grok Bot app there if it is not signed in, and make
   a Bot of the agent's `bot_name` if there is none. At the top right,
   under **Bots to set up**, copy the Bot's instruction and paste it
   to that Bot in the app.
6. The Bot adds its MCP server and registers its webhook. Within a few
   seconds the request is withdrawn, the waiting message goes through,
   and the Bot leaves the list.

An agent or a tool that hears the request can open the frontend too,
where the daemon grants it: the tool turns no caller away.
