// node mascote/render.mjs  ->  assets/mascote/*.svg, js/mascot.js e js/icons.js
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { poses, withFloor } from './tex.mjs';
const root = new URL('../', import.meta.url);
mkdirSync(new URL('assets/mascote/', root), { recursive: true }); mkdirSync(new URL('js/', root), { recursive: true });
withFloor(false);
// O busto so vira PNG para o app (tools/png.mjs); a pagina nao usa, entao nao vai para assets/.
for (const [name, make] of Object.entries(poses)) if (name !== 'tex-busto') writeFileSync(new URL(`assets/mascote/${name}.svg`, root), make());
const source = readFileSync(new URL('tex.mjs', import.meta.url), 'utf8').replace(/^export /gm, '');
writeFileSync(new URL('js/mascot.js', root), `/* Gerado de mascote/tex.mjs por mascote/render.mjs. */\nself.TexMascot = (() => {\n${source}\nreturn { defs, art, head, face, torso, cover, rest, pupilAt, irisAt };\n})();\n`);
const icons = new URL('../crates/tex-app/ui/icons/', root);
if (existsSync(icons)) {
  const names = ['app-window-fill', 'file-fill', 'file-pdf-fill', 'file-xls-fill', 'file-doc-fill', 'file-text-fill', 'file-image-fill', 'file-zip-fill', 'file-code-fill', 'folder-simple-fill', 'star-fill', 'copy-duotone', 'lock-fill', 'power-duotone', 'moon-stars-fill', 'moon-fill', 'arrow-counter-clockwise', 'arrows-clockwise-duotone', 'trash-fill', 'trash-simple-fill', 'check-bold', 'arrow-elbow-down-left', 'sign-out-fill', 'arrow-clockwise-fill', 'monitor-fill', 'clipboard-text-duotone', 'hand-pointing-duotone'];
  const map = Object.fromEntries(names.map(n => [n, readFileSync(new URL(n + '.svg', icons), 'utf8').replace(/^[\s\S]*?<svg[^>]*>|<\/svg>\s*$/g, '')]));
  writeFileSync(new URL('js/icons.js', root), `/* Phosphor Icons (MIT), os mesmos do app. */\nself.TEX_ICONS = ${JSON.stringify(map, null, 1)};\n`);
}
console.log(Object.keys(poses).join(' '));
