// Opens a site's pages in a browser nobody sees and prints what went wrong, as JSON after `PAGES:`. Runs with the Node.js of
// the project's machine and nothing else, so nothing is installed. Without a browser it only asks whether the pages answer.
const { spawn } = require('node:child_process')
const crypto = require('node:crypto'), fs = require('node:fs'), net = require('node:net'), os = require('node:os'), path = require('node:path')
const { base, paths, most, browsers } = JSON.parse(process.env.UANOPS_PAGES)
const wait = ms => new Promise(r => setTimeout(r, ms))
const FIRST = 90000, QUIET = 700

// Counting a visit is not what this is for.
const COUNTERS = ['googletagmanager.com', 'google-analytics.com', 'va.vercel-scripts.com', '/_vercel/insights', '/_vercel/speed-insights', 'plausible.io', 'posthog.com', 'hotjar.com', 'clarity.ms', 'connect.facebook.net', 'segment.com', 'umami.is']

function browser() {
  if (!browsers) return null
  const all = process.platform === 'win32'
    ? [process.env['ProgramFiles'], process.env['ProgramFiles(x86)'], process.env.LOCALAPPDATA].filter(Boolean).flatMap(d => [['Google Chrome', 'Google/Chrome/Application/chrome.exe'], ['Microsoft Edge', 'Microsoft/Edge/Application/msedge.exe']].map(([n, f]) => [n, path.join(d, f)]))
    : [['Google Chrome', 'google-chrome'], ['Google Chrome', 'google-chrome-stable'], ['Chromium', 'chromium'], ['Chromium', 'chromium-browser'], ['Microsoft Edge', 'microsoft-edge'], ['Brave', 'brave-browser']]
      .flatMap(([n, f]) => (process.env.PATH || '').split(':').filter(Boolean).map(d => [n, path.join(d, f)]))
  return all.find(([, f]) => fs.existsSync(f)) || null
}

// The little of WebSocket that talking to a browser on this machine takes. Node.js has its own only since 22.
function connect(url) {
  const u = new URL(url)
  return new Promise((done, fail) => {
    const s = net.connect(+u.port, u.hostname)
    let buf = Buffer.alloc(0), parts = [], open = false, id = 0
    const asked = new Map(), heard = []
    const send = text => {
      const data = Buffer.from(text), mask = crypto.randomBytes(4)
      const head = data.length < 126 ? Buffer.from([0x81, 0x80 | data.length]) : data.length < 65536 ? Buffer.from([0x81, 0xfe, data.length >> 8, data.length & 255]) : Buffer.concat([Buffer.from([0x81, 0xff, 0, 0, 0, 0]), Buffer.from(Uint32Array.of(data.length).buffer).reverse()])
      for (let i = 0; i < data.length; i++) data[i] ^= mask[i & 3]
      s.write(Buffer.concat([head, mask, data]))
    }
    const gone = e => { fail(e || new Error('the browser closed')); for (const a of asked.values()) a.no(new Error('the browser closed')); asked.clear() }
    s.on('error', gone).on('close', () => gone())
    s.on('connect', () => s.write(`GET ${u.pathname} HTTP/1.1\r\nHost: ${u.host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ${crypto.randomBytes(16).toString('base64')}\r\nSec-WebSocket-Version: 13\r\n\r\n`))
    s.on('data', d => {
      buf = Buffer.concat([buf, d])
      if (!open) {
        const end = buf.indexOf('\r\n\r\n')
        if (end < 0) return
        if (!buf.subarray(0, end).toString().includes(' 101 ')) return gone(new Error('the browser refused'))
        buf = buf.subarray(end + 4)
        open = true
        done({
          ask: (method, params = {}, sessionId) => new Promise((ok, no) => { asked.set(++id, { ok, no }); send(JSON.stringify({ id, method, params, sessionId })) }),
          hear: f => { heard.push(f); return () => heard.splice(heard.indexOf(f), 1) },
          close: () => s.destroy(),
        })
      }
      for (;;) {
        if (buf.length < 2) return
        let n = buf[1] & 127, at = 2
        if (n === 126) { if (buf.length < 4) return; n = buf.readUInt16BE(2); at = 4 } else if (n === 127) { if (buf.length < 10) return; n = Number(buf.readBigUInt64BE(2)); at = 10 }
        if (buf.length < at + n) return
        const [last, kind, data] = [buf[0] & 128, buf[0] & 15, buf.subarray(at, at + n)]
        buf = buf.subarray(at + n)
        if (kind > 2) continue
        parts.push(data)
        if (!last) continue
        const m = JSON.parse(Buffer.concat(parts).toString())
        parts = []
        const a = asked.get(m.id)
        if (a) { asked.delete(m.id); m.error ? a.no(new Error(m.error.message)) : a.ok(m.result) } else for (const f of [...heard]) f(m)
      }
    })
  })
}

