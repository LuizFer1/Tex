/* A pagina em volta do Tex: mascote, idioma, tema, comandos que mexem na propria pagina. */
(() => {
  const $ = s => document.querySelector(s), root = document.documentElement, T = Tex, { say } = T;
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const wait = ms => new Promise(r => setTimeout(r, ms));
  const store = (k, v) => { try { if (v === undefined) return localStorage.getItem(k); localStorage.setItem(k, v); } catch { return null; } };
  for (const el of document.querySelectorAll('svg[data-i]')) el.innerHTML = TEX_ICONS[el.dataset.i];

  // ---- aviso na tela, tela cheia e tema
  let hudTimer;
  T.hud = (text, icon) => { const h = $('#hud'); h.innerHTML = (icon ? T.icon(icon) : '') + `<span>${T.esc(text)}</span>`; h.hidden = false; clearTimeout(hudTimer); hudTimer = setTimeout(() => { h.hidden = true; }, icon ? 1300 : 2800); };
  const setTheme = dark => { root.classList.toggle('dark', dark); store('tex-theme', dark ? 'dark' : 'light'); };
  const flipTheme = () => setTheme(!root.classList.contains('dark'));
  const over = $('#over'); let overBack;
  const cover = (cls, html) => {
    overBack = document.activeElement; over.className = cls; over.innerHTML = html; over.hidden = false; over.focus();
    const end = e => { if (e.type === 'keydown') e.preventDefault(); over.hidden = true; removeEventListener('keydown', end, true); over.removeEventListener('click', end); mood('open'); overBack?.focus?.({ preventScroll: true }); };
    setTimeout(() => { addEventListener('keydown', end, true); over.addEventListener('click', end); }, 350);
  };
  const pic = n => `<img src="assets/mascote/tex-${n}.svg" alt="">`;

  // ---- a pagina como janela
  const page = $('#page'), desk = $('#desk'); let snapped = null;
  const spot = () => {
    page.getAnimations().forEach(a => a.cancel()); // mede a posicao final, nao o meio da animacao
    const top = snapped ? page.getBoundingClientRect().top : 0;
    const all = [...page.querySelectorAll('.hero, section, footer')], el = all.findLast(s => s.getBoundingClientRect().top <= top + 90) || all[0], r = el.getBoundingClientRect();
    return [el, (top - r.top) / r.height];
  };
  const back = ([el, part]) => { const box = snapped ? page : root, base = snapped ? page.getBoundingClientRect().top : 0, r = el.getBoundingClientRect(); box.scrollTop += r.top - base + part * r.height; };
  const morph = from => { if (calm) return; const to = page.getBoundingClientRect(), w = innerWidth; const h = snapped ? to.height : innerHeight; page.animate([{ transform: `translate(${from.x - to.x}px, ${from.y - (snapped ? to.y : 0)}px) scale(${from.w / (snapped ? to.width : w)}, ${from.h / h})` }, { transform: 'none' }], { duration: 240, easing: 'cubic-bezier(.2,0,0,1)' }); };
  const now = () => { const r = page.getBoundingClientRect(); return snapped ? { x: r.x, y: r.y, w: r.width, h: r.height } : { x: 0, y: 0, w: innerWidth, h: innerHeight }; };
  const restore = () => {
    if (!snapped) return;
    const from = now(), at = spot(); snapped = null; root.classList.remove('snapped'); root.classList.add('leaving'); page.removeAttribute('style'); desk.setAttribute('aria-hidden', 'true');
    back(at); page.style.transformOrigin = `0 ${scrollY}px`; morph(from); setTimeout(() => { if (!snapped) page.removeAttribute('style'); root.classList.remove('leaving'); }, calm ? 0 : 260);
  };
  T.page.window = i => {
    if (i >= 17) return T.hud(say('Aqui só tem um monitor', 'There is only one display here'));
    if (i === 13 || i === 16) return snapped ? restore() : T.hud(say('A página já ocupa tudo', 'The page already fills the screen'));
    const W = innerWidth, H = innerHeight - 44, c = snapped && i === 15 ? now() : { w: W * .7 | 0, h: H * .7 | 0 }, f = T.windows[i].f;
    const [x, y, w, h] = TexEngine.place(i, W, H, c.w, c.h) || (i === 15 ? [(W - c.w) / 2, (H - c.h) / 2, c.w, c.h] : [f[0] * W, f[1] * H, f[2] * W, f[3] * H]);
    if (w < 300) return T.hud(say('Esta tela é estreita demais para isso. Tente metade de cima', 'This screen is too narrow for that. Try top half'));
    const from = now(), at = spot(); snapped = { i }; root.classList.add('snapped'); desk.removeAttribute('aria-hidden');
    page.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px`; back(at); morph(from);
    const free = [[0, 0, x, H], [x + w, 0, W - x - w, H], [0, 0, W, y], [0, y + h, W, H - y - h]].sort((a, b) => b[2] * b[3] - a[2] * a[3])[0];
    const box = $('#desk .free'); box.hidden = free[2] < 170 || free[3] < 150; box.style.cssText = `left:${free[0]}px;top:${free[1]}px;width:${free[2]}px;height:${free[3]}px`; box.style.display = box.hidden ? 'none' : '';
    $('#clock').textContent = T.hour();
  };
  $('#restore').addEventListener('click', restore);
  let size = innerWidth; addEventListener('resize', () => { if (snapped && innerWidth !== size) T.page.window(snapped.i); size = innerWidth; });
  T.page.system = i => [
    () => { mood('sleep'); cover('lock', `${pic('dorme')}<strong>${T.hour()}</strong><span>${say('Página bloqueada. Clique para voltar', 'Page locked. Click to come back')}</span>`); },
    () => cover('', `${pic('dorme')}<span>${say('A página está dormindo. Clique para acordar', 'The page is asleep. Click to wake it')}</span>`), null,
    () => setTimeout(() => cover('off', `<span class="sr">${say('Tela desligada. Clique para ligar', 'Screen off. Click to turn it on')}</span>`), 400),
    () => cover('lock', `${pic('ola')}<span>${say('Até logo. Clique para entrar de novo', 'See you. Click to sign back in')}</span>`),
    () => { cover('', `<span>${say('Reiniciando a página', 'Restarting the page')}</span>`); setTimeout(() => { scrollTo(0, 0); location.reload(); }, 900); },
    () => cover('', `<span>${say('Página desligada. Clique para ligar', 'Page off. Click to turn it on')}</span>`),
    () => T.hud(say('Lixeira da página vazia. A do seu PC continua como estava', 'Page bin emptied. The one on your PC is untouched')),
    () => T.hud(say('No seu PC, a Lixeira abriria agora', 'On your PC, the recycle bin would open now')),
    flipTheme,
  ][i]?.();

  // ---- o Tex atras da janela: olha o que voce digita e nao espia senhas
  const M = TexMascot, peek = $('#peek'); let feel = 'open', gaze = [0, .1], calmDown;
  // Camadas: corpo parado, olhos e rosto que mudam, bracos que sobem, patas na borda da janela.
  const layer = (id, cls, inner) => `<svg class="${cls}" viewBox="-300 -300 600 512">${M.defs(id)}${M.art(inner)}</svg>`;
  peek.innerHTML = layer('m', '', M.torso('m') + M.head({ id: 'm', part: 'base' })) + layer('l', 'live', M.head({ id: 'l', look: gaze, part: 'live' })) + layer('n', 'cover', M.cover('n')) + layer('o', 'front', M.rest('o'));
  const eyes = (x, y) => {
    gaze = [x, y];
    peek.querySelectorAll('.pupil').forEach((p, i) => p.setAttribute('transform', M.pupilAt(i ? 1 : -1, x, y)));
    peek.querySelectorAll('.iris').forEach((p, i) => p.setAttribute('transform', M.irisAt(i ? 1 : -1, x, y)));
  };
  const lids = shut => { peek.querySelectorAll('.lid').forEach(l => l.setAttribute('opacity', shut ? 1 : 0)); };
  function mood(kind) {
    if (kind === feel) return; feel = kind;
    const hide = kind === 'hide';
    peek.classList.toggle('hide', hide); lids(hide || kind === 'sleep');
    peek.querySelector('.face').outerHTML = M.face(hide ? 'shy' : kind, { id: 'l', look: gaze });
  }
  const lookAt = (x, y) => { const r = peek.getBoundingClientRect(), cx = r.left + r.width / 2, cy = r.top + r.height * .45, clamp = n => Math.max(-1, Math.min(1, n)); eyes(clamp((x - cx) / (r.width * .8)), clamp((y - cy) / (r.width * .6))); };
  let typedAt = 0;
  const watch = v => {
    clearTimeout(calmDown); typedAt = Date.now();
    if (v.input && v.kind !== 'home') { const r = v.input.getBoundingClientRect(); lookAt(r.left + Math.min(v.text.length * 14.4, r.width), r.top + r.height / 2); } else eyes(0, .15);
    mood(v.secret ? 'hide' : v.armed ? 'wow' : v.empty ? 'think' : v.card ? 'happy' : v.kind === 'home' ? 'open' : 'smile');
    if (v.card && !v.secret) calmDown = setTimeout(() => mood('open'), 2600);
  };
  if (!calm) {
    addEventListener('pointermove', e => { if (e.pointerType === 'mouse' && Date.now() - typedAt > 1500 && feel !== 'hide' && peek.getBoundingClientRect().bottom > 0) lookAt(e.clientX, e.clientY); }, { passive: true });
    const blink = async () => { if (!document.hidden && feel !== 'hide' && feel !== 'sleep') { lids(true); await wait(120); if (feel !== 'hide' && feel !== 'sleep') lids(false); } setTimeout(blink, 3500 + Math.random() * 4000); };
    setTimeout(blink, 3000);
  }

  // ---- os dois popups e o historico
  const hero = new T.Popup($('#hero-tex'), { onview: watch });
  const call = $('#call'), tray = $('#tray'); let opener;
  const shut = () => { call.hidden = true; opener?.focus?.({ preventScroll: true }); };
  const float = new T.Popup($('#call-tex'), { onclose: shut });
  const open = (query = '', type = true) => {
    stop(); if (call.hidden) opener = document.activeElement; call.hidden = false; float.set(''); float.el.input.focus({ preventScroll: true });
    if (!query) return;
    type && !calm && !/ $/.test(query) ? write(float, query, 16) : float.set(query);
  };
  call.addEventListener('pointerdown', e => { if (e.target === call) shut(); });
  call.addEventListener('keydown', e => { if (e.key === 'Tab' && !e.defaultPrevented) { e.preventDefault(); float.el.input.focus(); } if (e.key === 'Escape') shut(); });
  tray.addEventListener('click', () => open());
  new IntersectionObserver(([e]) => { tray.hidden = e.isIntersecting || (!snapped && e.boundingClientRect.top > 0); }, { threshold: .15 }).observe($('#hero-tex'));
  const clip = new T.Clip($('#clip'), q => open(q, false));
  document.addEventListener('copy', () => { if (T.own) return; const text = (document.activeElement?.matches?.('input') ? document.activeElement.value.slice(document.activeElement.selectionStart, document.activeElement.selectionEnd) : String(getSelection())).trim(); if (text) { clip.add(text); T.hud(say('O Tex desta página guardou a cópia', 'The Tex on this page kept your copy'), 'clipboard-text-duotone'); } });
  addEventListener('keydown', e => {
    const typing = e.target.matches?.('input');
    if ((e.altKey && e.code === 'Space') || (e.key === '/' && !typing && !e.ctrlKey)) { e.preventDefault(); call.hidden ? open() : shut(); }
    else if (e.altKey && e.key.toLowerCase() === 'v') { e.preventDefault(); $('#clip').scrollIntoView({ block: 'center', behavior: calm ? 'auto' : 'smooth' }); clip.el.input.focus({ preventScroll: true }); }
    else if (e.key === 'Escape' && snapped && call.hidden && over.hidden && !typing) restore();
  });

  // ---- a demonstracao do topo: roda uma vez e para no primeiro toque
  let run = 0;
  const stop = () => { run++; };
  async function write(popup, text, pace = 55) {
    const me = ++run; popup.set('');
    for (let i = 1; i <= text.length; i++) { popup.set(text.slice(0, i)); await wait(pace + (pace > 20 ? Math.random() * 50 : 0)); if (me !== run) return false; }
    return true;
  }
  const show = async () => {
    for (const [pt, en, rest] of [['15% de 320', '15% of 320', 2000], ['gerar senha', 'generate password', 2800], ['relat', 'relat', 0]]) {
      if (!await write(hero, say(pt, en), 60)) return;
      const me = run; await wait(rest); if (me !== run) return;
    }
  };
  $('#hero-tex').addEventListener('pointerdown', stop); hero.el.input.addEventListener('focus', stop); hero.el.input.addEventListener('beforeinput', stop);

  // ---- listas que mudam com o idioma
  const HALF = innerWidth < 620 ? ['metade de cima', 'top half'] : ['metade esquerda', 'left half']; // meia largura nao cabe num celular
  const TRY = [['15% de 320', '15% of 320'], ['gerar senha', 'generate password'], HALF];
  const PHRASES = [
    [['Contas, datas e fusos', 'Sums, dates and time zones'], [['15% de 320', '15% of 320'], ['10 ft em m', '10 ft in m'], ['17:30 - 9:00', '17:30 - 9:00'], ['dias até 31 mar', 'days until 31 mar'], ['dias úteis até 31 mar', 'workdays until 31 mar'], ['hora em tóquio', 'time in tokyo']]],
    [['Dados de teste e máscaras', 'Test data and masks'], [['gerar cpf', 'generate cpf'], ['gerar senha', 'generate password', 'com 16 caracteres', '16 characters long'], ['limpar 12.345.678/0001-95', 'clean 12.345.678/0001-95'], ['formatar cep 01310100', 'maskup cep 01310100']]],
    [['Windows e janelas', 'Windows and layouts'], [[...HALF, 'encaixa a janela', 'snaps the window'], ['alternar tema escuro', 'toggle dark mode', 'troca na hora', 'switches at once'], ['bloquear', 'lock', 'tranca a tela', 'locks the screen'], ['desligar', 'shut down', 'pede um segundo Enter', 'asks for a second Enter']]],
    [['Arquivos e apps', 'Files and apps'], [['relat', 'relat', 'em todos os discos', 'on every drive'], ['trabalho/.pdf', 'trabalho/.pdf', 'só naquela pasta', 'only in that folder']]],
  ];
  const KEYS = [[['Alt', 'Espaço'], ['Alt', 'Space'], 'Abre a pesquisa', 'Opens search'], [['Alt', 'V'], 0, 'Abre o histórico de cópias', 'Opens the clipboard history'], [['↵'], 0, 'Abre, copia ou aplica', 'Opens, copies or applies'], [['Ctrl', '↵'], 0, 'Mostra o arquivo na pasta', 'Shows the file in its folder'], [['Shift', '↵'], 0, 'Lê texto e Markdown no próprio Tex', 'Reads text and Markdown inside Tex'], [['Ctrl', 'K'], 0, 'Lista tudo o que dá para fazer com o item', 'Lists everything you can do with the item'], [['Tab'], 0, 'Troca entre apps, arquivos e pastas', 'Switches between apps, files and folders'], [['Esc'], 0, 'Guarda o Tex', 'Puts Tex away']];
  const answers = () => document.querySelectorAll('#phrases button').forEach(b => { const card = b.dataset.fixed ? null : TexEngine.ask(b.dataset.q, T.lang === 'en')?.card; if (card) b.querySelector('em').textContent = card.result; });
  const paint = () => {
    const en = T.lang === 'en', k = en ? 1 : 0;
    $('#try').innerHTML = `<span>${say('O Tex desta página funciona. Experimente:', 'The Tex on this page works. Try it:')}</span>` + TRY.map(t => `<button type="button" data-q="${T.esc(t[k])}">${T.esc(t[k])}</button>`).join('');
    $('#phrases').innerHTML = PHRASES.map(([title, list]) => `<h3>${title[k]}</h3>` + list.map(p => `<button type="button" data-q="${T.esc(p[k])}"${p[2] ? ' data-fixed="1"' : ''}><b aria-hidden="true">›</b><code>${T.esc(p[k])}</code><em class="${p[2] ? 'word' : ''}">${p[2] ? p[2 + k] : ''}</em></button>`).join('')).join('');
    $('#glyphs').innerHTML = T.windows.slice(0, 15).map((w, i) => `<button type="button" data-w="${i}"><span class="glyph" style="--x:${w.f[0] * 100}%;--y:${w.f[1] * 100}%;--w:${w.f[2] * 100}%;--h:${w.f[3] * 100}%"></span>${say(w.pt, w.en)}</button>`).join('');
    $('#keys').innerHTML = KEYS.map(r => `<li><span>${(en && r[1] || r[0]).map(T.kbd).join('')}</span>${say(r[2], r[3])}</li>`).join('');
    answers();
  };
  $('#try').addEventListener('click', async e => { const b = e.target.closest('button'); if (!b) return; hero.el.input.focus({ preventScroll: matchMedia('(min-width: 1020px)').matches }); calm ? hero.set(b.dataset.q) : await write(hero, b.dataset.q, 26); });
  $('#phrases').addEventListener('click', e => { const b = e.target.closest('button'); if (b) open(b.dataset.q); });
  $('#glyphs').addEventListener('click', e => { const b = e.target.closest('button'); if (b) T.page.window(+b.dataset.w); });

  const setLang = lang => {
    T.lang = lang; root.lang = lang === 'en' ? 'en' : 'pt-BR'; store('tex-lang', lang);
    for (const el of document.querySelectorAll('[data-en]')) { el.dataset.pt ??= el.innerHTML; el.innerHTML = lang === 'en' ? el.dataset.en : el.dataset.pt; }
    for (const [data, attr] of [['enLabel', 'aria-label'], ['enAlt', 'alt']]) for (const el of document.querySelectorAll(`[data-${data === 'enLabel' ? 'en-label' : 'en-alt'}]`)) { el.dataset[data + 'Pt'] ??= el.getAttribute(attr); el.setAttribute(attr, lang === 'en' ? el.dataset[data] : el.dataset[data + 'Pt']); }
    document.title = say('Tex: seu computador, ao alcance', 'Tex: your desktop, within reach');
    $('#lang').textContent = say('EN', 'PT'); $('#lang').setAttribute('aria-label', say('Switch to English', 'Mudar para português'));
    paint(); hero.render(); float.render(); clip.render(true);
  };
  $('#lang').addEventListener('click', () => { stop(); hero.set(''); setLang(T.lang === 'en' ? 'pt' : 'en'); });
  $('#theme').addEventListener('click', flipTheme);
  setLang(store('tex-lang') === 'en' ? 'en' : 'pt');

  TexEngine.boot(T.files.map(f => f.name)).then(() => { TexEngine.clips(clip.texts); answers(); setInterval(answers, 20000); if (run) { hero.render(); return; } calm ? hero.set('relat') : wait(500).then(() => { if (!run) show(); }); }).catch(e => { console.warn('Tex: motor indisponivel,', e.message); $('#try').hidden = true; if (!run) hero.set('relat'); });
})();
