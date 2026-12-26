/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * M9015, the face of SMPTE (Society of Motion Picture and Television Engineers) ST 2138 (Catena): a tab of the Discovery
 * bay. The TAP does the work (GET / POST /api/st2138, this repository's rust/). Its test tool is the TAP's own page /ST2138 (web/st2138.html).
 *
 * The user asked for it (user, 2026-12-12: "like the ember and the IS-12 I would like a SMPTE ST2138 transmitter of
 * all the devices, and I would like a thing to do that").
 *
 * - PROVIDER: the TAP's ST 2138-A REST (Representational State Transfer) API (Application Programming Interface) (:9015). CONTROL lets consumers set values and run commands (off: read
 *   only). ADVERTISE announces it on Bonjour. TEST TOOL opens the TAP's test page.
 * - SLOTS: the devices, one for each TAP module, each in its own slot. A click opens the test tool at that slot.
 * - HEARD: the providers on the network (Bonjour, added by hand). The first click picks one for RUN. A second click
 *   opens it in the test tool.
 * - TEST: the last test: PASS / FAIL and its counts. RUN tests the picked provider (this TAP's by default).
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { tapBase } from '../../src/core/tap-base';
import { tell } from '../../src/app/ask';

/** The address of the local Tap. Why: the Tap serves /api/st2138 and /ST2138 on this port. */
const DAEMON = tapBase();
/** The model number on every module of this tab: the port of the provider. */
const MODEL = 'M9015';
/** The poll interval (milliseconds) while the face shows. */
const POLL_MILLISECONDS = 2000;

/** Escapes text for HTML (Hypertext Markup Language). Why: provider names come from the network. */
const escapeHtml = (text: unknown) =>
  String(text ?? '').replace(/[&<>"]/g, (character) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[character]!));

/**
 * The ST 2138 tab: the PROVIDER, SLOTS, HEARD and TEST modules, their poll and their clicks.
 *
 * Why: src/views/discovery-view.ts mounts it in the Discovery bay.
 */
export class St2138View {
  private reply: any = null;
  private online: boolean | null = null;
  private key = '';
  /** The provider that RUN tests (empty: this TAP's). */
  private target = '';

  constructor(private root: HTMLElement) {}

  /** Draws the modules and starts the poll while they show. Why: the Discovery bay calls it once. */
  build(): this {
    this.root.innerHTML = `
      <section class="dv-m498 st2138-tools" data-rack-break="page" data-rack-group="SMPTE ST 2138" aria-label="M9015 SMPTE ST 2138 provider">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ST 2138 PROVIDER</div>
        <div class="st2138-keys">
          <button type="button" class="wbs-key dv-key" data-st="advertise" title="This TAP's ST 2138 provider on Bonjour (_st2138._tcp)">ADVERTISE</button>
          <button type="button" class="wbs-key dv-key" data-st="control" title="Consumers may set values and run commands (off: read only)">CONTROL</button>
        </div>
        <div class="st2138-mode" data-st-mode></div>
        <button type="button" class="wbs-key dv-key st2138-wide" data-st-act="tool" title="The TAP's ST 2138 test tool (/ST2138)">TEST TOOL</button>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <div class="dv-rack st2138-rack" data-st-list="mine"></div>
      <div class="dv-rack st2138-rack" data-st-list="heard"></div>
      <section class="dv-m498 st2138-test" aria-label="M9015 SMPTE ST 2138 test">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ST 2138 TEST</div>
        <div class="st2138-lamps"><span data-st-lamp="pass">PASS</span><span data-st-lamp="fail">FAIL</span></div>
        <div class="st2138-count" data-st-count>—</div>
        <div class="st2138-sub" data-st-target></div>
        <button type="button" class="wbs-key dv-key st2138-wide" data-st-act="run">RUN</button>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>`;
    this.root.addEventListener('click', (event) => this.click(event));
    registerApiHover((element) => this.apiOf(element));
    // Poll while a module of it shows. The bay is display: contents in the Rack, so it has no box to watch.
    const timer = new ShownTimer(POLL_MILLISECONDS, () => this.poll());
    this.root.querySelectorAll('.st2138-tools, .st2138-test').forEach((module) => timer.watch(module));
    return this;
  }

  /** Gets GET /api/st2138 and draws it; NO TAP on a failure. Why: the face shows the live state. */
  private poll(): void {
    fetch(`${DAEMON}/api/st2138`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((reply) => { this.online = true; this.reply = reply; this.render(); })
      .catch(() => { this.online = false; this.reply = null; this.render(); });
  }

  /** Sends a POST /api/st2138 and draws the reply when it is a status. Why: each key acts through it. */
  private post(body: unknown): Promise<any> {
    return fetch(`${DAEMON}/api/st2138`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      .then((response) => response.json())
      .then((reply) => { if (reply?.transmit) { this.reply = reply; this.key = ''; this.render(); } return reply; });
  }

  /** Opens the TAP's test tool, with a target and a slot in the hash. Why: TEST TOOL, a slot and a provider open it. */
  private tool(target = '', slot?: number): void {
    const hash = new URLSearchParams();
    if (target) hash.set('target', target);
    if (slot !== undefined) hash.set('slot', String(slot));
    window.open(`${DAEMON}/ST2138${hash.toString() ? `#${hash}` : ''}`, 'wbs-st2138');
  }

  /** Gives the address of this TAP's provider, or ''. Why: RUN and the test tool use it by default. */
  private mine(): string {
    return (this.reply?.receive?.providers ?? []).find((provider: any) => provider.mine)?.addr ?? '';
  }

  /** Handles a click on a key, a slot or a provider. Why: each control of the face acts through it. */
  private click(event: Event): void {
    const clicked = event.target as HTMLElement;
    const setting = clicked.closest<HTMLElement>('[data-st]')?.dataset.st;
    if (setting && this.reply) { this.post({ [setting]: !this.reply.transmit?.[setting] }); return; }
    const act = clicked.closest<HTMLElement>('[data-st-act]')?.dataset.stAct;
    if (act === 'tool') { this.tool(this.target || this.mine()); return; }
    if (act === 'run') {
      const address = this.target || this.mine();
      if (address) this.post({ test: address }).then((reply) => { if (reply?.error) void tell(reply.error); this.poll(); });
      return;
    }
    const slot = clicked.closest<HTMLElement>('[data-st-slot]')?.dataset.stSlot;
    if (slot) { this.tool(this.mine(), +slot); return; }
    const address = clicked.closest<HTMLElement>('[data-st-addr]')?.dataset.stAddr;
    if (address) {
      // The first click picks it for RUN. A second click opens it in the test tool.
      if (this.target === address) this.tool(address); else { this.target = address; this.key = ''; this.render(); }
    }
  }

  /** Gives modules of rows, 8 rows in each module (the rack lays them out). Why: SLOTS and HEARD can be long. */
  private rackModules(label: string, rows: string[], empty: string): string {
    const chunks: string[][] = [];
    for (let start = 0; start < Math.max(1, rows.length); start += 8) chunks.push(rows.slice(start, start + 8));
    return chunks.map((chunk, index) => `<div class="dv-m498">
      <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ST 2138 ${label}${chunks.length > 1 ? ` ${index + 1}` : ''}</div>
      <div class="dv-m498-body">${chunk.length ? chunk.join('') : `<div class="dv-empty">${empty}</div>`}</div>
      <i class="dv-screw dv-screw-bottom"></i>
    </div>`).join('');
  }

  /** Draws the modules, but only when what they show changed. Why: a redraw on each poll would close the hover cards. */
  private render(): void {
    const mode = this.root.querySelector<HTMLElement>('[data-st-mode]')!;
    if (this.online === false) {
      mode.textContent = 'NO TAP';
      this.root.querySelectorAll<HTMLElement>('[data-st-list]').forEach((list) => { list.innerHTML = ''; });
      return;
    }
    const reply = this.reply;
    if (!reply) return;
    const transmit = reply.transmit ?? {}, receive = reply.receive ?? {}, test = reply.test;
    const key = JSON.stringify([transmit.control, transmit.advertise, transmit.announced, transmit.port, transmit.streams, transmit.devices?.length, receive.providers?.map((provider: any) => provider.addr), test?.running, test?.pass, test?.fail, this.target]);
    if (key === this.key) return;
    this.key = key;
    this.root.querySelectorAll<HTMLElement>('[data-st]').forEach((button) => {
      const on = !!transmit[button.dataset.st!];
      button.classList.toggle('dv-on', on);
      button.classList.toggle('st2138-warn', on && button.dataset.st === 'control');
      button.setAttribute('aria-pressed', String(on));
    });
    mode.textContent = !transmit.port ? 'PORT TAKEN' : `${transmit.local_only ? 'LOCAL' : transmit.announced ? 'ANNOUNCED' : 'SERVED'} · :${transmit.port}`;
    const KEY = '<span class="dv-sq" aria-hidden="true"></span>';
    const mine = (transmit.devices ?? []).map((device: any) => `<div class="dv-row${transmit.streams ? ' dv-live' : ''}" data-st-slot="${device.slot}" title="Slot ${device.slot}: open in the test tool"><span class="dv-strip">
      <span class="dv-name">${device.slot} ${escapeHtml(String(device.module).toUpperCase())}</span><span class="dv-sub">${device.params} P · ${device.commands} C</span></span>${KEY}</div>`);
    this.root.querySelector('[data-st-list="mine"]')!.innerHTML = this.rackModules('SLOTS', mine, 'Not served');
    const heard = (receive.providers ?? []).filter((provider: any) => !provider.mine).map((provider: any) => `<div class="dv-row${this.target === provider.addr ? ' dv-open' : ''}" data-st-addr="${escapeHtml(provider.addr)}" title="${escapeHtml(provider.addr)} · click: test it, again: open it">
      <span class="dv-strip"><span class="dv-name">${escapeHtml(provider.name)}</span><span class="dv-sub">${escapeHtml(provider.addr)}</span></span>${KEY}</div>`);
    this.root.querySelector('[data-st-list="heard"]')!.innerHTML = this.rackModules('HEARD', heard, 'Listening…');
    const lamp = (name: string, on: boolean) => this.root.querySelector(`[data-st-lamp="${name}"]`)?.classList.toggle('st2138-lit', on);
    const done = test && !test.running;
    lamp('pass', !!done && test.fail === 0 && test.pass > 0);
    lamp('fail', !!done && test.fail > 0);
    this.root.querySelector('[data-st-count]')!.textContent = !test ? '—' : test.running ? 'TESTING' : `${test.pass} ✓ ${test.fail} ✗`;
    const label = (address: string) => (receive.providers ?? []).find((provider: any) => provider.addr === address)?.name ?? address;
    this.root.querySelector('[data-st-target]')!.textContent = label(this.target || this.mine()) || '—';
  }

  /** Gives the API call of the control under the pointer, or null. Why: the API hover shows it (src/app/api-hover). */
  private apiOf(element: Element): ApiTarget | null {
    if (!this.root.contains(element)) return null;
    const data = (element as HTMLElement).dataset, reply = this.reply ?? {};
    const module = 'SMPTE ST 2138';
    const does = "The TAP's modules as ST 2138 (Catena) devices, a slot each, and a tester for any ST 2138 provider";
    if (data.st) {
      const on = !!reply.transmit?.[data.st];
      return { module, does, control: data.st.toUpperCase(), value: on ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/st2138', body: { [data.st]: !on }, read: `/api/st2138 → transmit.${data.st}` };
    }
    if (data.stAct === 'run') return { module, does, control: 'RUN', value: this.target || this.mine(), method: 'POST', path: '/api/st2138', body: { test: this.target || this.mine() }, read: '/api/st2138 → test' };
    if (data.stSlot) return { module, does, control: `SLOT ${data.stSlot}`, value: '', method: 'GET', path: `:${reply.transmit?.port ?? 9015}/st2138-api/v1/${data.stSlot}`, read: 'the device model' };
    return null;
  }
}
