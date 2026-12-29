// Letting a phone in, on the same Wi-Fi or from anywhere.

import { act, ask, plural, state } from './api.js';
import { build, h, icon, render } from './dom.js';
import { button, copy, dialog, group, row, section, spinner, toast, toggle } from './ui.js';

let qr = '';
let qrFor = '';
let working = '';
let redraw = () => {};
export const enter = (draw) => (redraw = draw);

async function loadQr() {
  const id = `${state.phone.address} ${state.phone.code}`;
  if (id === qrFor) return;
  qrFor = id;
  const svg = await ask('pairing_qr').catch(() => '');
  qr = svg ? 'data:image/svg+xml;utf8,' + encodeURIComponent(svg) : '';
  redraw();
}

async function during(what, f) {
  working = what;
  redraw();
  try {
    return await f();
  } finally {
    working = '';
    redraw();
  }
}

async function setRemote(on) {
  if (on && !(await ask('remote_ready'))) {
    const yes = await dialog({
      title: 'Install cloudflared?',
      text: 'Access from outside runs through a small free program from Cloudflare. No account with them is needed. DevDeck installs it with this computer’s package manager.',
      confirm: 'Install',
    });
    if (!yes || !(await during('Installing', () => act('install_remote')))) return;
  }
  during(on ? 'Connecting' : 'Closing', () => act('set_remote_access', { on }));
}

export function phoneView(go) {
  const { phone, remote, account } = state;
  if (phone.on) loadQr();
  return h(
    'div',
    { class: 'page', key: 'phone' },
    h('header', { class: 'head' }, h('div', { class: 'head-text' }, h('h1', null, 'Phone'), h('p', { class: 'lede' }, 'Start, stop and open your projects from your phone, and read what went wrong.'))),

    group(
      row({
        key: 'on',
        lead: icon('phone'),
        title: 'Phone access',
        note: phone.error || (phone.on ? 'Phones you connect can use this computer' : 'Off. Nothing on your network can reach DevDeck.'),
        trail: toggle(phone.on, 'Phone access', (on) => act('set_phone_access', { on })),
      }),
      phone.on &&
        row({
          key: 'remote',
          lead: working || remote.state === 'starting' ? spinner() : icon('globe'),
          title: 'Reach it from anywhere',
          note: working || (remote.state === 'starting' ? 'Connecting' : remote.error) || (remote.state === 'on' ? 'Works on mobile data and other networks' : 'Off. Your phone has to be on the same Wi-Fi.'),
          trail: toggle(remote.state !== 'off', 'Reach it from anywhere', setRemote),
        })
    ),

    phone.on &&
      h(
        'section',
        { class: 'section pair', key: 'pair' },
        h('div', { class: 'qr' }, qr ? h('img', { src: qr, alt: 'QR code to connect a phone', width: '188', height: '188' }) : spinner()),
        h(
          'div',
          { class: 'pair-steps' },
          h('h2', null, 'Connect a phone'),
          h('ol', null, h('li', null, 'Put the phone on the same Wi-Fi as this computer.'), h('li', null, 'Scan the code with its camera. It opens in the browser, with nothing to install.'), h('li', null, 'Using the Android app? Enter the address and code below.')),
          h(
            'dl',
            { class: 'facts' },
            h('dt', null, 'Address'),
            h('dd', { class: 'mono' }, phone.address ? h('button', { type: 'button', class: 'linkish', onclick: () => copy(phone.address, 'Address copied') }, phone.address.replace('http://', '')) : 'Not on a network'),
            h('dt', null, 'Code'),
            h('dd', { class: 'mono code' }, phone.code)
          )
        )
      ),

    phone.on && phone.connected > 0
      ? group(
          row({
            key: 'phones',
            lead: icon('check'),
            title: `${plural(phone.connected, 'connection')} remembered`,
            note: 'Each browser or app that connected with your code',
            trail: button('Disconnect all', {
              small: true,
              onclick: async () => {
                if (await dialog({ title: 'Disconnect every phone?', text: 'Each one has to scan the code again.', confirm: 'Disconnect', danger: true })) act('disconnect_phones');
              },
            }),
          })
        )
      : null,

    phone.on &&
      section(
        'Account',
        null,
        group(
          account
            ? row({ key: 'in', lead: icon('user'), title: account, note: 'Sign in with this on the Android app and it finds this computer by itself', trail: button('Sign out', { small: true, onclick: () => act('sign_out') }) })
            : row({ key: 'out', lead: icon('user'), title: 'Find this computer without a code', note: 'Optional. Sign in here and in the Android app, and they find each other from anywhere.', trail: button('Sign in', { small: true, onclick: () => signIn() }) })
        )
      )
  );
}

function signIn() {
  let mode = 'in';
  const el = build(h('dialog', { class: 'sheet', oncancel: () => setTimeout(() => el.remove()) }));
  document.body.append(el);
  const close = () => (el.close(), el.remove());
  const draw = (error, busy) => {
    const texts = { in: ['Sign in', 'Sign in'], up: ['Create an account', 'Create account'], reset: ['Reset your password', 'Send the email'] }[mode];
    render(
      el,
      h(
        'form',
        {
          key: mode,
          onsubmit: async (e) => {
            e.preventDefault();
            const { email, password } = e.currentTarget.elements;
            const args = { email: email.value.trim(), password: password?.value };
            draw('', true);
            try {
              if (mode === 'in') {
                await ask('sign_in', args);
                close();
                toast('Signed in');
              } else {
                const said = await ask(mode === 'up' ? 'sign_up' : 'reset_password', mode === 'up' ? args : { email: args.email });
                close();
                toast(said);
              }
            } catch (err) {
              draw(String(err));
            }
          },
        },
        h('h2', null, texts[0]),
        h('label', { class: 'label' }, 'Email', h('input', { class: 'field', name: 'email', type: 'email', required: true, autocomplete: 'username' })),
        mode !== 'reset' && h('label', { class: 'label' }, 'Password', h('input', { class: 'field', name: 'password', type: 'password', required: true, minlength: '8', autocomplete: mode === 'up' ? 'new-password' : 'current-password' })),
        error && h('p', { class: 'form-error', role: 'alert' }, error),
        h(
          'div',
          { class: 'sheet-links' },
          mode === 'in' ? [link('Create an account', 'up'), link('Forgot password', 'reset')] : link('Back to sign in', 'in')
        ),
        h('div', { class: 'sheet-actions' }, button('Cancel', { onclick: close }), h('button', { type: 'submit', class: 'btn btn-main', disabled: !!busy }, busy && spinner(), h('span', null, texts[1])))
      )
    );
  };
  const link = (text, to) => h('button', { type: 'button', class: 'linkish', key: to, onclick: () => ((mode = to), draw()) }, text);
  draw();
  el.showModal();
}