const short = t => String(t ?? '').trim().slice(0, 1500)
/// What the console shows for `console.error('%s failed', name)`.
function said(args) {
  const all = args.map(a => a.value !== undefined ? String(a.value) : a.description ?? a.type)
  if (typeof args[0]?.value !== 'string') return all.join(' ')
  let n = 1
  const text = all[0].replace(/%([sdifoOc])/g, (m, k) => n < all.length ? (k === 'c' ? (n++, '') : all[n++]) : m)
  return [text, ...all.slice(n)].join(' ')
}

async function visit(b, where) {
  const { targetId } = await b.ask('Target.createTarget', { url: 'about:blank' })
  const { sessionId } = await b.ask('Target.attachToTarget', { targetId, flatten: true })
  const ask = (m, p) => b.ask(m, p, sessionId)
  const out = { path: where, status: null, problems: [], links: [] }
  const tell = t => { t = short(t); if (t && !out.problems.includes(t)) out.problems.push(t) }
  let loaded = false, last = Date.now()
  const going = new Set()
  const stop = b.hear(m => {
    if (m.sessionId !== sessionId) return
    const p = m.params
    if (m.method === 'Network.requestWillBeSent') { going.add(p.requestId); last = Date.now() }
    if (m.method === 'Network.loadingFinished' || m.method === 'Network.loadingFailed') { going.delete(p.requestId); last = Date.now() }
    if (m.method === 'Network.responseReceived' && p.type === 'Document' && p.frameId === targetId) out.status = p.response.status
    if (m.method === 'Page.loadEventFired') { loaded = true; last = Date.now() }
    if (m.method === 'Runtime.exceptionThrown') tell(p.exceptionDetails.exception?.description ?? p.exceptionDetails.text)
    if (m.method === 'Runtime.consoleAPICalled' && (p.type === 'error' || p.type === 'assert')) tell(said(p.args))
    if (m.method === 'Log.entryAdded' && p.entry.level === 'error' && !p.entry.text.includes('ERR_BLOCKED_BY_CLIENT') && !COUNTERS.some(c => p.entry.text.includes(c)) && !(p.entry.url || '').endsWith('/favicon.ico') && p.entry.url !== base + where)
      tell(p.entry.source === 'network' ? `${p.entry.text} ${p.entry.url || ''}` : p.entry.text)
  })
  try {
    for (const d of ['Page', 'Runtime', 'Log', 'Network']) await ask(d + '.enable')
    await ask('Network.setBlockedURLs', { urls: COUNTERS.map(c => `*${c}*`) }).catch(() => {})
    const went = await Promise.race([ask('Page.navigate', { url: base + where }), wait(FIRST).then(() => ({ errorText: `no answer in ${FIRST / 1000} seconds` }))])
    if (went.errorText) { out.error = went.errorText; return out }
    const end = Date.now() + 30000
    while (Date.now() < end && !loaded) await wait(50)
    // What a page still loads after that can go on forever, such as a stream.
    const calm = Date.now() + 8000
    while (Date.now() < calm && (going.size || Date.now() - last < QUIET)) await wait(50)
    const got = await ask('Runtime.evaluate', { returnByValue: true, expression: '[...document.links].map(a => a.href)' }).catch(() => null)
    out.links = got?.result?.value ?? []
  } finally {
    stop()
    await b.ask('Target.closeTarget', { targetId }).catch(() => {})
  }
  return out
}

