# Run items

What the tool's run stream sends back, item by item, and when a run
ends.

This is what the tool does, in `grok-bot-unofficial-tool`, and what
the agent makes of it, in `grok-bot-unofficial-agent`.

## The idea

- **The tool reports what happened, in Grok Bot's terms.** One item per
  thing seen. Nothing is merged, summarised or dropped to fit Diverge's
  format.
- **The agent converts.** It maps each item to Diverge's run chunks. An
  item with no natural chunk becomes a notification that carries the
  item whole, so no information is lost on the way.
- **An item is sent the moment it is known.** A posted message when the
  webhook accepts it; a tool call when it arrives and again when its
  result goes out; everything else as it comes off the app's traffic.

## Where items come from

| source | what it is | needs the app open |
|---|---|---|
| the tool itself | what the tool did: posted a message, lost sight of the Bot | no |
| the MCP proxy | the Bot's calls to the agent's tools, through the Bot's MCP server | no |
| the transcript stream | the app's live stream of every Bot's chat: messages and state | yes |

The transcript stream is read from the Grok Bot app's own traffic, as
it passes the proxy in the tool's container. None of it is written to
a file. A run is refused, or ended with an `error`, when the app's
traffic cannot be seen.

## The shape

`POST /api/run` takes `{"bot_name": …, "timeout": …, "messages": […]}`
and answers with server-sent events. Each event's data is one item: a
JSON object with a `type`, and the members that type has. Every item
also carries `at`, the time the tool learned of it, in milliseconds. A
member the vendor did not give is absent.

## The items

| `type` | source | when | members |
|---|---|---|---|
| `posted` | the tool | the webhook accepted one of the run's messages | `key`: the message's key, as the agent sent it; `text`: what was posted; `worker`: the id the webhook answered with |
| `message` | transcript stream | the Bot writes a text message | `id`: the vendor's, such as `t1s3`; `request`: the vendor's id for the turn; `text`; `written_at` |
| `activity` | transcript stream | the chat's current activity changes | `kind`: `thinking` or `tool`; `tool`: the tool's name where there is one; `label`: the short line the app shows, such as "is running the shell script" |
| `approval` | transcript stream | the vendor asks the person to allow something, and again when it is decided | `id`; `surface`: such as `box_shell`; `summary`; `reason`; `caution`: such as `shares_data`; `status`: `pending`, then `approved`; `command`: what would run |
| `typed` | transcript stream | a person types to the Bot in the app during the run | `id`; `text`; `written_at` |
| `event` | transcript stream | the vendor records an event in the chat | `event`: the vendor's object whole, such as a routine created |
| `other` | transcript stream | any other kind of chat entry | `kind`: the vendor's; `entry`: the vendor's object whole |
| `tool_call` | MCP proxy | a call reaches the Bot's MCP server | `call`: an id the tool makes; `name`; `arguments`: the tool's own arguments, unwrapped |
| `tool_result` | MCP proxy | that call's result goes back to the Bot | `call`; `is_error`; `content`: the result as the agent's tool returned it; `structured_content`, where it has any |
| `tool_refused` | MCP proxy | a call is refused before it reaches the agent | `call`: an id the tool makes; `name`; `arguments`: what the Bot gave; `why` |
| `resource_read` | MCP proxy | the Bot asks to read one of the agent's resources | `read`: an id the tool makes; `uri` |
| `resource_result` | MCP proxy | that read's answer goes back to the Bot | `read`; `is_error`; `contents`: the resource's contents as the agent returned them, whole |
| `error` | the tool | the run can no longer see the Bot | `kind`: `unseen` or `unknown`; `message` |

Notes on them:

- **`posted`** is sent for the run's first messages and for every
  message put into the run afterwards, one for each message. The
  messages of one post share a `worker`. A message the webhook refuses
  is not an item: it is the refusal of the request that carried it.
- **The five MCP items are tied to the Bot, not to a worker.** Nothing
  in a call says which of the Bot's workers made it.
- **A resource read is a pair, as a tool call is.** `resource_read`
  says what was asked for, and `resource_result` carries the body. The
  agent can map the pair to a tool call and its response.
- **`activity` covers the chat only.** A worker's own activity never
  reaches the stream. The vendor states a Bot's whole state again every
  few seconds while nothing changes; an item is sent only when the
  activity is not the last one sent to that run.
- **An `approval` comes twice.** The vendor sends the same chat entry
  again, under the same number, with its status changed, when the
  person decides.
- **`other` is the catch-all.** The vendor has message types beyond
  text: a widget has been seen. They are passed whole until each is
  worth an item of its own. One the vendor changes is sent again.
- **`error`** ends the run. `unseen`: no stream of the app's has been
  open for a minute. `unknown`: a minute after the run opened, the
  app's list of Bots names none of this name.

## What is not an item

- **The Bot's built-in tool calls** (shell, files, browsing). They are
  not in the app's traffic.
- **A worker's messages and activity.** Of a worker the tool knows only
  that one is under way.
- **The key of anything.** No item carries a Bot's key, a webhook's key
  or the sign-in token. Every text of the vendor's has any bearer token
  in it blanked: a person pastes a Bot its key, and an approval quotes
  the command it is asked about.

## When the stream ends

