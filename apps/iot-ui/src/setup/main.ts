//! The access point's own page. It is a separate entry with no framework and inline styles,
//! because it is the one page that has to arrive over a weak link.

const KEY_STORAGE = 'vanling.device-key';
const LANG_STORAGE = 'vanling.lang';
const SCAN_ATTEMPTS = 25;
const SCAN_INTERVAL = 600;
const RESCAN_ATTEMPTS = 3;

type Lang = 'zh' | 'en';

interface Words {
  setup: string;
  intro: string;
  scanning: string;
  empty: string;
  rescan: string;
  secured: string;
  open: string;
  saved: string;
  passwordHint: string;
  join: string;
  cancel: string;
  joining: string;
  joined: string;
  failed: string;
  timeout: string;
  left: string;
  keyTitle: string;
  keyHint: string;
  keySave: string;
  keySaved: string;
  keyInvalid: string;
  webTitle: string;
  webHint: string;
  webHttp: string;
  webHttps: string;
  webRedirect: string;
  webRedirectHint: string;
  webSave: string;
  webSaved: string;
  webTlsMissing: string;
  webNeedOne: string;
}

const WORDS: Record<Lang, Words> = {
  zh: {
    setup: '配网模式',
    intro: '选择设备要加入的 Wi-Fi。提交后设备会关闭热点并加入该网络。',
    scanning: '正在扫描附近的网络…',
    empty: '没有扫描到网络，可以重新扫描。',
    rescan: '重新扫描',
    secured: '加密',
    open: '开放',
    saved: '已保存',
    passwordHint: '密码（开放网络留空）',
    join: '加入网络',
    cancel: '取消',
    joining: '正在加入 {ssid}…',
    joined: '已提交。设备关闭热点并加入 {ssid}，请在路由器或设备面板上找它的地址。',
    failed: '失败：{message}',
    timeout: '设备没有响应，请再试一次。',
    left: '设备已退出配网模式，请到它的局域网地址继续。',
    keyTitle: '设备密钥',
    keyHint: '局域网控制台用它登录；保存在设备上，重启后不变。',
    keySave: '保存密钥',
    keySaved: '密钥已保存到设备',
    keyInvalid: '密钥要 8 位，只用 A–Z 和 2–7。',
    webTitle: '接入局域网后的访问方式',
    webHint: '配网热点本身始终是 HTTP；下面决定设备接入 Wi-Fi 后监听的端口。',
    webHttp: '启用 HTTP（80 端口）',
    webHttps: '启用 HTTPS（443 端口）',
    webRedirect: 'HTTP 自动跳转到 HTTPS',
    webRedirectHint: '开启后 80 端口只做跳转，不提供完整页面；需同时开启 HTTP 与 HTTPS。',
    webSave: '保存访问设置',
    webSaved: '访问设置已保存，接入局域网后生效。',
    webTlsMissing: '此固件不带 TLS，只能使用 HTTP。',
    webNeedOne: 'HTTP 与 HTTPS 至少保留一个。',
  },
  en: {
    setup: 'setup mode',
    intro: 'Pick the Wi-Fi the device should join. Its access point closes right after.',
    scanning: 'Scanning nearby networks…',
    empty: 'No networks yet; scan again.',
    rescan: 'Scan again',
    secured: 'secured',
    open: 'open',
    saved: 'saved',
    passwordHint: 'Password (empty for an open network)',
    join: 'Join network',
    cancel: 'Cancel',
    joining: 'Joining {ssid}…',
    joined: 'Submitted. The device is leaving its access point for {ssid}; find its address on your router or the panel.',
    failed: 'Failed: {message}',
    timeout: 'The device did not answer; try again.',
    left: 'The device has left setup mode; continue at its LAN address.',
    keyTitle: 'Device key',
    keyHint: 'The LAN console logs in with it; it is kept on the device and survives a reset.',
    keySave: 'Save key',
    keySaved: 'Key saved on the device',
    keyInvalid: 'A key is eight characters from A–Z and 2–7.',
    webTitle: 'Web access after joining Wi-Fi',
    webHint: 'The setup access point always stays on HTTP; these settings choose the listeners on your network.',
    webHttp: 'Enable HTTP (port 80)',
    webHttps: 'Enable HTTPS (port 443)',
    webRedirect: 'Redirect HTTP to HTTPS',
    webRedirectHint: 'Port 80 only redirects and serves no full page; requires both HTTP and HTTPS.',
    webSave: 'Save web access',
    webSaved: 'Web access saved; it applies after the device joins Wi-Fi.',
    webTlsMissing: 'This firmware has no TLS; only HTTP is available.',
    webNeedOne: 'Keep HTTP or HTTPS on.',
  },
};

