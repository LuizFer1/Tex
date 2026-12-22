import { browser, ROOT as R } from './navegador.mjs'; import { mkdirSync } from 'node:fs'; import { pathToFileURL } from 'node:url';
const { poses, withFloor } = await import(pathToFileURL(R + '/mascote/tex.mjs'));
withFloor(true); mkdirSync(R + '/mascote/png', { recursive: true });
const inner = s => s.replace(/^<svg[^>]*>|<\/svg>\s*$/g, '');
const out = [ // nome, largura, altura, pose, caixa visivel, fundo, lado extra
  ['app-icon', 144, 144, 'tex-icone', '-256 -256 512 512', ''], ['app-icon-256', 256, 256, 'tex-icone', '-256 -256 512 512', ''], ['app-icon-512', 512, 512, 'tex-icone', '-256 -256 512 512', ''], ['tray', 32, 32, 'tex-icone', '-256 -256 512 512', ''],
  ['mascot-welcome', 480, 756, 'tex-ola', '-300 -400 600 945', '#F9C623'], ['mascot-done', 480, 756, 'tex-pronto', '-300 -400 600 945', '#F9C623'],
  ['mascot-search', 264, 264, 'tex-busca', '-376 -306 772 772', '#F9C623'], ['mascot-clipboard', 264, 264, 'tex-copia', '-376 -306 772 772', '#F9C623'], ['mascot-banner', 264, 300, 'tex-busto', '-264 -300 528 600', '#F9C623'],
  ['mascot-sleep', 480, 756, 'tex-dorme', '-300 -400 600 945', '#F9C623'], ['mascot-private', 480, 756, 'tex-nao-olha', '-300 -400 600 945', '#F9C623'],
];
const p = await browser.newPage();
for (const [name, w, h, pose, box, bg] of out) {
  await p.setViewportSize({ width: w, height: h });
  await p.setContent(`<style>body{margin:0;background:${bg || 'transparent'}}svg{display:block}</style><svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="${box}">${inner(poses[pose]())}</svg>`);
  await p.screenshot({ path: `${R}/mascote/png/${name}.png`, omitBackground: !bg });
}
await browser.close();
