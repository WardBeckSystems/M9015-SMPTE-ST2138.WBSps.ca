# M9015 SMPTE ST 2138: Catena for the Tap

<!-- made:blocks -->
## Block diagrams

Solid lines: audio or data. Dotted lines: side chain or control. What each block does: [BLOCKS.md](BLOCKS.md).

### M9015-PROVIDER ST 2138 Provider and Slots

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

### M9015-CONSUMER ST 2138 Heard and Tester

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

<!-- /made:blocks -->

<!-- made:top -->
| Module | What it does | Live module | Archive document | Core code |
|---|---|---|---|---|
| **M9015 ST 2138 Provider** | EACH TAP MODULE AS A DEVICE | [#discovery-9](https://xtm.wbsps.ca/#discovery-9) | new module | [wbs-st2138](https://github.com/WardBeckSystems/M9015-SMPTE-ST2138.WBSps.ca/tree/main/rust/src) |
| **M9015 ST 2138 Slots** | THE DEVICES AND THEIR SLOTS | [#discovery-9](https://xtm.wbsps.ca/#discovery-9) | new module | [wbs-st2138](https://github.com/WardBeckSystems/M9015-SMPTE-ST2138.WBSps.ca/tree/main/rust/src) |
| **M9015 ST 2138 Heard** | THE PROVIDERS ON THE NETWORK | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-st2138](https://github.com/WardBeckSystems/M9015-SMPTE-ST2138.WBSps.ca/tree/main/rust/src) |
| **M9015 ST 2138 Tester** | CHECKS ONE PROVIDER AGAINST THE STANDARD | [#discovery-9](https://xtm.wbsps.ca/#discovery-9) | new module | [wbs-st2138](https://github.com/WardBeckSystems/M9015-SMPTE-ST2138.WBSps.ca/tree/main/rust/src) |
<!-- /made:top -->

SMPTE-ST2138.WBSps.ca holds the **SMPTE ST 2138** (Catena, the control plane for media devices) module of the
Ward-Beck Audio Tap. It is built to ST 2138-A as published at [SMPTE/st2138-a](https://github.com/SMPTE/st2138-a)
(`v1.2.1-pre-fcd`).

- The Tap runs it (`/api/st2138`, crate `wbs-st2138`, `rust/`).
- The XTM shows it under **NMOS → SMPTE ST 2138**, a tab of the Discovery bay (`web/index.ts`).
- Each module shows M9015, the port of the provider. The name at its foot tells them apart: ST 2138 PROVIDER,
  ST 2138 SLOTS, ST 2138 HEARD, ST 2138 TEST.
- The Tap serves its test tool at `/ST2138` (`web/st2138.html`).
- The user asked for it (user, 2026-12-12: "https://github.com/SMPTE/st2138-a.git like the ember and the IS-12 I would
  like a SMPTE ST2138 transmitter of all the devices, and I would like a thing to do that").

## Manual

<!-- made:manual -->
The same manual is in the console: put the pointer on the module and press **?**.

- M9015 ST 2138 Provider
- M9015 ST 2138 Slots
- M9015 ST 2138 Heard
- M9015 ST 2138 Tester

### M9015 ST 2138 Provider

#### What it is for

This module offers the Audio Tap to controllers that use SMPTE ST 2138, which is also known as Catena. SMPTE is the Society of Motion Picture and Television Engineers. Use it to permit outside control and to open the test page.

#### How it works

The Audio Tap is a provider on port 9015, at http://\<computer>:9015/st2138-api/v1. Each Tap module is one device with its own slot number. A parameter of the module is a parameter of the device, and an action is a command. A controller gets each change without a new question.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **ADVERTISE** | Announces the provider on Bonjour. The key lights while it is on. It starts on. |
| 2 | **CONTROL** | Permits controllers to set values and run commands. When it is off, they can only read. It starts on, and lights in a warning colour. |
| 3 | **State screen** | Shows ANNOUNCED, SERVED or LOCAL, and the port. LOCAL means that only this computer can connect. |
| 4 | **TEST TOOL** | Opens the test page of the Tap in a new window. It shows the picked provider, or this Tap. |

#### How to connect a controller

1. Push ADVERTISE until it lights.
2. Push CONTROL until it lights, if the controller must change values.
3. Type http://\<computer>:9015/st2138-api/v1 in the controller.
4. Pick the slot of the module that you need. ST 2138 SLOTS shows the numbers.

**Result:** The controller shows the parameters of that module.

#### How to set a value from the test page

1. Push TEST TOOL.
2. Pick the provider at the target module of the page.
3. Pick a slot below.
4. Push the value of a parameter, and type a new one.

**Result:** The page and the console show the new value.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The state screen shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap on this computer. If you do not have it, push the NO TAP screen to download it. |
| The screen shows PORT TAKEN. | Another program on this computer uses port 9015. | Stop that program, or start the Tap with another port in WBS\_ST2138\_PORT. |
| The controller gets error 403. | CONTROL is off. | Push CONTROL until it lights. |
| The screen shows LOCAL. | The install profile of the Tap does not serve the network. | Install the Tap again with a profile that announces. |

### M9015 ST 2138 Slots

#### What it is for

This module lists the devices that the Audio Tap offers over ST 2138, with their slot numbers. Use it to find the number that a controller needs.

#### How it works

Each Tap module has a slot of its own and keeps it after a restart. All lines light while a controller follows the changes. More modules with a number follow when there are more than 8 devices.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **List** | Shows the slot number, the name of the module, the number of parameters (P) and the number of commands (C). Push a line to open that slot on the test page. |

#### How to find the slot of a module

1. Look for the name of the module in the list.
2. Read the number before the name.
3. Type that number in the controller.

**Result:** The controller opens the correct module.

#### How to look at all parameters of a slot

1. Push the line of the slot.
2. Look at the test page that opens.
3. Read the list of parameters and commands.

**Result:** You see each identifier, its type and its value.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The list shows “Not served”. | The provider does not run. | Look at the state screen of ST 2138 PROVIDER. |
| The test page does not open. | The browser stopped the new window. | Permit new windows for this page, and push the line again. |

### M9015 ST 2138 Heard

#### What it is for

This module lists the ST 2138 providers of other equipment on the network. Use it to pick one for a test or to open it.

#### How it works

The Audio Tap listens on Bonjour for providers that announce themselves as Taps do. It also shows the addresses that you added on the test page. The first push picks the provider for ST 2138 TEST. The second push opens it on the test page.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **List** | Shows the name and the address of each provider. The picked line is marked. Push a line to pick it, and push it again to open the test page. |

#### How to open another provider

1. Push the line of the provider.
2. Push the same line again.
3. Pick a slot on the test page.

**Result:** The test page shows the slots and the values of that provider.

#### How to add a provider by its address

1. Push TEST TOOL in ST 2138 PROVIDER.
2. Type host:port in the address box of the page.
3. Push ADD on the page.
4. Look at this list again.

**Result:** The provider is in the list.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The list shows “Listening…”. | No other provider announces itself. | Add the address on the test page. The standard has no discovery, so many devices do not announce themselves. |
| Your own Tap is not in the list. | The list shows only other providers. | Look at ST 2138 SLOTS. |

### M9015 ST 2138 Tester

#### What it is for

This module checks one ST 2138 provider against the standard. Use it when a controller cannot work with a device, or before you accept a new device.

#### How it works

The test reads each slot and the first 12 parameters of each, and compares them with the rules of the standard. It also tries to write one read-only field, which the provider must refuse. It tests the provider that you picked in ST 2138 HEARD, or this Tap when you picked none.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **PASS** | Lights when all checks are correct. |
| 2 | **FAIL** | Lights when one or more checks have a fault. |
| 3 | **Count screen** | Shows TESTING, then the number of correct checks (✓) and faults (✗). |
| 4 | **Name line** | Shows the provider that RUN tests. |
| 5 | **RUN** | Starts the test. |

#### How to test a provider

1. Push the provider in ST 2138 HEARD.
2. Make sure that its name shows above RUN.
3. Push RUN.
4. Wait until the count screen shows numbers.

**Result:** PASS or FAIL lights.

#### How to read what failed

1. Push TEST TOOL in ST 2138 PROVIDER.
2. Look at WHAT FAILED on the page.
3. Read each line.

**Result:** You have the slot, the parameter and the rule of each fault.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| FAIL lights at once, with one fault. | The provider did not answer. | Test its address and port. Then push RUN again. |
| A message says that a test runs already. | The Tap makes one test at a time. | Wait until the count screen shows numbers. |
| RUN tests the other provider, but you want your own Tap. | The picked provider stays picked. | Load the console page again. The name line then shows this Tap. |

#### Good to know

- FULL on the test page checks each parameter, not only the first 12 of a slot.
<!-- /made:manual -->

## Front

<!-- made:front -->
<img src="docs/front.png" alt="The front of the M9015 ST 2138 Provider" height="420">
<img src="docs/front-m9015-st-2138-slots.png" alt="The front of the M9015 ST 2138 Slots" height="420">
<!-- /made:front -->

## In its bucket

<!-- made:bucket -->
<img src="docs/bucket.png" alt="The whole bucket: DISCOVERY in the XTM" width="100%">
<!-- /made:bucket -->

## Its board

<!-- made:board -->
Hold the model number M9015 for 0.6 s: the board opens.

<img src="docs/pcb.png" alt="The board: IN, GUIDE, CIRCUIT, SETTINGS, OUT" width="100%">
<!-- /made:board -->

## How to use

<!-- made:use -->
Open the XTM at [#discovery-9](https://xtm.wbsps.ca/#discovery-9) and [#discovery](https://xtm.wbsps.ca/#discovery). The [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) must run on the same computer.

**M9015 ST 2138 Provider**

1. PUSH ADVERTISE until it lights: controllers see it.
2. WATCH CONTROL: lit lets clients set.
3. PUSH TEST TOOL to open the test page.
4. WATCH the screen: LOCAL, SERVED or ANNOUNCED.

**M9015 ST 2138 Slots**

1. WATCH P and C: parameters and commands.
2. PUSH a line to open its slot.
3. WATCH the test page show that slot.

**M9015 ST 2138 Heard**

1. WATCH the list. Each line is a provider.
2. PUSH a line to pick that provider.
3. PUSH it again to open the test page.
4. WATCH the test page show its slots.

**M9015 ST 2138 Tester**

1. PICK a provider in the list beside it.
2. PUSH RUN to start the test.
3. WATCH the count show TESTING.
4. WATCH PASS or FAIL light up.
<!-- /made:use -->

## Controls

<!-- made:controls -->
**M9015 ST 2138 Provider**

| Control | Kind |
|---|---|
| This TAP's ST 2138 provider on Bonjour (_st2138._tcp) | key |
| Consumers may set values and run commands (off: read only) | key |
| The TAP's ST 2138 test tool (/ST2138) | key |

**M9015 ST 2138 Tester**

| Control | Kind |
|---|---|
| RUN | key |
<!-- /made:controls -->

## Ins and outs

<!-- made:io -->
In: data only, no audio; out: data only, no audio.
<!-- /made:io -->

## API

<!-- made:api -->
The Tap answers on `http://localhost:8467`. The answers below are from a Tap with no settings, cut where "…" stands. Send a body with `curl -s localhost:8467/<route> -d '<body>'`.

**`GET /api/st2138`**

```json
{
  "transmit": {
    "port": 9015,
    "local_only": true,
    "base": "/st2138-api/v1",
    "spec": "v1.2.1-pre-fcd",
    "control": false,
    "advertise": true,
    "announced": false,
    "requests": 0,
    "…": "2 more keys"
  },
  "receive": { "providers": [{ "…": "3 keys" }], "manual": [], "open": null },
  "test": null,
  "events": [],
  "announce": false
}
```

**`POST /api/st2138`**. The answer is the new state, as `GET` gives it.

```jsonc
{"control":true}
```
<!-- /made:api -->

## Hooks and handles

<!-- made:hooks -->
### DSP and engine

Crate [`wbs-st2138`](https://github.com/WardBeckSystems/M9015-SMPTE-ST2138.WBSps.ca/tree/main/rust/src)

<details>
<summary>52 public items</summary>

| Public item | What it does |
|---|---|
| `fn base_of(address: &str) -> String` (`consumer`) | Gives the API's base URL (Uniform Resource Locator, http://host:port/st2138-api/v1) of "host:port" or a URL. |
| `fn call(method: &str, url: &str, body: Option<&Value>) -> Result<(u16, Value), String>` (`consumer`) | Sends a request and gives (status, JSON (JavaScript Object Notation) or null). |
| `fn want(address: &str, slot: Option<u16>)` (`consumer`) | Opens this provider (and slot) for the face, and starts the reader thread on the first call. |
| `fn status(open: Option<&str>) -> Value` (`consumer`) | Gives the open provider, as the face shows it. |
| `fn facts() -> (bool, usize)` (`consumer`) | Gives (open now, parameters known). |
| `fn set(address: &str, slot: u16, oid: &str, value: &Value) -> Result<Value, String>` (`consumer`) | Sets a value on a provider (PUT …/value/{oid}). |
| `fn command(address: &str, slot: u16, oid: &str, value: Option<&Value>) -> Result<Value, String>` (`consumer`) | Runs a command on a provider (POST …/command/{oid}?respond=true). |
| `fn value(address: &str, slot: u16, oid: &str) -> Result<Value, String>` (`consumer`) | Gets one value now (GET …/value/{oid}). |
| `const SCOPES: [&str; 4] = ["st2138:mon", "st2138:op", "st2138:cfg", "st2138 …` (`model`) | The four ST 2138-A access scopes. |
| `const DEFAULT_SCOPE: &str = "st2138:mon"` (`model`) | The default access scope (monitor). |
| `const SPECIFICATION: &str = "v1.2.1-pre-fcd"` (`model`) | The ST 2138-A release that this crate follows (SMPTE/st2138-a VERSION). |
| `const SDK: &str = "WBS ST 2138 (wbs-st2138)"` (`model`) | The SDK (software development kit) name in the product structureure. |
| `struct Module` (`model`) | One Tap module, as the provider sees it. |
| `enum Item` (`model`) | What an oid stands for. |
| `struct Device` (`model`) | The device of one slot: its oids. |
| `fn simple_oid(text: &str) -> String` (`model`) | Gives a simple oid from any text: letters, digits, underscores, a letter first, at most 31 characters. |
| `fn is_simple_oid(text: &str) -> bool` (`model`) | Tells if a text is a simple oid. |
| `fn new(slot: u16, module: Module) -> Device` (`model`, `Device`) | Makes the device of a module in a slot: its parameters, commands and path map. |
| `fn prefixes(&self) -> usize` (`model`, `Device`) | Gives the number of endpoints that are prefixes (they need an id, so they are not in the model). |
| `fn product_value(&self) -> Value` (`model`, `Device`) | Gives the value of the product structure. |
| `fn constraints() -> Value` (`model`, `Device`) | Gives the shared constraints (device.constraints). |
| `fn parameter(&self, oid: &str, with_value: bool) -> Option<Value>` (`model`, `Device`) | Gives a parameter's descriptor. |
| `fn command(&self, oid: &str) -> Option<Value>` (`model`, `Device`) | Gives a command's descriptor. |
| `fn json(&self, detail: &str) -> Value` (`model`, `Device`) | Gives the device model at a detail level (FULL / MINIMAL / SUBSCRIPTIONS / COMMANDS / NONE). |
| `fn parameter_oids(&self) -> Vec<String>` (`model`, `Device`) | Gives each top-level parameter oid, product first. |
| `fn type_of(kind: &Kind) -> &'static str` (`model`) | Gives the Catena type of a parameter kind. |
| `fn to_catena(kind: &Kind, value: &Value) -> Option<Value>` (`model`) | Gives a Tap value as a Catena value (None: not read yet, or nothing to show). |
| `fn from_catena(kind: &Kind, value: &Value) -> Result<Value, String>` (`model`) | Gives a Catena value as the Tap takes it, after a check against the type and the constraint. |
| `fn value_type(value: &Value) -> Option<&'static str>` (`model`) | Gives the type of a Catena value ("int32_value" → INT32 …). |
| `fn plug()` (`plugin`) | Registers the ST 2138 plugin. |
| `const BASE: &str = "/st2138-api/v1"` (`server`) | The base path of the API (Application Programming Interface). |
| `trait Source: Send + Sync` (`server`) | What the provider serves: the Tap (tap.rs), or a fixture in the tests. |
| `fn counts() -> (usize, usize)` (`server`) | Gives (requests answered, push streams open). |
| `struct Request` (`server`) | One HTTP request, read. |
| `struct Answer` (`server`) | The answer to one request: a status and an optional JSON body. |
| `fn detail(header: Option<&String>) -> &'static str` (`server`) | Gives the detail level ("FULL" …) from a Detail-Level header (a name or its number). |
| `fn value_of(source: &dyn Source, device: &Device, fqoid: &str) -> Result<Value, Answer>` (`server`) | Gives a parameter's value now: a registry parameter as last read, a GET endpoint read now, or the product's fields. |
| `fn answer(source: &dyn Source, devices: &[Device], request: &Request) -> Answer` (`server`) | Answers one request (all routes but the streams). |
| `fn connection(source: &dyn Source, mut stream: TcpStream)` (`server`) | Handles one connection: a request, and its answer or its stream. |
| `fn serve(listener: TcpListener, source: &'static dyn Source)` (`server`) | Serves on `listener` for the life of the Tap, one thread for each connection. |
| `struct TapSource` (`tap`) | The Tap as an ST 2138 source. |
| `fn devices() -> Vec<Device>` (`tap`) | Gives each device, in its slot. |
| `const TOOL_HTML: &str = include_str!("../../web/st2138.html")` | The test tool's page (GET /ST2138). |
| `const SERVICE: &str = "_st2138._tcp.local."` | The Bonjour service type of an ST 2138 provider. |
| `fn port() -> u16` | Gives the provider's port: WBS_ST2138_PORT, else 9015. |
| `fn quiet() -> bool` | Tells if the provider must announce nothing and serve this machine only: the install profile announces nothing, or a dry run (WBS_ST2138_LIVE=1 announces in all cases). |
| `fn serving() -> Option<(u16, bool)>` | Gives (port, this machine only) while the provider serves. |
| `fn port_taken() -> bool` | True while the port is taken by another program. |
| `fn start()` | Starts the provider on its port (127.0.0.1 only when quiet), announces it and starts the Bonjour browse. |
| `fn devices() -> Vec<wbs_plugin::Device>` | Gives the plugin's devices for GET /api/plugins: the provider and the consumer. |
| `fn status(query: &str) -> Value` | Gives the reply of GET /api/st2138. |
| `fn control(body: &Map<String, Value>) -> Result<Value, String>` | Applies POST /api/st2138: CONTROL, advertise, a manual provider, a test, or a set, command or get on a provider. |

</details>

### Face

| Export | File | What it is |
|---|---|---|
| `class St2138View` | [web/index.ts](web/index.ts) | The ST 2138 tab: the PROVIDER, SLOTS, HEARD and TEST modules, their poll and their clicks. |

`data-*` handles (the code looks for them): `data-st`, `data-st-act`, `data-st-addr`, `data-st-count`, `data-st-lamp`, `data-st-list`, `data-st-mode`, `data-st-slot`, `data-st-target`.

`data-*` marks (the face writes them; the XTM's shell or CSS reads them): `data-rack-break`, `data-rack-group`.
<!-- /made:hooks -->

## Build with it

<!-- made:build -->
The crate `wbs-st2138` is a member of the workspace of the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap), where this repo is `modules/SMPTE-ST2138.WBSps.ca`. It builds there, not alone. Another crate of the workspace uses it with:

```toml
[dependencies]
wbs-st2138 = { path = "../../SMPTE-ST2138.WBSps.ca/rust" }
```

The example [rust/examples/use_it.rs](rust/examples/use_it.rs):

```rust
//! A device model with no Tap and no socket: make one module a device in slot 7, then check it against ST 2138-A.

use wbs_st2138::consumer::{check_model, Report};
use wbs_st2138::model::{Device, Module};

fn main() {
    let module = Module { name: "demo".into(), version: "1.0.0".into(), endpoints: vec![("/api/demo".into(), true, true)], ..Default::default() };
    let device = Device::new(7, module);
    let mut report = Report::default();
    check_model(&device.json("FULL"), 7, &mut report);
    assert!(report.fail.is_empty(), "{:?}", report.fail);
    println!("{} checks passed. Commands: {:?}", report.pass, device.commands.keys());
}
```

Build and test:

```sh
git clone --recurse-submodules https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap && cd Ward-Beck-Audio-Tap
cargo test -p wbs-st2138
cargo run -p wbs-st2138 --example use_it

# the face, in the XTM
git clone --recurse-submodules https://github.com/WardBeckSystems/XTM.WBSps.ca && cd XTM.WBSps.ca
npm install && npx vite
```
<!-- /made:build -->

## Reuse it

<!-- made:reuse -->
- **As a Tap plugin**: `wbs-st2138` plugs into the Audio Tap. Put it in the dependencies of `host/`; the host finds its `plug()`. Leave it out, and the Tap runs without it.
- **As a face**: the XTM mounts this repo as `SMPTE-ST2138.WBSps.ca/`. The face imports the parts that it shares (the module shell, the dot screens) from the `src/` of the XTM, so it runs inside the XTM or a page with that folder. The XTM uses it so (`src/views/discovery-view.ts`):

  ```ts
  import { St2138View } from '../../SMPTE-ST2138.WBSps.ca/web';
  ```
- **Licence**: Apache 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). Keep the notices. Ward-Beck Systems is a trademark; the licence does not cover the name.
<!-- /made:reuse -->

## Test

<!-- made:test -->
The tests and the procedure by hand: [TEST.md](TEST.md). From the XTM's folder:

```sh
node tools/module-test.mjs SMPTE-ST2138.WBSps.ca
```
<!-- /made:test -->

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
- **CONTROL** is on by default (a saved choice wins). While it is off, each write (PUT, command) answers 403. A write
  from a web page whose origin is not permitted also answers 403 (`WBS_ALLOW_ORIGINS`). Reads need no token. The four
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

Examples. The first reads the slots. The second reads the model of slot 1. The third stops all writes.

```sh
curl -s http://localhost:9015/st2138-api/v1/devices
curl -s -H 'Detail-Level: FULL' http://localhost:9015/st2138-api/v1/1
curl -s http://localhost:8467/api/st2138 -d '{"control": false}'
```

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

## Install

The Audio Tap contains the plugin of this module. The XTM contains the face. You do not install the module alone.

```sh
git clone --recursive https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap.git
bash Ward-Beck-Audio-Tap/linux/install.sh
```

The installer asks for a profile and shows each change before it starts.

## MIDI (Musical Instrument Digital Interface) 2.0

The draft profile is in [midi/README.md](midi/README.md) and [midi/profile.json](midi/profile.json).
`midi2_profiles.py` writes these files. Do not edit them.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

## Licence

Licensed under the Apache License 2.0 (see LICENSE and NOTICE). © 2016 Tony Kuzub, contributor and maintainer.

SMPTE ST 2138 is a SMPTE standard. This is an independent implementation of its published interface. It bundles none
of SMPTE's files.