interface Hello {
  name: string;
  mac: string;
  setup: boolean;
}

interface Row {
  ssid: string;
  bssid: string;
  rssi: number;
  bars: number;
  secured: boolean;
  saved: boolean;
}

interface Notice {
  kind: 'info' | 'error';
  text: string;
}

interface WebConfig {
  http: boolean;
  https: boolean;
  redirect: boolean;
  tls: boolean;
}

interface View {
  lang: Lang;
  name: string;
  mac: string;
  setup: boolean;
  rows: Row[] | null;
  busy: boolean;
  notice: Notice | null;
  asking: Row | null;
  joined: string | null;
  key: string;
  keyNotice: Notice | null;
  web: WebConfig | null;
  webBusy: boolean;
  webNotice: Notice | null;
}

class Unavailable extends Error {}

class HttpError extends Error {
  // `declare`: a class field would pull in a helper chunk shared with the console entry.
  declare status: number;

  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

/// A scan takes the radio off the air, so a poll can fail at the network layer, not only with 503.
const transient = (reason: unknown) =>
  reason instanceof Unavailable || !(reason instanceof HttpError) || reason.status >= 500;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const describe = (reason: unknown) => (reason instanceof Error ? reason.message : String(reason));

function getDeviceKey(): string | null {
  return localStorage.getItem(KEY_STORAGE);
}

function setDeviceKey(key: string | null) {
  if (key) {
    localStorage.setItem(KEY_STORAGE, key);
  } else {
    localStorage.removeItem(KEY_STORAGE);
  }
}

async function call(path: string, init: RequestInit = {}, auth = true): Promise<Response> {
  const headers = new Headers(init.headers);
  const key = getDeviceKey();
  if (auth && key) {
    headers.set('X-Device-Key', key);
  }
  const response = await fetch(path, { ...init, headers, cache: 'no-store' });
  if (response.status === 503) {
    throw new Unavailable('not ready');
  }
  if (!response.ok) {
    throw new HttpError(response.status, `${response.status} ${await response.text()}`.trim());
  }
  return response;
}

async function hello(): Promise<Hello> {
  return (await (await call('/api/v1/hello', {}, false)).json()) as Hello;
}

async function openSession(): Promise<string> {
  const body = (await (await call('/api/v1/session', { method: 'POST' }, false)).json()) as {
    key: string;
  };
  return body.key;
}

async function fetchScan(): Promise<Row[]> {
  return (await (await call('/api/v1/scan')).json()) as Row[];
}

async function sendAction(action: object): Promise<void> {
  await call('/api/v1/action', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(action),
  });
}

/// Eight characters, base32: the same rule the firmware applies.
const KEY = /^[A-Z2-7]{8}$/;

async function putKey(key: string): Promise<void> {
  await call('/api/v1/key', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ key }),
  });
}

async function fetchWeb(): Promise<WebConfig> {
  return (await (await call('/api/v1/web')).json()) as WebConfig;
}

async function putWeb(web: WebConfig): Promise<void> {
  await call('/api/v1/web', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ http: web.http, https: web.https, redirect: web.redirect }),
  });
}

function storedLanguage(): Lang {
  const stored = localStorage.getItem(LANG_STORAGE);
  if (stored === 'en' || stored === 'zh') {
    return stored;
  }
  return navigator.language.toLowerCase().startsWith('zh') ? 'zh' : 'en';
}

const word = (view: View, key: keyof Words) => WORDS[view.lang][key];

function fill(template: string, key: string, value: string): string {
  return template.replace(`{${key}}`, value);
}

function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  text?: string,
  className?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (text !== undefined) {
    node.textContent = text;
  }
  if (className) {
    node.className = className;
  }
  return node;
}

