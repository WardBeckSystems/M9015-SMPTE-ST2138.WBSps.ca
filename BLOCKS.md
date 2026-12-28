# Block diagrams: SMPTE-ST2138.WBSps.ca

Written from `blocks.json` by `tools/block_diagrams.py`; do not edit by hand. Solid lines: audio or data. Dotted lines: side chain or control.

## M9015-PROVIDER ST 2138 Provider and Slots

Read from: [rust/src/lib.rs](rust/src/lib.rs), [rust/src/plugin.rs](rust/src/plugin.rs), [rust/src/server.rs](rust/src/server.rs), [rust/src/model.rs](rust/src/model.rs), [rust/src/tap.rs](rust/src/tap.rs), [rust/src/store.rs](rust/src/store.rs), [rust/src/bonjour.rs](rust/src/bonjour.rs), [rust/src/consumer.rs](rust/src/consumer.rs), [rust/src/tester.rs](rust/src/tester.rs), [web/index.ts](web/index.ts), [module.json](module.json)

```mermaid
flowchart LR
    M9015_PROVIDER__socket(["REST SOCKET"])
    M9015_PROVIDER__limits["READ REQUEST"]
    M9015_PROVIDER__host{{"HOST CHECK"}}
    M9015_PROVIDER__router["ROUTES"]
    M9015_PROVIDER__gate{{"WRITE GATE"}}
    M9015_PROVIDER__check["VALUE CHECK"]
    M9015_PROVIDER__model[("DEVICE MODELS")]
    M9015_PROVIDER__slots[("SLOTS AND SETTINGS")]
    M9015_PROVIDER__registry[("TAP REGISTRY AND ROUTES")]
    M9015_PROVIDER__changes["CHANGE STREAM"]
    M9015_PROVIDER__reply(["REPLY"])
    M9015_PROVIDER__announce[["BONJOUR"]]
    M9015_PROVIDER__face(["API AND TEST PAGE"])
    M9015_PROVIDER__socket --> M9015_PROVIDER__limits
    M9015_PROVIDER__limits --> M9015_PROVIDER__host
    M9015_PROVIDER__host --> M9015_PROVIDER__router
    M9015_PROVIDER__router --> M9015_PROVIDER__gate
    M9015_PROVIDER__gate --> M9015_PROVIDER__check
    M9015_PROVIDER__check --> M9015_PROVIDER__registry
    M9015_PROVIDER__router --> M9015_PROVIDER__model
    M9015_PROVIDER__registry --> M9015_PROVIDER__model
    M9015_PROVIDER__slots -.-> M9015_PROVIDER__model
    M9015_PROVIDER__slots -.-> M9015_PROVIDER__gate
    M9015_PROVIDER__registry --> M9015_PROVIDER__changes
    M9015_PROVIDER__model -.-> M9015_PROVIDER__changes
    M9015_PROVIDER__router --> M9015_PROVIDER__changes
    M9015_PROVIDER__changes --> M9015_PROVIDER__reply
    M9015_PROVIDER__model --> M9015_PROVIDER__reply
    M9015_PROVIDER__router --> M9015_PROVIDER__reply
    M9015_PROVIDER__face -.-> M9015_PROVIDER__slots
    M9015_PROVIDER__slots -.-> M9015_PROVIDER__announce
```

| Block | Role | What it does | Parameters |
|---|---|---|---|
| REST SOCKET | input | HTTP/1.1 on TCP 9015 (WBS_ST2138_PORT), this machine only unless the profile opens it; a taken port is tried again each 30 s | – |
| READ REQUEST | processor | head at most 64 KiB, body at most 4 MiB, 10 s read timeout, a capped number of connections | – |
| HOST CHECK | switch | every request must name this machine as its Host, else 403; CORS headers only for an allowed origin | – |
| ROUTES | processor | /st2138-api/v1: health, devices, slot model, param, param-info, value, values, command, languages | – |
| WRITE GATE | switch | PUT and POST need an allowed peer (WBS_CONTROL_PEERS), an allowed web page and CONTROL on, else 403 | – |
| VALUE CHECK | processor | type checked and converted; read-only refused; PUT values checks every entry before any is set | – |
| DEVICE MODELS | store | one device per Tap module: parameters, get_ and post_ endpoints, oids of at most 31 characters; rebuilt at most each 2 s | – |
| SLOTS AND SETTINGS | store | st2138.json: module to slot, CONTROL and advertise (both on by default), manual providers | – |
| TAP REGISTRY AND ROUTES | store | wbs_plugin parameters (set, value, since) and the GET and POST routes of each module | – |
| CHANGE STREAM | processor | /connect server-sent events: changes read each 250 ms, keep-alive after 10 s quiet | – |
| REPLY | output | JSON answer or event stream to the controller | – |
| BONJOUR | control | announces _st2138._tcp while advertise is on and served on the network; browses for other providers | – |
| API AND TEST PAGE | input | GET and POST /api/st2138 and the /ST2138 page | – |

## M9015-CONSUMER ST 2138 Heard and Tester

Read from: [rust/src/lib.rs](rust/src/lib.rs), [rust/src/plugin.rs](rust/src/plugin.rs), [rust/src/server.rs](rust/src/server.rs), [rust/src/model.rs](rust/src/model.rs), [rust/src/tap.rs](rust/src/tap.rs), [rust/src/store.rs](rust/src/store.rs), [rust/src/bonjour.rs](rust/src/bonjour.rs), [rust/src/consumer.rs](rust/src/consumer.rs), [rust/src/tester.rs](rust/src/tester.rs), [web/index.ts](web/index.ts), [module.json](module.json)

```mermaid
flowchart LR
    M9015_CONSUMER__face(["API AND TEST PAGE"])
    M9015_CONSUMER__viewer["VIEWER"]
    M9015_CONSUMER__tester>"TESTER"]
    M9015_CONSUMER__remote(["REMOTE PROVIDER"])
    M9015_CONSUMER__face -.-> M9015_CONSUMER__viewer
    M9015_CONSUMER__face -.-> M9015_CONSUMER__tester
    M9015_PROVIDER__announce -.-> M9015_CONSUMER__viewer
    M9015_CONSUMER__viewer --> M9015_CONSUMER__remote
    M9015_CONSUMER__tester --> M9015_CONSUMER__remote
    M9015_PROVIDER__announce["M9015-PROVIDER · BONJOUR"]:::outside
    classDef outside stroke-dasharray: 4 4
```

| Block | Role | What it does | Parameters |
|---|---|---|---|
| API AND TEST PAGE | input | GET and POST /api/st2138 and the /ST2138 page | – |
| VIEWER | processor | reads the open provider and slot once a second until 20 s after the last ask; 4 s timeout | – |
| TESTER | detector | checks health, devices, each model, 12 parameters per slot (all when FULL), an empty slot and /connect | – |
| REMOTE PROVIDER | output | any ST 2138 REST provider: PUT value, POST command, GET value | – |