async function fetched(where) {
  const out = { path: where, status: null, problems: [], links: [] }
  try {
    const r = await fetch(base + where, { signal: AbortSignal.timeout(FIRST) })
    out.status = r.status
    const text = await r.text()
    if ((r.headers.get('content-type') || '').includes('html')) out.links = [...text.matchAll(/<a\b[^>]*?\bhref="([^"]+)"/g)].map(m => { try { return new URL(m[1].replaceAll('&amp;', '&'), r.url).href } catch { return '' } })
  } catch (e) { out.error = e.name === 'TimeoutError' ? `no answer in ${FIRST / 1000} seconds` : String(e.cause?.message ?? e.message) }
  return out
}

/// Pages of this site only, and none that do something when they are opened. One of each part of the site comes first.
function choose(links, n) {
  const here = new URL(base).origin, all = []
  for (const l of links) {
    let u
    try { u = new URL(l) } catch { continue }
    const p = u.pathname
    if (u.origin !== here || p === '/' || all.includes(p) || /^\/(api|_next|_vercel)\//.test(p) || (/\.\w{1,5}$/.test(p) && !/\.html?$/.test(p)) || /(log|sign)-?_?(out|off)|delete|remove|unsubscribe|cancel/i.test(p)) continue
    all.push(p)
  }
  const parts = new Set()
  const [first, rest] = [[], []]
  for (const p of all) { const k = p.split('/')[1]; parts.has(k) ? rest.push(p) : (parts.add(k), first.push(p)) }
  return [...first, ...rest].slice(0, n)
}

/// Profiles of runs that were stopped half way, when nothing could tidy up.
function swept() {
  const tmp = os.tmpdir()
  for (const f of fs.readdirSync(tmp).filter(f => /^uanops-pages-\w{6}$/.test(f))) {
    const at = path.join(tmp, f)
    try { if (Date.now() - fs.lstatSync(at).mtimeMs > 15 * 60e3) fs.rmSync(at, { recursive: true, force: true }) } catch {}
  }
}

async function main() {
  let found = browser(), why = null, b, child, dir, open = fetched
  if (found) {
    swept()
    dir = fs.mkdtempSync(path.join(os.tmpdir(), 'uanops-pages-'))
    try {
      child = spawn(found[1], ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${dir}`, '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-background-networking', '--disable-gpu', '--mute-audio', '--window-size=1280,900', 'about:blank'], { stdio: 'ignore' })
      let ended = false
      child.on('error', () => (ended = true)).on('exit', () => (ended = true))
      const file = path.join(dir, 'DevToolsActivePort')
      let at
      for (let i = 0; i < 200 && !ended && !((at = fs.existsSync(file) ? fs.readFileSync(file, 'utf8').split('\n') : []).length > 1 && at[1]); i++) await wait(100)
      if (!at || !at[1]) throw new Error('it did not start')
      b = await connect(`ws://127.0.0.1:${at[0]}${at[1]}`)
      open = p => visit(b, p)
    } catch (e) { why = `${found[0]}: ${e.message}`; found = null }
  }
  try {
    const pages = []
    if (paths) { for (const p of paths) pages.push(await open(p)) } else {
      pages.push(await open('/'))
      for (const p of choose(pages[0].links, most - 1)) pages.push(await open(p))
    }
    for (const p of pages) delete p.links
    console.log('PAGES:' + JSON.stringify({ browser: found && found[0], why, pages }))
  } finally {
    if (b) { await Promise.race([b.ask('Browser.close').catch(() => {}), wait(2000)]); b.close() }
    if (child) { await wait(200); child.kill('SIGKILL') }
    if (dir) try { fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }) } catch {}
  }
}
main().then(() => process.exit(0), e => { console.error(e.message); process.exit(1) })
