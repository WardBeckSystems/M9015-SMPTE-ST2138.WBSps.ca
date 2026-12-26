# Test: M9015 SMPTE ST 2138

## Automated test

From a clone of this repository alone: `node test/run.mjs` (it fetches the shell that
[module-interface.json](module-interface.json) names and writes `test/results/`; the guide is "Test a module" in the XTM's
[docs/SDK.md](https://github.com/WardBeckSystems/XTM.WBSps.ca/blob/main/docs/SDK.md#test-a-module)).

Run this command in the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca)):

```sh
node tools/module-test.mjs SMPTE-ST2138.WBSps.ca
```

The command uses [test/module-test.json](test/module-test.json). It checks these items:

| Check | What it checks |
|---|---|
| The links | The links in the README and TEST |
| `cargo test -p wbs-st2138` | Simple oids. The device model. Values both ways (Tap ↔ Catena). The tester against a fixture provider on a real port (0 failures). Reads and writes: the CONTROL gate, multi-set all or none, commands. The `/connect` push of a changed value. The device stream as components. |
| The XTM, headless, on DISCOVERY | The PROVIDER and TEST modules are on the page. No script error. |
| `GET /api/st2138` (only when the Tap answers) | The keys `transmit`, `receive`, `test`, `events` |

### SMPTE's validator

Set `WBS_ST2138_DUMP=<dir>` and run `cargo test -p wbs-st2138`. The tests write each fixture model to `<dir>`. Then run
SMPTE's own validator (SMPTE/st2138-a `tools/`) on each file: `st2138 validate <file>`.

## Test by hand

1. Open NMOS → SMPTE ST 2138. Make sure that each module shows M9015, and that the mode screen shows `SERVED`, `ANNOUNCED` or `LOCAL`
   and `:9015`.
2. Make sure that SLOTS lists one row for each Tap module, with its params (P) and commands (C).
3. Push RUN. Make sure that the count shows TESTING, then the PASS lamp comes on with 0 ✗.
4. Push TEST TOOL. In the test tool, push FULL. Make sure that each slot passes.
5. In the test tool's device browser, set a value with CONTROL off. Make sure that the provider refuses it (403).
   Push CONTROL, set the value again, and make sure that the Tap changes.
6. On another Tap, make sure that HEARD lists this Tap's provider (Bonjour). Click it twice to open it in the test
   tool.

Last test by hand: 2026-12-12. The tester, FULL, against a running Tap: 44,029 checks passed and 0 failed, across 48
slots and 5,364 params. SMPTE's validator passed all 48 device models.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```