A run ends, with no last item, once the Bot has been idle for the run's
`timeout`, in seconds, at least 10. The Bot is idle when nothing of its
is open:

| open thing | opened by | closed by | safety |
|---|---|---|---|
| chat active | a state marked active | a state not marked active | the state holds for 90 seconds after it was stated |
| background work | a state with the background flag | a state without it | the same |
| a message just posted | the webhook accepting it | the Bot's next state | 30 seconds |
| a proxy call or read | the call arriving | its result going back | none needed: the tool sends the result itself |
| an approval | an entry with status pending, or a state with the approval mark | the entry's status changing, a state without the mark after one with it, or the chat going active again | none: it stays open |

- **Any item sent starts the count again.**
- **A state said again and unchanged** renews its 90 seconds and is no
  item.
- **The Bot is looked at once a second.**

**A message put into a run never meets the run's end.** `POST
/api/enqueue` takes a hold on the run before it posts anything, under
the lock a run ends under, and a hold counts as open. So either the
hold came first and the run goes on, or the run ended first, there is
no hold, the answer is `409` `closed`, and nothing was posted. After
the webhook takes the message, the run goes on for its `timeout` at
the least. Any number of holds are held at once.

A run that ends on an `error` first takes no more holds, waits for
those held, and sends their `posted`, so the `error` is its last item
and no posted message goes untold. Only a run whose reader is gone
ends at once; an enqueue the webhook had already taken then answers
`200`, since `closed` would have the message posted a second time.

Why `timeout` is at least 10: once, a state arrived without the
background flag while a worker was still running, and the next one,
five seconds later, had it again.

## Each Bot's record

The tool keeps a small record of each of its own Bots at all times,
run or no run: the last state, the approvals pending, the calls
waiting, when a message was last posted, and the last chat entry seen.

- **Only the tool's Bots.** The stream carries every Bot of the
  account. A vendor Bot is the tool's where its name, in the app's list
  of Bots, is a `bot_name` the tool serves. The rest is dropped unread.
- **Nothing is kept for a later run.** With no run open, what is seen
  updates the record and is dropped.
- **A record goes with its Bot:** when the tool serves the Bot no more,
  when the vendor's id for that name changes or is listed no more, and
  by itself once nothing is open and its state holds no longer. A Bot
  with no record is idle.

## What the agent makes of them

The agent's run sends `timeout` as 10, and emits each item as this:

| item | Diverge chunk |
|---|---|
| `posted` | a user text message, under the item's `key` |
| `message` | an assistant text message |
| `typed` | a user text message with an empty key, until the SDK's key is optional |
| `tool_call`, `tool_result` | an assistant tool call, and its tool response |
| `tool_refused` | an assistant tool call, and at once its tool response, an error saying why |
| `resource_read`, `resource_result` | an assistant tool call named `resources/read` with `{"uri": …}`, and its tool response, the contents as embedded resources |
| `activity`, `event`, `other` | a notification, `{"kind": …, "value": …}`, not fatal |
| `error` | the same, held: not fatal where anything follows it, fatal where the stream ends on it |
| `approval` | no chunk: a request |
| anything else | a notification of kind `unknown`, the item whole |

**An approval is a Diverge request.** A pending one is asked of
whoever the agent's `requests` grants reach: that an approval is
required, the vendor's summary, reason and command, and a link to the
tool's frontend (`diverge://dependency-tools/<template>/frontend`).
Deciding it in the app withdraws the request. A request that is
answered while the approval is still pending is made again three
seconds later, until it is decided. The run ending withdraws it.

**An enqueue is the tool's to answer.** The agent forwards it and
answers `200` where the tool took it and `409` `closed` where it did
not, whatever the reason, so the proxy opens the next run on that
message and that run reports why.

## What the vendor's frames hold

No schema is published. These were worked out from the app's traffic,
on app 1.6.0, and are in `src/vendor.rs`:

- **The transcript stream** is a sequence of envelopes: a flag byte, a
  four-byte length, and a protobuf message, gzip where the flag says.
- **A state** is at the message's field 6, in that field's own field 1:
  the Bot's id (1), active (2), the activity's kind, tool and label
  (5), the approval mark (6), how long it holds, 90000 ms (8), and the
  background flag (13).
- **A chat entry** is at field 2: the Bot's id (1), and in field 3 the
  entry's number (1) and the vendor's JSON object (3).
- **The list of Bots** has one field 1 for each: its id (2) and its
  name (3).

An update of the app may move any of these. A frame that is not what
is expected is skipped.

## Open questions

1. **Which message belongs to which worker.** Two workers that end
   together are delivered in one turn, as two messages, with nothing
   saying which is whose.
2. **A denied approval.** `pending` and `approved` have been seen. What
   a denial is called has not.
3. **Failures.** No failed turn and no failed worker has been seen, so
   how either looks is unknown, and neither has an item.
4. **A worker's transcript.** The app may load one when a routine run
   is opened in its interface. If it does, a worker's messages and tool
   calls might be readable after all.
5. **A long, silent worker.** While only background work is open, the
   vendor has been seen to state the Bot's state at most 14 seconds
   apart, in jobs under a minute. If it does not state it again within
   90 seconds during a long job, the Bot would wrongly fall idle.
