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
  install it or make it: the agent declares it. It asks for 2 GiB of
  memory and 4 GiB of disk.

## Set it up

1. Make an agent template of this image with the arguments below, and
   one agent of the template.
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
   withdrawn and your waiting message goes through.

**Another Bot of the same account:** make another template with the
same `account_name` and a different `bot_name`, then do steps 5 to 7.
It uses the same desktop and the same sign-in.

## Arguments

```json
{
  "account_name": "<a name for the account>",
  "bot_name": "<the Bot's name>",
  "provider": { "issuer": "…", "subject": "…" },
  "requests": [
    {"accounts": {"actions": ["request"], "within": "any"}}
  ]
}
```

- **`account_name`** is a name you choose for the Grok Bot account. It
  is a label and not a credential. Give every agent of one account the
  same name, and each account a different one: agents with the same
  name share one desktop and one sign-in.
- **`bot_name`** is the Bot's name, exactly as the Grok Bot app shows
  it. One template is one Bot. Two templates cannot name the same Bot.
- **`provider`** is the provider that gives the public URL, by its
  identity as the daemon knows it.
- **`requests`** is whom the agent may ask for help: to set the Bot
  up, and to allow something the vendor has stopped. Each entry is a
  Diverge grant whose only action is `request`, over `accounts`,
  `agents`, `standalone_tools` or `dependency_tools`, with any reach
  Diverge has as its `within`. The example asks every account. An empty
  list asks nobody: the agent then only waits, and you open the
  desktop yourself.

Nothing secret is among the arguments.

## Using it

- **Text only.** A message carrying an image, audio or a file is
  refused, not trimmed.
- **The Bot answers in its own time.** Each message starts work of its
  own in the Bot, and replies come back in the order the work
  finishes, not the order you sent the messages.
- **A run ends ten seconds after the Bot goes idle.** A message sent
  during a run joins that run.
- **The first message after a quiet spell is slower.** The tool's
  container is stopped while nothing uses it. A message starts it
  again and waits for the app to come up.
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
- **Answering the request decides nothing.** It is made again a few
  seconds later, until the approval is decided in the app.
- **The run stays open** for as long as an approval is pending.

## What the agent emits

| what happens | what the agent emits |
|---|---|
| The Bot takes one of your messages | a user text message, under the message's key |
| The Bot writes | an assistant text message |
| A person types to the Bot in the app | a user text message with an empty key |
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
