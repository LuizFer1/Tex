import { createRequire } from 'node:module';
const { chromium } = createRequire(process.env.PLAYWRIGHT_DIR || import.meta.url)('playwright-core');
// PLAYWRIGHT_DIR: uma pasta node_modules/ com o playwright-core (termine com barra); sem ela, vale o que o Node achar daqui
import { mkdirSync } from 'node:fs'; import { fileURLToPath } from 'node:url';
export const ROOT = fileURLToPath(new URL('..', import.meta.url)).replaceAll('\\', '/').replace(/\/$/, '');
export const S = ROOT + '/tools/saida/'; mkdirSync(S, { recursive: true });
export const URL_ = process.env.TEX_URL || 'file:///' + ROOT + '/index.html';
export const browser = await chromium.launch({ channel: 'chrome', headless: true });
export async function open(o = {}) {
  const { init, hash = '', url = URL_, ...rest } = o;
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: 'light', ...rest });
  if (init) await ctx.addInitScript(init);
  const p = await ctx.newPage(); p.errs = [];
  p.on('console', m => { if (['error', 'warning'].includes(m.type())) p.errs.push(m.text()); }); p.on('pageerror', e => p.errs.push('PAGE ' + e.message)); p.on('requestfailed', r => p.errs.push('FAIL ' + r.url()));
  await p.goto(url + hash); await p.waitForFunction('TexEngine.on', null, { timeout: 8000 }).catch(() => p.errs.push('engine off'));
  return p;
}
export const ms = n => new Promise(r => setTimeout(r, n));