function render(view: View) {
  const root = document.getElementById('root');
  if (!root) {
    return;
  }
  document.documentElement.lang = view.lang === 'zh' ? 'zh-Hans' : 'en';
  document.title = view.name ? `${view.name} · ${word(view, 'setup')}` : 'vanling';

  const header = element('header');
  const titles = element('div');
  titles.append(
    element('h1', word(view, 'setup')),
    element('p', [view.name, view.mac].filter(Boolean).join(' · '), 'sub'),
  );
  const language = element('button', view.lang === 'zh' ? 'EN' : '中文', 'ghost');
  language.type = 'button';
  language.addEventListener('click', () => {
    view.lang = view.lang === 'zh' ? 'en' : 'zh';
    localStorage.setItem(LANG_STORAGE, view.lang);
    render(view);
  });
  header.append(titles, language);

  const body: HTMLElement[] = [header, element('p', word(view, 'intro'), 'intro')];
  if (view.notice) {
    body.push(element('p', view.notice.text, `notice ${view.notice.kind}`));
  }
  body.push(keyField(view));
  if (view.web) {
    body.push(webPanel(view));
  }
  if (view.rows === null && view.busy) {
    body.push(element('p', word(view, 'scanning'), 'intro'));
  }
  if (view.rows?.length === 0) {
    body.push(element('p', word(view, 'empty'), 'intro'));
  }
  if (view.rows && view.rows.length > 0) {
    const list = element('ul');
    for (const row of view.rows) {
      list.append(networkRow(view, row));
      if (view.asking === row) {
        list.append(passwordRow(view, row));
      }
    }
    body.push(list);
  }
  if (!view.joined) {
    const rescan = element('button', word(view, 'rescan'), 'action');
    rescan.type = 'button';
    rescan.disabled = view.busy;
    rescan.addEventListener('click', () => void scanNow(view));
    body.push(rescan);
  }
  root.replaceChildren(...body);
}

/// Opens with the key the device is running, and saves it as soon as the page loads, so a
/// fresh device keeps it across a reset without the user doing anything.
function keyField(view: View): HTMLElement {
  const section = element('section', undefined, 'ask');
  section.append(element('p', word(view, 'keyTitle'), 'sub'));
  const form = element('form');
  const input = element('input');
  input.value = view.key;
  input.maxLength = 8;
  input.autocomplete = 'off';
  input.autocapitalize = 'characters';
  input.spellcheck = false;
  input.addEventListener('input', () => {
    view.key = input.value.toUpperCase();
    input.value = view.key;
  });
  const save = element('button', word(view, 'keySave'), 'action');
  save.type = 'submit';
  save.disabled = view.busy;
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    void saveKey(view);
  });
  form.append(input, save);
  section.append(form, element('p', word(view, 'keyHint'), 'intro'));
  if (view.keyNotice) {
    section.append(element('p', view.keyNotice.text, `notice ${view.keyNotice.kind}`));
  }
  return section;
}

async function saveKey(view: View) {
  const key = view.key.trim().toUpperCase();
  if (!KEY.test(key)) {
    view.keyNotice = { kind: 'error', text: word(view, 'keyInvalid') };
    render(view);
    return;
  }
  view.busy = true;
  render(view);
  try {
    await putKey(key);
    setDeviceKey(key);
    view.key = key;
    view.keyNotice = { kind: 'info', text: word(view, 'keySaved') };
    try {
      view.web = await fetchWeb();
    } catch (reason) {
      view.webNotice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
    }
  } catch (reason) {
    view.keyNotice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
  }
  view.busy = false;
  render(view);
}


function webPanel(view: View): HTMLElement {
  const web = view.web!;
  const section = element('section', undefined, 'ask web');
  section.append(element('p', word(view, 'webTitle'), 'sub'));
  section.append(element('p', word(view, 'webHint'), 'intro'));
  if (!web.tls) {
    section.append(element('p', word(view, 'webTlsMissing'), 'notice error'));
  }
  const check = (key: 'http' | 'https' | 'redirect', label: keyof Words, disabled: boolean) => {
    const row = element('label', undefined, 'check');
    const box = element('input');
    box.type = 'checkbox';
    box.checked = web[key];
    box.disabled = disabled || view.webBusy;
    box.addEventListener('change', () => {
      web[key] = box.checked;
      if (!web.http || !web.https) {
        web.redirect = false;
      }
      view.webNotice = null;
      render(view);
    });
    row.append(box, element('span', word(view, label)));
    return row;
  };
  section.append(check('http', 'webHttp', !web.tls));
  section.append(check('https', 'webHttps', !web.tls));
  section.append(check('redirect', 'webRedirect', !web.tls || !web.http || !web.https));
  section.append(element('p', word(view, 'webRedirectHint'), 'intro'));
  if (view.webNotice) {
    section.append(element('p', view.webNotice.text, `notice ${view.webNotice.kind}`));
  }
  const save = element('button', word(view, 'webSave'), 'action');
  save.type = 'button';
  save.disabled = !web.tls || view.webBusy || (!web.http && !web.https);
  save.addEventListener('click', () => void saveWebSettings(view));
  section.append(save);
  return section;
}

async function saveWebSettings(view: View) {
  const web = view.web;
  if (!web) {
    return;
  }
  if (!web.http && !web.https) {
    view.webNotice = { kind: 'error', text: word(view, 'webNeedOne') };
    render(view);
    return;
  }
  view.webBusy = true;
  view.webNotice = null;
  render(view);
  try {
    await putWeb(web);
    view.webBusy = false;
    view.webNotice = { kind: 'info', text: word(view, 'webSaved') };
  } catch (reason) {
    view.webBusy = false;
    view.webNotice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
  }
  render(view);
}

