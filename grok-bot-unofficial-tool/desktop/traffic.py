"""The feed: a mitmproxy addon that hands the tool three of the vendor's
answers to the Grok Bot app, as they pass, and keeps nothing.

The app's traffic is passed through as it is. Nothing is written to a
file, and nothing is read but the body of an answer to one of these
requests, by the end of its path:

- `WatchGrokBotTranscripts`: the live stream of every Bot's chat.
- `ListGrokBotAgents`: the account's Bots, each with its id and name.
- `CreateGrokBotTemporalAgent`: the Bot just made.

Each piece of such a body is sent to the tool the moment it passes,
over a connection to the loopback, as one record: a byte of kind (1,
2, 3, in the order above), a byte of event (1 open, 2 piece, 3 end, 4
dropped: ended with nothing to be made of it),
the length of the flow's id in two bytes and of the data in four, both
big-endian, then the id and the data. No request, no header and no
status is sent, and so no sign-in.

The tool not being there loses the record and nothing else: the app's
traffic passes all the same. A body is passed on piece by piece, never
buffered, since the live stream never ends.
"""

import os
import socket
import struct

# Where the tool listens.
FEED = ("127.0.0.1", int(os.environ.get("GROK_BOT_TOOL_FEED", "8083")))

# The answers read, by the end of the request's path, and their kinds.
KINDS = {
    "/WatchGrokBotTranscripts": 1,
    "/ListGrokBotAgents": 2,
    "/CreateGrokBotTemporalAgent": 3,
}

OPEN, PIECE, END, DROP = 1, 2, 3, 4

# The most data in one record.
MOST = 1024 * 1024


class Feed:
    def __init__(self):
        self.socket = None

    def send(self, kind, event, flow, data=b""):
        """One record, or nothing where the tool cannot be reached."""
        name = flow.encode("ascii", "replace")
        record = struct.pack(">BBHI", kind, event, len(name), len(data)) + name + data
        for _ in range(2):
            try:
                if self.socket is None:
                    self.socket = socket.create_connection(FEED, timeout=0.5)
                    self.socket.settimeout(0.5)
                self.socket.sendall(record)
                return
            except OSError:
                # Lost or never there: once more on a new connection,
                # then the record is dropped.
                if self.socket is not None:
                    try:
                        self.socket.close()
                    except OSError:
                        pass
                self.socket = None

    def responseheaders(self, flow):
        response = flow.response
        path = flow.request.path.split("?", 1)[0]
        kind = next((kind for end, kind in KINDS.items() if path.endswith(end)), None)
        if kind is None or response.status_code != 200:
            # Passed on as it comes, unread.
            response.stream = True
            return
        self.send(kind, OPEN, flow.id)

        def passing(piece):
            if piece:
                for at in range(0, len(piece), MOST):
                    self.send(kind, PIECE, flow.id, piece[at : at + MOST])
            else:
                self.send(kind, END, flow.id)
            return piece

        response.stream = passing

    def error(self, flow):
        path = flow.request.path.split("?", 1)[0]
        kind = next((kind for end, kind in KINDS.items() if path.endswith(end)), None)
        if kind is not None:
            # A stream that failed is over. A list that failed is
            # dropped: half a list is not the account's Bots.
            self.send(kind, END if kind == 1 else DROP, flow.id)


addons = [Feed()]
