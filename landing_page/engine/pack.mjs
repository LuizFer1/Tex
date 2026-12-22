// Empacota o .wasm (gzip + base64) num script comum, para a pagina abrir ate em file://
import { readFileSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
const [, , input, output] = process.argv;
const wasm = readFileSync(input);
const gz = gzipSync(wasm, { level: 9 });
writeFileSync(output, `/* Gerado por engine/pack.mjs a partir das crates do Tex. */\nself.TEX_WASM="${gz.toString('base64')}";\n`);
console.log(`wasm ${wasm.length} gzip ${gz.length} js ${Math.round(gz.length * 1.34)}`);
