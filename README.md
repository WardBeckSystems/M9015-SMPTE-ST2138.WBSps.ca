# SMPTE ST 2138 · WBSps.ca

The Ward-Beck Audio Tap's **SMPTE ST 2138** (Catena, the control plane for media devices), as a module: its Tap plugin (`rust/`, crate `wbs-st2138`), its test tool (`web/st2138.html`, served by the Tap at `/ST2138`) and its XTM face (`web/index.ts`, a tab of the Discovery bay). Built to ST 2138-A as published at [SMPTE/st2138-a](https://github.com/SMPTE/st2138-a) (`v1.2.1-pre-fcd`).

## Transmitter: every Tap module a device

- The ST 2138-A REST API (`interface/openapi/openapi.yaml`) on **:9015** (`WBS_ST2138_PORT`) at `http://<host>:9015/st2138-api/v1`.
- One device per plugged-in Tap module, each in a **slot** of its own. A module keeps its slot (`st2138.json`), so slot 7 stays the same module for every controller.
- Each device model:
  - `product`: STRUCT, read only, minimal set, with the six product params ST 2138-A requires (`name`, `vendor`, `version`, `serial_number`, `st2138_sdk`, `st2138_sdk_version`) in scope `st2138:mon`.
  - **One param per parameter** the module declares in the Tap's registry (`/api/params`). A bool is an INT32 using the shared `on_off` INT_CHOICE. A number is an INT32 with INT_RANGE (whole steps) or a FLOAT32 with FLOAT_RANGE and a precision. An enum is a STRING with a strict STRING_CHOICE, and text is a STRING. A param is read only where the module gives it no POST. `client_hints` carry `wbs_path`, `unit` and `on_air`.
  - **One param per GET endpoint** (`get_<path>`): a stateless, read-only STRING holding what GET answers, as JSON text. It is read when asked on `/value`, never while describing the model.
  - **One command per POST endpoint** (`post_<path>`): a STRING (a JSON body) to the path. It responds with what the path answered.
  - **One command per action** (a key that does something): EMPTY, no response.
- The routes: `/health`, `/devices`, `/{slot}` (with the Detail-Level header: FULL, MINIMAL, SUBSCRIPTIONS, COMMANDS, NONE), `/{slot}/stream`, `/{slot}/param/{fqoid}`, `/{slot}/param-info/{fqoid}` (and its streams), `GET`/`PUT /{slot}/value/{fqoid}`, `PUT /{slot}/values` (multi-set: every value checked, then all set, or none), `POST /{slot}/command/{fqoid}?respond=true`, `/{slot}/languages`, and **`/connect`**: push updates as server-sent events, one for each parameter value that changes.
- **CONTROL** is off by default. Until it is on, every write (PUT, command) answers 403. Reads need no token, but the four access scopes are declared so a client can show them.
- Announced on Bonjour as `_st2138._tcp` (TXT `path=/st2138-api/v1`) while the install profile announces. Otherwise it is served on 127.0.0.1 only. ST 2138 names no discovery of its own: this is how Taps find each other.

## Receiver: a consumer and tester

- Finds providers on Bonjour, on this Tap, and at `host:port` addresses added by hand.
- Opens one: its slots and a slot's whole model, live. Sets a value and runs a command.
- **The test tool** (`/ST2138` on the Tap, like the CBC test set's `/CBC`; also in the Tap's own page): a rack with the PROVIDER (this Tap: SERVE / BONJOUR / CONTROL, its slots), the TARGET (the providers) and the TEST (RUN: every slot with the first 12 params of each; FULL: every param). Each run gives PASS / FAIL lamps, counts and each slot's result. Under the rack: what failed, and a device browser where a value can be set and a command run. Deep link: `/ST2138#target=host:port&slot=7`.
- What it checks: `/health`, `/devices`, and every slot's model. In the model: the slot, the access scopes and default scope, the mandatory product struct and its scope, every oid a simple oid, every type, every value of its param's type and inside its constraint, shared constraint references, and commands' response flags. Then each param as `/param` and `/param-info` answer it, each value as `/value` answers it, `/languages`, a read-only param refusing a write, an empty slot answering 404, and `/connect` as an event stream.

## Verified (2026-12-12)

- SMPTE's own validator (`st2138 validate`, SMPTE/st2138-a `tools/`) passes all 48 device models of a running Tap. Its one advisory warning is the stateless `get_*` params carrying no value in the model.
- The tester, FULL, against a running Tap: 44,029 checks pass and 0 fail, across 48 slots and 5,364 params. RUN: 28,706 pass and 0 fail, in 12 s.
- `cargo test -p wbs-st2138`: the model, values both ways, writes and the CONTROL gate, multi-set all or none, commands, the `/connect` push and the device stream. The tester runs against a served fixture with 0 failures.

## API (on the Tap, `localhost:8467`)

    GET  /ST2138                                   the test tool (?embed: the rack alone)
    GET  /api/st2138[?open=<host:port>&slot=<n>]   {transmit, receive: {providers, manual, open}, test, events}
    POST /api/st2138  {"control": bool} | {"advertise": bool} | {"add": "host:port"} | {"remove": "host:port"}
                      | {"test": "host:port", "full"?: bool}
                      | {"set": {addr, slot, oid, value}} | {"command": {addr, slot, oid, value?}} | {"get": {addr, slot, oid}}

The settings and the slots are saved in `st2138.json` beside the Tap's log. With `WBS_DRY_RUN=1` the provider serves this machine only and announces nothing (`WBS_ST2138_LIVE=1` announces anyway).

## Licence

Apache 2.0 (`LICENSE`, `NOTICE`). SMPTE ST 2138 is a SMPTE standard. This is an independent implementation of its published interface, and it bundles none of SMPTE's files.
