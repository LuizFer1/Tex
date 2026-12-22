/* O motor do Tex em WebAssembly (codigo em engine/). Sem ele, a busca na amostra continua funcionando. */
self.TexEngine = (() => {
  const enc = new TextEncoder(), dec = new TextDecoder();
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  let x = null;
  const put = text => {
    const bytes = enc.encode(text), at = x.alloc(bytes.length);
    new Uint8Array(x.memory.buffer, at, bytes.length).set(bytes);
    return [at, bytes.length];
  };
  const get = at => {
    const size = new DataView(x.memory.buffer).getUint32(at, true);
    return JSON.parse(dec.decode(new Uint8Array(x.memory.buffer, at + 4, size)));
  };
  const load = () => new Promise((ok, fail) => {
    const s = document.createElement('script');
    s.src = 'js/engine.wasm.js'; s.onload = ok; s.onerror = () => fail(new Error('engine.wasm.js'));
    document.head.append(s);
  });
  return {
    get on() { return !!x; },
    async boot(names) {
      await load();
      const gz = Uint8Array.from(atob(self.TEX_WASM), c => c.charCodeAt(0));
      self.TEX_WASM = null;
      const wasm = await new Response(new Blob([gz]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
      const one = new Uint32Array(1);
      const { instance } = await WebAssembly.instantiate(wasm, { env: { random_u32: () => crypto.getRandomValues(one)[0] } });
      x = instance.exports;
      x.set_names(...put(names.join('\n')));
    },
    ask: (query, english, chosen = 0) => x ? get(x.ask(...put(query), ...put(zone), Date.now(), english, chosen)) : null,
    clips: list => { if (x) x.set_clips(...put(list.join('\u001f'))); },
    again: () => { if (x) x.again(); },
    place: (i, w, h, cw, ch) => x ? get(x.place(i, w, h, cw, ch)) : null,
  };
})();
