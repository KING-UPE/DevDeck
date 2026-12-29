// What a script prints, as it prints it.

import { fresh, paint, plain } from './ansi.js';
import { act, ask } from './api.js';

const MAX = 2000;

/** Owns one element and keeps it showing one script's output. */
export class LogView {
  constructor() {
    this.key = null;
    // Lines are numbered from 0, so nothing shown yet is -1.
    this.last = -1;
    this.stick = true;
    this.waiting = [];
    this.asked = 0;
  }

  attach(el) {
    this.el = el;
    el.addEventListener('scroll', () => {
      this.stick = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
      el.parentElement?.classList.toggle('is-behind', !this.stick);
    });
    const key = this.key;
    this.key = null;
    this.show(key);
  }

  async show(key) {
    if (key === this.key || !this.el) {
      this.key = key;
      return;
    }
    this.key = key;
    this.last = -1;
    this.stick = true;
    this.waiting = [];
    this.el.replaceChildren();
    // The same script can be asked for twice in one breath. The last one wins.
    const mine = ++this.asked;
    const lines = await ask('watch_log', { key });
    if (this.asked === mine) this.add(lines);
  }

  /** New output, for whichever script it belongs to. */
  output({ key, lines }) {
    if (key === this.key) this.add(lines);
  }

  add(lines) {
    if (!this.waiting.length) requestAnimationFrame(() => this.flush());
    this.waiting.push(...lines);
  }

  flush() {
    // A line can arrive both in the answer and as news.
    const lines = fresh(this.waiting, this.last);
    this.last = lines.at(-1)?.seq ?? this.last;
    this.waiting = [];
    if (!lines.length || !this.el) return;
    // A new run starts on an empty page.
    const begun = lines.findLastIndex((l) => l.first);
    if (begun >= 0) {
      lines.splice(0, begun);
      this.el.replaceChildren();
    }
    const open = (url) => act('open_url', { url });
    const some = document.createDocumentFragment();
    let line = this.el.lastElementChild;
    for (const l of lines) {
      if (!l.more || !line) {
        line = document.createElement('div');
        line.className = `line line-${l.stream}`;
        some.append(line);
      }
      paint(line, l.text, open);
      if (!line.firstChild) line.append('\u200b');
    }
    this.el.append(some);
    while (this.el.childElementCount > MAX) this.el.firstElementChild.remove();
    if (this.stick) this.toEnd();
  }

  toEnd() {
    this.el.scrollTop = this.el.scrollHeight;
  }

  async clear() {
    if (!this.key) return;
    await act('clear_log', { key: this.key });
    this.el.replaceChildren();
  }

  text() {
    return [...this.el.children].map((l) => plain(l.textContent.replace('\u200b', ''))).join('\n');
  }
}
