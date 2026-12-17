/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * M9015, the face of SMPTE ST 2138 (Catena): a tab of the Discovery bay. The TAP does the work (GET / POST /api/st2138, this
 * repo's rust/). Its test tool is the TAP's own page /ST2138 (web/st2138.html).
 *
 * The user asked for it (user, 2026-12-12: "like the ember and the IS-12 I would like a SMPTE ST2138 transmitter of
 * all the devices, and I would like a thing to do that").
 *
 * - PROVIDER: the TAP's ST 2138-A REST API (:9015). CONTROL lets consumers set values and run commands (off: read
 *   only). ADVERTISE announces it on Bonjour. TEST TOOL opens the TAP's test page.
 * - SLOTS: the devices, one for each TAP module, each in its own slot. A click opens the test tool at that slot.
 * - HEARD: the providers on the network (Bonjour, added by hand). The first click picks one for RUN. A second click
 *   opens it in the test tool.
 * - TEST: the last test: PASS / FAIL and its counts. RUN tests the picked provider (this TAP's by default).
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { tapBase } from '../../src/core/tap-base';

/** The address of the local Tap. Why: the Tap serves /api/st2138 and /ST2138 on this port. */
const DAEMON = tapBase();
/** The model number on every module of this tab: the port of the provider. */
const MODEL = 'M9015';
/** The poll interval (ms) while the face shows. */
const POLL_MS = 2000;

/** Escapes text for HTML. Why: provider names come from the network. */
const esc = (v: unknown) =>
  String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]!));

/**
 * The ST 2138 tab: the PROVIDER, SLOTS, HEARD and TEST modules, their poll and their clicks.
 *
 * Why: src/views/discovery-view.ts mounts it in the Discovery bay.
 */
export class St2138View {
  private d: any = null;
  private online: boolean | null = null;
  private key = '';
  /** The provider that RUN tests (empty: this TAP's). */
  private target = '';

  constructor(private el: HTMLElement) {}

  /** Draws the modules and starts the poll while they show. Why: the Discovery bay calls it once. */
  build(): this {
    this.el.innerHTML = `
      <section class="dv-m498 st2138-tools" data-rack-break="page" data-rack-group="SMPTE ST 2138" aria-label="M9015 SMPTE ST 2138 provider">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ST 2138 PROVIDER</div>
        <div class="st2138-keys">
          <button type="button" class="dv-key" data-st="advertise" title="This TAP's ST 2138 provider on Bonjour (_st2138._tcp)">ADVERTISE</button>
          <button type="button" class="dv-key" data-st="control" title="Consumers may set values and run commands (off: read only)">CONTROL</button>
        </div>
        <div class="st2138-mode" data-st-mode></div>
        <button type="button" class="dv-key st2138-wide" data-st-act="tool" title="The TAP's ST 2138 test tool (/ST2138)">TEST TOOL</button>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <div class="dv-rack st2138-rack" data-st-list="mine"></div>
      <div class="dv-rack st2138-rack" data-st-list="heard"></div>
      <section class="dv-m498 st2138-test" aria-label="M9015 SMPTE ST 2138 test">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ST 2138 TEST</div>
        <div class="st2138-lamps"><span data-st-lamp="pass">PASS</span><span data-st-lamp="fail">FAIL</span></div>
        <div class="st2138-count" data-st-count>—</div>
        <div class="st2138-sub" data-st-target></div>
        <button type="button" class="dv-key st2138-wide" data-st-act="run">RUN</button>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>`;
    this.el.addEventListener('click', (e) => this.click(e));
    registerApiHover((el) => this.apiOf(el));
    // Poll while a module of it shows. The bay is display: contents in the Rack, so it has no box to watch.
    const timer = new ShownTimer(POLL_MS, () => this.poll());
    this.el.querySelectorAll('.st2138-tools, .st2138-test').forEach((m) => timer.watch(m));
    return this;
  }

