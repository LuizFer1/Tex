// grava no index.html o estado inicial (sem JS) e gera a imagem de compartilhamento
import { open, browser, ms, ROOT as R } from './navegador.mjs'; import { readFileSync, writeFileSync } from 'node:fs';
let html = readFileSync(R + '/index.html', 'utf8');
let p = await open({ reducedMotion: 'reduce', viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 }); await ms(300);
await p.addStyleTag({ content: 'nav,.tools,.go,.fine,.try,#tray{display:none!important}.say{padding:0 0 60px!important}header{height:96px!important}.brand{font-size:30px!important}.brand img{width:52px!important;height:52px!important}.wrap{width:1080px!important}h1{font-size:66px!important}.say .lead{font-size:23px!important}.peek{width:340px!important}' });
await ms(150); await p.screenshot({ path: R + '/assets/og.png' });
p = await open({ reducedMotion: 'reduce' }); await ms(300);
const parts = await p.evaluate(() => {
  document.querySelectorAll('#phrases em:not(.word)').forEach(e => { if (/cpf|tóquio|dias/.test(e.parentNode.dataset.q)) e.textContent = ''; });
  const i = document.querySelector('#hero-tex input'); i.setAttribute('value', i.value);
  return Object.fromEntries(['try', 'peek', 'hero-tex', 'phrases', 'glyphs', 'clip', 'keys'].map(id => [id, document.getElementById(id).innerHTML]));
});
for (const [id, inner] of Object.entries(parts)) {
  const re = new RegExp(`(<(\\w+)[^>]*\\bid="${id}"[^>]*>)(?:<!--js-->[\\s\\S]*?<!--/js-->)?(</\\2>)`);
  if (!re.test(html)) console.log('sem alvo', id); html = html.replace(re, (_, a, t, z) => `${a}<!--js-->${inner}<!--/js-->${z}`);
}
writeFileSync(R + '/index.html', html.replace(/\r?\n/g, '\r\n')); await browser.close();
