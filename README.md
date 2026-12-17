# M9015 SMPTE ST 2138: Catena for the Tap

SMPTE-ST2138.WBSps.ca holds the **SMPTE ST 2138** (Catena, the control plane for media devices) module of the
Ward-Beck Audio Tap. It is built to ST 2138-A as published at [SMPTE/st2138-a](https://github.com/SMPTE/st2138-a)
(`v1.2.1-pre-fcd`).

- The Tap runs it (`/api/st2138`, crate `wbs-st2138`, `rust/`).
- The XTM shows it under **CONTROL → SMPTE ST 2138**, a tab of the Discovery bay (`web/index.ts`).
- Each module shows M9015, the port of the provider. The name at its foot tells them apart: ST 2138 PROVIDER,
  ST 2138 SLOTS, ST 2138 HEARD, ST 2138 TEST.
- The Tap serves its test tool at `/ST2138` (`web/st2138.html`).
- The user asked for it (user, 2026-12-12: "https://github.com/SMPTE/st2138-a.git like the ember and the IS-12 I would
  like a SMPTE ST2138 transmitter of all the devices, and I would like a thing to do that").

## Transmitter: each Tap module is a device

- The ST 2138-A REST API (`interface/openapi/openapi.yaml`) is on **:9015** (`WBS_ST2138_PORT`) at
  `http://<host>:9015/st2138-api/v1`.
- There is one device for each plugged-in Tap module, each in a **slot** of its own. A module keeps its slot
  (`st2138.json`), so that slot 7 is the same module for each controller.
- Each device model has:
  - `product`: STRUCT, read only, minimal set, with the six product params that ST 2138-A requires (`name`, `vendor`,
    `version`, `serial_number`, `st2138_sdk`, `st2138_sdk_version`), in scope `st2138:mon`.
  - **One param for each parameter** that the module declares in the Tap's registry (`/api/params`). A bool is an INT32
    with the shared `on_off` INT_CHOICE. A number is an INT32 with INT_RANGE (whole steps), or a FLOAT32 with
    FLOAT_RANGE and a precision. An enum is a STRING with a strict STRING_CHOICE. Text is a STRING. A param is read
    only when the module gives it no POST. `client_hints` carry `wbs_path`, `unit` and `on_air`.
  - **One param for each GET endpoint** (`get_<path>`): a stateless, read-only STRING with the GET reply as JSON text.
    The provider reads it only when asked on `/value`, never in the device model.
  - **One command for each POST endpoint** (`post_<path>`): a STRING (a JSON body) to the path. The response is the
    reply of the path.
  - **One command for each action** (a key that does something): EMPTY, no response.
- The routes: `/health`, `/devices`, `/{slot}` (with the Detail-Level header: FULL, MINIMAL, SUBSCRIPTIONS, COMMANDS,
  NONE), `/{slot}/stream`, `/{slot}/param/{fqoid}`, `/{slot}/param-info/{fqoid}` (and its streams),
  `GET`/`PUT /{slot}/value/{fqoid}`, `PUT /{slot}/values` (multi-set: the provider checks each value, then sets all or
  none), `POST /{slot}/command/{fqoid}?respond=true`, `/{slot}/languages`, and **`/connect`**: push updates as
  server-sent events, one for each parameter value that changes.
- **CONTROL** is off by default. Until it is on, each write (PUT, command) answers 403. Reads need no token. The four
  access scopes are declared, so that a client can show them.
- Bonjour announces it as `_st2138._tcp` (TXT `path=/st2138-api/v1`) while the install profile announces. Otherwise
  the Tap serves it on 127.0.0.1 only. ST 2138 names no discovery of its own: this is how Taps find each other.

## Receiver: a consumer and tester

- It finds providers on Bonjour, on this Tap, and at `host:port` addresses added by hand.
- It opens one provider: its slots and the whole model of a slot, live. It sets a value and runs a command.
- **The test tool** (`/ST2138` on the Tap, as the CBC test set's `/CBC`; also in the Tap's own page) is a bucket with:
  - the PROVIDER (this Tap: SERVE / BONJOUR / CONTROL, its slots),
  - the TARGET (the providers),
  - the TEST (RUN: each slot with the first 12 params of each; FULL: each param).

  Each run gives PASS / FAIL lamps, counts and the result of each slot. Under the bucket: what failed, and a device
  browser to set a value and run a command. Deep link: `/ST2138#target=host:port&slot=7`.
- What it checks: `/health`, `/devices`, and the model of each slot. In the model: the slot, the access scopes and
  the default scope, the mandatory product struct and its scope, each oid a simple oid, each type, each value of its
  param's type and in its constraint, the shared constraint references, and the response flags of the commands. Then
  each param as `/param` and `/param-info` answer it, each value as `/value` answers it, `/languages`, a read-only
  param that refuses a write, an empty slot that answers 404, and `/connect` as an event stream.

## Controls (the XTM face)

| Control | What it does |
|---|---|
| ADVERTISE | Announces this Tap's provider on Bonjour (`_st2138._tcp`) |
| CONTROL | Lets consumers set values and run commands. Off: read only |
| Mode screen | `LOCAL`, `ANNOUNCED` or `SERVED`, and the port; `PORT TAKEN` when the port was not free; `NO TAP` without the Tap |
| TEST TOOL | Opens the Tap's test tool (`/ST2138`) |
| SLOTS | Each device that this Tap serves: slot, module, params (P) and commands (C). A click opens the test tool at that slot |
| HEARD | Each provider on the network. The first click picks it for RUN. A second click opens it in the test tool |
| PASS, FAIL | The lamps of the last test, with its counts |
| RUN | Tests the picked provider (this Tap's by default) |

## API (on the Tap, `localhost:8467`)

    GET  /ST2138                                   the test tool (?embed: the bucket alone)
    GET  /api/st2138[?open=<host:port>&slot=<n>]   {transmit, receive: {providers, manual, open}, test, events}
    POST /api/st2138  {"control": bool} | {"advertise": bool} | {"add": "host:port"} | {"remove": "host:port"}
                      | {"test": "host:port", "full"?: bool}
                      | {"set": {addr, slot, oid, value}} | {"command": {addr, slot, oid, value?}} | {"get": {addr, slot, oid}}

The Tap keeps the settings and the slots in `st2138.json` beside its log (`WBS_ST2138_FILE` sets another path). With
`WBS_DRY_RUN=1`, the provider serves this machine only and announces nothing (`WBS_ST2138_LIVE=1` announces in all
cases).

## Verified (2026-12-12)

- SMPTE's own validator (`st2138 validate`, SMPTE/st2138-a `tools/`) passes all 48 device models of a running Tap. Its
  one advisory warning is about the stateless `get_*` params, which carry no value in the model.
- The tester, FULL, against a running Tap: 44,029 checks pass and 0 fail, across 48 slots and 5,364 params. RUN:
  28,706 pass and 0 fail, in 12 s.
- `cargo test -p wbs-st2138`: the model, values both ways, writes and the CONTROL gate, multi-set all or none,
  commands, the `/connect` push and the device stream. The tester runs against a served fixture with 0 failures.

Testing: [TEST.md](TEST.md).

## Files

| File | Job |
|---|---|
| `rust/src/lib.rs` | `GET`/`POST /api/st2138`, the events, the devices list and the start of the provider |
| `rust/src/server.rs` | The ST 2138-A REST server: the routes, the CONTROL gate, the streams and `/connect` |
| `rust/src/model.rs` | The device model of a Tap module (no I/O) |
| `rust/src/tap.rs` | The Tap as the provider's source: modules, values and routes |
| `rust/src/consumer.rs` | The HTTP client and the viewer of a provider |
| `rust/src/tester.rs` | The tester: the checks of a provider against ST 2138-A |
| `rust/src/bonjour.rs` | The `_st2138._tcp` announcement and the providers heard |
| `rust/src/store.rs` | The settings and the slots in `st2138.json` |
| `rust/src/plugin.rs` | The plugin for the Tap host: the routes, the test tool's page and the start |
| `rust/src/tests.rs` | The tests against a fixture provider on a real port |
| `rust/examples/use_it.rs` | A device model made and checked, with no Tap and no socket |
| `rust/build.rs` | Writes the plugin's endpoint catalogue |
| `web/index.ts` | The face: the PROVIDER, SLOTS, HEARD and TEST modules and their clicks |
| `web/st2138.html` | The test tool page, served by the Tap at `/ST2138` |
| `web/st2138.css` | The face's styles |
| `module.json` | The cards of the four modules, for the board and the README |
| `test/module-test.json` | The checks for `tools/module-test.mjs` (see [TEST.md](TEST.md)) |

The face imports only the XTM shell (`src/app/api-hover`, `src/modules/visible-loop`).

## Licence

Licensed under the Apache License 2.0 (see LICENSE and NOTICE). © 2016 Tony Kuzub, contributor and maintainer.

SMPTE ST 2138 is a SMPTE standard. This is an independent implementation of its published interface. It bundles none
of SMPTE's files.