  /** Gets GET /api/st2138 and draws it; NO TAP on a failure. Why: the face shows the live state. */
  private poll(): void {
    fetch(`${DAEMON}/api/st2138`, { cache: 'no-store' })
      .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
      .then((d) => { this.online = true; this.d = d; this.render(); })
      .catch(() => { this.online = false; this.d = null; this.render(); });
  }

  /** Sends a POST /api/st2138 and draws the reply when it is a status. Why: each key acts through it. */
  private post(body: unknown): Promise<any> {
    return fetch(`${DAEMON}/api/st2138`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      .then((r) => r.json())
      .then((d) => { if (d?.transmit) { this.d = d; this.key = ''; this.render(); } return d; });
  }

  /** Opens the TAP's test tool, with a target and a slot in the hash. Why: TEST TOOL, a slot and a provider open it. */
  private tool(target = '', slot?: number): void {
    const h = new URLSearchParams();
    if (target) h.set('target', target);
    if (slot !== undefined) h.set('slot', String(slot));
    window.open(`${DAEMON}/ST2138${h.toString() ? `#${h}` : ''}`, 'wbs-st2138');
  }

  /** Gives the address of this TAP's provider, or ''. Why: RUN and the test tool use it by default. */
  private mine(): string {
    return (this.d?.receive?.providers ?? []).find((p: any) => p.mine)?.addr ?? '';
  }

  /** Handles a click on a key, a slot or a provider. Why: each control of the face acts through it. */
  private click(e: Event): void {
    const t = e.target as HTMLElement;
    const k = t.closest<HTMLElement>('[data-st]')?.dataset.st;
    if (k && this.d) { this.post({ [k]: !this.d.transmit?.[k] }); return; }
    const act = t.closest<HTMLElement>('[data-st-act]')?.dataset.stAct;
    if (act === 'tool') { this.tool(this.target || this.mine()); return; }
    if (act === 'run') {
      const a = this.target || this.mine();
      if (a) this.post({ test: a }).then((d) => { if (d?.error) alert(d.error); this.poll(); });
      return;
    }
    const slot = t.closest<HTMLElement>('[data-st-slot]')?.dataset.stSlot;
    if (slot) { this.tool(this.mine(), +slot); return; }
    const addr = t.closest<HTMLElement>('[data-st-addr]')?.dataset.stAddr;
    if (addr) {
      // The first click picks it for RUN. A second click opens it in the test tool.
      if (this.target === addr) this.tool(addr); else { this.target = addr; this.key = ''; this.render(); }
    }
  }

  /** Gives modules of rows, 8 rows in each module (the rack lays them out). Why: SLOTS and HEARD can be long. */
  private m498(label: string, rows: string[], empty: string): string {
    const chunks: string[][] = [];
    for (let i = 0; i < Math.max(1, rows.length); i += 8) chunks.push(rows.slice(i, i + 8));
    return chunks.map((c, i) => `<div class="dv-m498">
      <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ST 2138 ${label}${chunks.length > 1 ? ` ${i + 1}` : ''}</div>
      <div class="dv-m498-body">${c.length ? c.join('') : `<div class="dv-empty">${empty}</div>`}</div>
      <i class="dv-screw dv-screw-bottom"></i>
    </div>`).join('');
  }

  /** Draws the modules, but only when what they show changed. Why: a redraw on each poll would close the hover cards. */
  private render(): void {
    const mode = this.el.querySelector<HTMLElement>('[data-st-mode]')!;
    if (this.online === false) {
      mode.textContent = 'NO TAP';
      this.el.querySelectorAll<HTMLElement>('[data-st-list]').forEach((l) => { l.innerHTML = ''; });
      return;
    }
    const d = this.d;
    if (!d) return;
    const tx = d.transmit ?? {}, rx = d.receive ?? {}, t = d.test;
    const key = JSON.stringify([tx.control, tx.advertise, tx.announced, tx.port, tx.streams, tx.devices?.length, rx.providers?.map((p: any) => p.addr), t?.running, t?.pass, t?.fail, this.target]);
    if (key === this.key) return;
    this.key = key;
    this.el.querySelectorAll<HTMLElement>('[data-st]').forEach((b) => {
      const on = !!tx[b.dataset.st!];
      b.classList.toggle('dv-on', on);
      b.classList.toggle('st2138-warn', on && b.dataset.st === 'control');
      b.setAttribute('aria-pressed', String(on));
    });
    mode.textContent = !tx.port ? 'PORT TAKEN' : `${tx.local_only ? 'LOCAL' : tx.announced ? 'ANNOUNCED' : 'SERVED'} · :${tx.port}`;
    const KEY = '<span class="dv-sq" aria-hidden="true"></span>';
    const mine = (tx.devices ?? []).map((x: any) => `<div class="dv-row${tx.streams ? ' dv-live' : ''}" data-st-slot="${x.slot}" title="Slot ${x.slot}: open in the test tool"><span class="dv-strip">
      <span class="dv-name">${x.slot} ${esc(String(x.module).toUpperCase())}</span><span class="dv-sub">${x.params} P · ${x.commands} C</span></span>${KEY}</div>`);
    this.el.querySelector('[data-st-list="mine"]')!.innerHTML = this.m498('SLOTS', mine, 'Not served');
    const heard = (rx.providers ?? []).filter((p: any) => !p.mine).map((p: any) => `<div class="dv-row${this.target === p.addr ? ' dv-open' : ''}" data-st-addr="${esc(p.addr)}" title="${esc(p.addr)} · click: test it, again: open it">
      <span class="dv-strip"><span class="dv-name">${esc(p.name)}</span><span class="dv-sub">${esc(p.addr)}</span></span>${KEY}</div>`);
    this.el.querySelector('[data-st-list="heard"]')!.innerHTML = this.m498('HEARD', heard, 'Listening…');
    const lamp = (n: string, on: boolean) => this.el.querySelector(`[data-st-lamp="${n}"]`)?.classList.toggle('st2138-lit', on);
    const done = t && !t.running;
    lamp('pass', !!done && t.fail === 0 && t.pass > 0);
    lamp('fail', !!done && t.fail > 0);
    this.el.querySelector('[data-st-count]')!.textContent = !t ? '—' : t.running ? 'TESTING' : `${t.pass} ✓ ${t.fail} ✗`;
    const label = (a: string) => (rx.providers ?? []).find((p: any) => p.addr === a)?.name ?? a;
    this.el.querySelector('[data-st-target]')!.textContent = label(this.target || this.mine()) || '—';
  }

  /** Gives the API call of the control under the pointer, or null. Why: the API hover shows it (src/app/api-hover). */
  private apiOf(el: Element): ApiTarget | null {
    if (!this.el.contains(el)) return null;
    const h = el as HTMLElement, d = h.dataset, D = this.d ?? {};
    const module = 'SMPTE ST 2138';
    const does = "The TAP's modules as ST 2138 (Catena) devices, a slot each, and a tester for any ST 2138 provider";
    if (d.st) {
      const on = !!D.transmit?.[d.st];
      return { module, does, control: d.st.toUpperCase(), value: on ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/st2138', body: { [d.st]: !on }, read: `/api/st2138 → transmit.${d.st}` };
    }
    if (d.stAct === 'run') return { module, does, control: 'RUN', value: this.target || this.mine(), method: 'POST', path: '/api/st2138', body: { test: this.target || this.mine() }, read: '/api/st2138 → test' };
    if (d.stSlot) return { module, does, control: `SLOT ${d.stSlot}`, value: '', method: 'GET', path: `:${D.transmit?.port ?? 9015}/st2138-api/v1/${d.stSlot}`, read: 'the device model' };
    return null;
  }
}