function networkRow(view: View, row: Row): HTMLElement {
  const item = element('li');
  const button = element('button', undefined, 'row');
  button.type = 'button';
  button.disabled = view.busy || view.joined !== null;
  const ssid = element('span', row.ssid, 'ssid');
  button.append(ssid);
  if (row.saved) {
    button.append(element('span', word(view, 'saved'), 'tag'));
  }
  const security = row.secured ? word(view, 'secured') : word(view, 'open');
  button.append(element('span', `${security} · ${row.rssi} dBm`, 'meta'));
  button.addEventListener('click', () => {
    if (row.secured) {
      view.asking = row;
      render(view);
      return;
    }
    void join(view, row, '');
  });
  item.append(button);
  return item;
}

function passwordRow(view: View, row: Row): HTMLElement {
  const item = element('li', undefined, 'ask');
  const form = element('form');
  const input = element('input');
  input.type = 'password';
  input.placeholder = word(view, 'passwordHint');
  input.autocomplete = 'off';
  input.autocapitalize = 'off';
  const submit = element('button', word(view, 'join'), 'action');
  submit.type = 'submit';
  const cancel = element('button', word(view, 'cancel'), 'ghost');
  cancel.type = 'button';
  cancel.addEventListener('click', () => {
    view.asking = null;
    render(view);
  });
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    void join(view, row, input.value);
  });
  form.append(input, submit, cancel);
  item.append(form);
  queueMicrotask(() => input.focus());
  return item;
}

async function loadScan(view: View) {
  try {
    view.rows = await fetchScan();
  } catch (reason) {
    view.notice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
  }
  view.busy = false;
  render(view);
}

async function scanNow(view: View) {
  view.busy = true;
  view.notice = null;
  render(view);
  try {
    await askRescan();
    for (let attempt = 0; attempt < SCAN_ATTEMPTS; attempt += 1) {
      await sleep(SCAN_INTERVAL);
      try {
        view.rows = await fetchScan();
        view.busy = false;
        render(view);
        return;
      } catch (reason) {
        if (!transient(reason)) {
          throw reason;
        }
      }
    }
  } catch (reason) {
    view.notice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
    view.busy = false;
    render(view);
    return;
  }
  view.notice = { kind: 'error', text: word(view, 'timeout') };
  view.busy = false;
  render(view);
}

async function askRescan() {
  let last: unknown = new Unavailable('not ready');
  for (let attempt = 0; attempt < RESCAN_ATTEMPTS; attempt += 1) {
    try {
      await sendAction({ op: 'network', action: 'rescan' });
      return;
    } catch (reason) {
      last = reason;
      if (!transient(reason)) {
        throw reason;
      }
      await sleep(SCAN_INTERVAL);
    }
  }
  throw last;
}

async function join(view: View, row: Row, password: string) {
  view.asking = null;
  view.busy = true;
  view.notice = { kind: 'info', text: fill(word(view, 'joining'), 'ssid', row.ssid) };
  render(view);
  try {
    await sendAction({ op: 'network', action: 'join', ssid: row.ssid, password });
    view.joined = row.ssid;
    view.notice = { kind: 'info', text: fill(word(view, 'joined'), 'ssid', row.ssid) };
  } catch (reason) {
    view.notice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
  }
  view.busy = false;
  render(view);
}

async function main() {
  const view: View = {
    lang: storedLanguage(),
    name: '',
    mac: '',
    setup: true,
    rows: null,
    busy: true,
    notice: null,
    asking: null,
    joined: null,
    key: '',
    keyNotice: null,
    web: null,
    webBusy: false,
    webNotice: null,
  };
  render(view);
  try {
    const info = await hello();
    view.name = info.name;
    view.mac = info.mac;
    view.setup = info.setup;
  } catch {
    // A device that already left setup still answers the session below, not this page.
  }
  if (!view.setup) {
    view.notice = { kind: 'error', text: word(view, 'left') };
    view.busy = false;
    render(view);
    return;
  }
  try {
    const key = await openSession();
    setDeviceKey(key);
    view.key = key;
    await putKey(key);
    view.keyNotice = { kind: 'info', text: word(view, 'keySaved') };
    try {
      view.web = await fetchWeb();
    } catch (reason) {
      view.webNotice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
    }
  } catch (reason) {
    view.notice = { kind: 'error', text: fill(word(view, 'failed'), 'message', describe(reason)) };
    view.busy = false;
    render(view);
    return;
  }
  await loadScan(view);
}

void main();

// Marked a module so tests can import the entry.
export {};
