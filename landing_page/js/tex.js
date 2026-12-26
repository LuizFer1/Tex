/* O popup e o historico do Tex, refeitos em HTML. O que responde contas, mascaras, geradores e
   comandos e o TexEngine; a lista de arquivos abaixo e uma amostra inventada. */
self.Tex = (() => {
  const T = { lang: 'pt', page: {}, hud() {}, say: (pt, en) => T.lang === 'en' ? en : pt };
  const say = T.say;
  const esc = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
  const icon = T.icon = name => `<svg class="i" viewBox="0 0 256 256" aria-hidden="true">${TEX_ICONS[name] || ''}</svg>`;
  /** Hora como se escreve em cada idioma: 09:05 em portugues, 9:05 AM em ingles. */
  T.hour = (d = new Date(), date = {}) => d.toLocaleString(T.lang === 'en' ? 'en-US' : 'pt-BR', { ...date, hour: T.lang === 'en' ? 'numeric' : '2-digit', minute: '2-digit' });
  T.kbd = k => `<kbd>${k === '↵' ? icon('arrow-elbow-down-left') : k}</kbd>`;
  const face = 'assets/mascote/tex-icone.svg';
  const fold = s => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

  const DOCS = 'C:\\…\\ana\\Documentos', WORK = 'C:\\…\\Documentos\\Trabalho', MENU = 'C:\\…\\Menu Iniciar\\Programas';
  const app = (name, store) => ({ name, path: store ? 'Microsoft Store' : MENU, cat: 'apps', store });
  const dir = (name, path, when) => ({ name, path, when, cat: 'folders' });
  const doc = (name, path, when) => ({ name, path, when, cat: 'files' });
  const FILES = T.files = [
    app('Mozilla Firefox'), app('Visual Studio Code'), app('Calculadora', true), app('Bloco de Notas', true), app('Terminal', true), app('Paint', true), app('Relatórios do Mês'), app('Spotify', true), app('Blender'), app('Explorador de Arquivos'),
    dir('Trabalho', DOCS, '2 d'), dir('Relatórios', WORK, '12 jun'), dir('Fotos da praia', 'D:\\Fotos\\2026', '3 fev'), dir('Projetos', 'D:\\', '1 d'), dir('Tex', 'D:\\Projetos', '1 h'), dir('Notas de estudo', DOCS, '8 d'), dir('Contratos', WORK, '20 out'), dir('Downloads', 'C:\\…\\ana', '10 min'), dir('Receitas', 'D:\\Casa', '5 mai'),
    doc('relatorio-vendas-2026.xlsx', WORK, '2 h'), doc('Relatório Anual 2025.pdf', 'C:\\…\\Trabalho\\Arquivo', '1 d'), doc('relatorio_mensal.docx', DOCS, '3 d'), doc('relatorio-consolidado-por-regiao.xlsx', 'C:\\…\\Trabalho\\Relatórios', 'dez 2025'),
    doc('notas-reuniao.md', WORK, '40 min'), doc('notas-reuniao.md', 'C:\\…\\Documentos\\Pessoal', '9 d'), doc('leia-me.md', 'D:\\Projetos\\Tex', '1 d'), doc('ideias.md', 'D:\\Projetos\\Tex', '4 d'),
    doc('contrato-aluguel.pdf', 'C:\\…\\Trabalho\\Contratos', '20 out'), doc('contrato-assinado.pdf', 'C:\\…\\Trabalho\\Contratos', '22 out'), doc('orcamento-reforma.xlsx', 'D:\\Casa', '6 d'), doc('lista-de-compras.txt', 'D:\\Casa', '1 d'), doc('bolo-de-cenoura.md', 'D:\\Casa\\Receitas', '5 mai'),
    doc('praia-por-do-sol.jpg', 'D:\\Fotos\\2026\\Fotos da praia', '3 fev'), doc('praia-guarda-sol.jpg', 'D:\\Fotos\\2026\\Fotos da praia', '3 fev'), doc('foto-perfil.png', 'D:\\Fotos', '11 ago'), doc('capa-apresentacao.png', WORK, '5 d'), doc('apresentacao-final.pptx', WORK, '5 d'), doc('apresentacao-final-2.pptx', WORK, '4 d'),
    doc('backup-site.zip', 'C:\\…\\ana\\Downloads', '10 min'), doc('config.toml', 'D:\\Projetos\\Tex', '2 h'), doc('exportar-pedidos.sql', 'D:\\Projetos', '14 d'), doc('desligar-servidor.ps1', 'D:\\Projetos', '30 set'), doc('janela-de-manutencao.md', WORK, '7 d'), doc('curriculo-2026.docx', DOCS, '2 mar'), doc('boleto-dezembro.pdf', 'C:\\…\\ana\\Downloads', '6 d'), doc('passagens.pdf', 'C:\\…\\ana\\Downloads', '15 nov'),
  ];
  const MONTHS = { fev: 'Feb', mar: 'Mar', mai: 'May', jun: 'Jun', ago: 'Aug', set: 'Sep', out: 'Oct', nov: 'Nov', dez: 'Dec' };
  const when = f => T.lang === 'en' ? f.when.replace(/[a-z]{3}/, m => MONTHS[m] || m) : f.when;
  const favorites = new Set([0, 10, 20]);
  const HOME = { favorites: [0, 10], suggested: [1, 2, 3] };

  const TYPES = [[/\.pdf$/, 'file-pdf-fill', '--file'], [/\.xlsx$/, 'file-xls-fill', '--file'], [/\.(docx|pptx)$/, 'file-doc-fill', '--file'], [/\.(md|txt)$/, 'file-text-fill', '--file'], [/\.(png|jpg)$/, 'file-image-fill', '--image'], [/\.zip$/, 'file-zip-fill', '--folder'], [/\.(toml|sql|ps1)$/, 'file-code-fill', '--file']];
  const look = f => f.cat === 'apps' ? ['app-window-fill', '--app'] : f.cat === 'folders' ? ['folder-simple-fill', '--folder'] : (TYPES.find(t => t[0].test(f.name)) || [0, 'file-fill', '--file']).slice(1);
  const reads = f => f.cat === 'files' && /\.(md|txt|toml|sql|ps1)$/.test(f.name);
  const tile = ([name, color]) => `<span class="tile" style="--c:var(${color})">${icon(name)}</span>`;

  const T3 = 1 / 3, W = (pt, en, ...f) => ({ pt, en, f });
  T.windows = [W('Metade esquerda', 'Left half', 0, 0, .5, 1), W('Metade direita', 'Right half', .5, 0, .5, 1), W('Metade de cima', 'Top half', 0, 0, 1, .5), W('Metade de baixo', 'Bottom half', 0, .5, 1, .5), W('Quarto superior esquerdo', 'Top left quarter', 0, 0, .5, .5), W('Quarto superior direito', 'Top right quarter', .5, 0, .5, .5), W('Quarto inferior esquerdo', 'Bottom left quarter', 0, .5, .5, .5), W('Quarto inferior direito', 'Bottom right quarter', .5, .5, .5, .5), W('Terço esquerdo', 'Left third', 0, 0, T3, 1), W('Terço do meio', 'Center third', T3, 0, T3, 1), W('Terço direito', 'Right third', 2 * T3, 0, T3, 1), W('Dois terços à esquerda', 'Left two thirds', 0, 0, 2 * T3, 1), W('Dois terços à direita', 'Right two thirds', T3, 0, 2 * T3, 1), W('Maximizar', 'Maximize', 0, 0, 1, 1), W('Quase maximizar', 'Almost maximize', .05, .05, .9, .9), W('Centralizar', 'Center', .25, .25, .5, .5), W('Restaurar', 'Restore', .1, .1, .8, .8), W('Próximo monitor', 'Next display', .2, .15, .6, .7), W('Monitor anterior', 'Previous display', .2, .15, .6, .7)];
  const S = (pt, en, i, asks) => ({ pt, en, icon: i, asks });
  T.system = [S('Bloquear', 'Lock', 'lock-fill'), S('Suspender', 'Sleep', 'moon-stars-fill'), S('Hibernar', 'Hibernate', 'moon-fill'), S('Desligar tela', 'Turn off screen', 'monitor-fill'), S('Sair da conta', 'Sign out', 'sign-out-fill', 1), S('Reiniciar', 'Restart', 'arrow-clockwise-fill', 1), S('Desligar', 'Shut down', 'power-duotone', 1), S('Esvaziar lixeira', 'Empty recycle bin', 'trash-fill', 1), S('Abrir lixeira', 'Open recycle bin', 'trash-simple-fill'), S('Alternar tema escuro', 'Toggle dark mode', 'moon-fill')];
  const slot = f => `<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect x="${2 + f[0] * 20}" y="${4 + f[1] * 16}" width="${f[2] * 20}" height="${f[3] * 16}" fill="currentColor"/><rect x="2" y="4" width="20" height="16" rx="2.5" fill="none" stroke="currentColor" stroke-width="2"/></svg>`;
  const DAYS = { pt: ['domingo', 'segunda', 'terça', 'quarta', 'quinta', 'sexta', 'sábado'], en: ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'] };

  T.note = card => {
    const out = [];
    if (card.note) out.push(card.note);
    if (card.weekday !== undefined) out.push(DAYS[T.lang][card.weekday]);
    if (card.offset) out.push(`${card.offset > 0 ? '+' : '−'}${Math.abs(card.offset / 60).toLocaleString(T.lang === 'en' ? 'en' : 'pt-BR')} h`);
    if (card.count > 1) out.push(say(`${card.count} valores`, `${card.count} values`));
    return out.join(' · ');
  };
  T.copy = async text => {
    T.own = true;
    try { await navigator.clipboard.writeText(text); }
    catch { const t = document.createElement('textarea'); t.value = text; t.style.position = 'fixed'; t.style.opacity = 0; document.body.append(t); t.select(); try { document.execCommand('copy'); } catch { /* sem permissao */ } t.remove(); }
    T.own = false;
    T.hud(say('Copiado', 'Copied'), 'check-bold');
  };

  const WORD = /^\s*(gerar|generate|limpar|clean|formatar|maskup)\s+/i;
  const CATS = ['apps', 'files', 'folders'];
  const label = { all: ['Tudo', 'All'], apps: ['Apps', 'Apps'], files: ['Arquivos', 'Files'], folders: ['Pastas', 'Folders'] };
  /** Sem o motor, os comandos ainda respondem pelo comeco do nome. */
  const named = (list, text) => list.flatMap((c, i) => { const q = fold(text.trim()), names = [fold(c.pt), fold(c.en)]; return q && names.some(n => n.startsWith(q)) ? [[i, names.includes(q)]] : []; });
  let serial = 0;

  /** O popup de pesquisa dentro de `root`. */
  T.Popup = class {
    constructor(root, { onview = () => {}, onclose = null } = {}) {
      Object.assign(this, { root, onview, onclose, id: 'tex' + ++serial, chip: '', text: '', filter: 'all', sel: 0, chosen: 0, armed: null, acts: null });
      root.innerHTML = `<div class="tab"><img src="${face}" alt=""><span></span></div><div class="win"><div class="ask"><b aria-hidden="true">›</b><span class="chip" hidden></span><input type="text" role="combobox" aria-expanded="true" aria-controls="${this.id}l" autocomplete="off" autocapitalize="off" spellcheck="false" enterkeyhint="go"></div><div class="segs"><div class="seg"></div><span class="hint">tab</span></div><div class="list" role="listbox" id="${this.id}l"></div><div class="foot"></div></div>`;
      const q = s => root.querySelector(s);
      this.el = { tab: q('.tab span'), win: q('.win'), chip: q('.chip'), input: q('input'), seg: q('.seg'), list: q('.list'), foot: q('.foot') };
      this.el.input.addEventListener('input', () => { this.typed(this.el.input.value); });
      this.el.input.addEventListener('keydown', e => this.key(e));
      this.el.seg.addEventListener('click', e => { const b = e.target.closest('button'); if (b) { this.filter = b.dataset.f; this.sel = null; this.render(); } });
      this.el.list.addEventListener('pointermove', e => { if (e.pointerType !== 'mouse') return; const r = e.target.closest('[data-i]'); if (r && +r.dataset.i !== this.sel) this.select(+r.dataset.i, false); });
      this.el.list.addEventListener('click', e => { const r = e.target.closest('[data-i]'); if (r) { this.select(+r.dataset.i, false); this.run(e.ctrlKey ? 'folder' : 'open'); } });
      this.el.foot.addEventListener('click', e => { const b = e.target.closest('button'); if (b) b.classList.contains('main') ? this.run('open') : this.toggleActs(); });
      this.render();
    }
    get query() { return this.chip ? `${this.chip} ${this.text}` : this.text; }
    set(query) { this.chip = ''; this.filter = 'all'; this.typed(query); this.el.input.value = this.text; }
    typed(value) {
      const word = !this.chip && value.match(WORD);
      if (word) { this.chip = word[1].toLowerCase(); value = value.slice(word[0].length); this.el.input.value = value; }
      this.text = value; this.sel = null; this.chosen = 0; this.armed = null; this.acts = null;
      this.render();
    }

    /** Monta grupos de itens a partir da resposta do motor. */
    view() {
      const query = this.query, en = T.lang === 'en', groups = [];
      this.card = null; this.counts = null; this.kind = 'home';
      const file = i => ({ is: 'file', i, f: FILES[i] });
      if (!query.trim()) {
        const favs = HOME.favorites.filter(i => favorites.has(i));
        if (favs.length) groups.push({ title: say('Favoritos', 'Favorites'), icon: 'star-fill', n: favs.length, items: favs.map(file) });
        groups.push({ title: say('Sugestões', 'Suggestions'), icon: 'hand-pointing-duotone', n: HOME.suggested.length, items: HOME.suggested.map(file) });
        return groups;
      }
      const a = TexEngine.ask(query, en, this.chosen) || { kind: 'search', card: null, system: named(T.system, this.text), window: named(T.windows, this.text), hits: FILES.flatMap((f, i) => fold(f.name).includes(fold(this.text.trim())) ? [i] : []) };
      this.kind = a.kind; this.card = this.filter === 'all' ? a.card : null;
      if (a.kind !== 'search') {
        if (a.kind === 'generate' && a.card) groups.push({ items: [{ is: 'again' }] });
        if (a.suggestions.length) groups.push({ title: a.kind === 'generate' ? say('Geradores', 'Generators') : say('Máscaras', 'Masks'), icon: a.kind === 'generate' ? 'arrows-clockwise-duotone' : 'copy-duotone', items: a.suggestions.map(s => ({ is: 'suggest', gen: a.kind === 'generate', ...s })) });
        if (a.clips.length) groups.push({ title: say('Histórico', 'History'), icon: 'clipboard-text-duotone', items: a.clips.map((text, i) => ({ is: 'clip', text, i })) });
        return groups;
      }
      const parts = query.split(/[\\/]/).map(p => fold(p.trim())), folders = parts.slice(0, -1).filter(p => p && !/^[a-z]:$/.test(p));
      const hits = folders.length ? FILES.flatMap((f, i) => { const at = fold(f.path).split('\\'); return folders.every(p => at.some(s => s.includes(p))) && (!parts.at(-1) || fold(f.name).includes(parts.at(-1))) ? [i] : []; }) : a.hits;
      const by = Object.fromEntries(CATS.map(c => [c, hits.filter(i => FILES[i].cat === c)]));
      this.counts = Object.fromEntries(CATS.map(c => [c, by[c].length]));
      const titles = { apps: 'app-window-fill', files: 'file-fill', folders: 'folder-simple-fill' };
      const cat = (c, max) => { if (by[c].length) groups.push({ title: say(...label[c]), icon: titles[c], n: by[c].length, shown: Math.min(max, by[c].length), items: by[c].slice(0, max).map(file) }); };
      if (this.filter !== 'all') { cat(this.filter, 40); return groups; }
      // Como no app: um grupo com nome completo vai para o topo; os outros, depois dos apps, ou no fim quando so um erro de digitacao os achou.
      const order = a.order || ['system', 'window'], isFull = is => a[is].some(c => c[1]);
      const looks = { system: [say('Sistema', 'System'), 'power-duotone'], window: [say('Janela · esta página', 'Window · this page'), 'monitor-fill'] };
      const put = full => { for (const is of order) if (a[is].length && isFull(is) === full) groups.push({ title: looks[is][0], icon: looks[is][1], items: a[is].map(c => ({ is, i: c[0] })) }); };
      this.sure = a.sure || order.some(isFull); this.typo = a.typo;
      put(true); cat('apps', 4); if (!a.typo) put(false); cat('files', 5); cat('folders', 4); if (a.typo) put(false);
      return groups;
    }
    row(item, i) {
      const on = i === this.sel, open = `id="${this.id}-${i}" role="option" data-i="${i}" aria-selected="${on}"`, ret = `<span class="ret">${icon('arrow-elbow-down-left')}</span>`;
      const line = (t, name, path, rest = '', cls = '') => `<div class="row ${cls}" ${open}>${t}<span class="name">${esc(name)}</span><span class="path">${esc(path || '')}</span>${rest}${ret}</div>`;
      if (item.is === 'card') { const c = item.card; return `<div class="answer" ${open}><span class="from">${esc(c.expression)}</span><span class="arrow">→</span><span class="to">${esc(c.result)}<small>${esc(T.note(c))}</small></span></div>`; }
      if (item.is === 'file') { const f = item.f; return line(tile(look(f)), f.name, f.path, `${f.cat === 'apps' ? `<span class="pill">${f.store ? say('Loja', 'Store') : 'App'}</span>` : `<span class="when">${esc(when(f))}</span>`}<span class="star">${favorites.has(item.i) ? icon('star-fill') : ''}</span>`); }
      if (item.is === 'window') { const w = T.windows[item.i]; return line(`<span class="tile">${slot(w.f)}</span>`, say(w.pt, w.en), say(w.en, w.pt).toLowerCase(), `<span class="pill">${say('Janela', 'Window')}</span>`); }
      if (item.is === 'system') { const s = T.system[item.i], armed = this.armed === item.i; return line(tile([s.icon, '--app']), armed ? say(`Pressione Enter de novo para ${s.pt.toLowerCase()}`, `Press Enter again to ${s.en.toLowerCase()}`) : say(s.pt, s.en), armed ? '' : say(s.en, s.pt).toLowerCase(), `<span class="pill">${say('Sistema', 'System')}</span>`, armed ? 'armed' : ''); }
      if (item.is === 'again') return line(tile(['arrow-counter-clockwise', '--app']), say('Gerar outro', 'Generate again'));
      if (item.is === 'suggest') return line(tile([item.gen ? 'arrows-clockwise-duotone' : 'copy-duotone', '--app']), item.name, item.detail);
      return line(tile(['clipboard-text-duotone', '--app']), item.text);
    }
    /** A linha escolhida numa lista nova: o primeiro resultado, a nao ser que o comando do topo seja certo. */
    first() {
      const command = x => x.is === 'system' || x.is === 'window', top = this.items[0];
      if (!top || !command(top) || this.sure) return 0;
      const file = this.items.findIndex(x => !command(x));
      return file >= 0 ? file : this.typo && !(top.is === 'system' && T.system[top.i].asks) ? -1 : 0;
    }
    render() {
      const groups = this.view(), en = T.lang === 'en';
      this.items = [...(this.card ? [{ is: 'card', card: this.card }] : []), ...groups.flatMap(g => g.items)];
      this.sel = this.sel === null ? this.first() : Math.min(this.sel, Math.max(0, this.items.length - 1));
      const { el } = this; let i = 0, html = '';
      if (this.kind === 'home') html += `<div class="hello"><img src="assets/mascote/tex-busca.svg" alt=""><div><p><strong>${say('Digite um nome, uma conta ou um comando', 'Type a name, a sum or a command')}</strong></p><code>${say('gerar cpf · limpar · 15% de 320 · metade esquerda', 'generate cpf · clean · 15% of 320 · left half')}</code></div></div>`;
      if (this.card) html += this.row(this.items[i], i++);
      for (const g of groups) {
        if (g.title) html += `<div class="group" role="presentation">${icon(g.icon)}<span>${esc(g.title)}</span>${g.n ? `<small>${g.shown && g.shown < g.n ? say(`${g.shown} de ${g.n}`, `${g.shown} of ${g.n}`) : g.n}</small>` : ''}</div>`;
        for (const item of g.items) html += this.row(item, i++);
      }
      if (!this.items.length) html = `<div class="none"><img src="assets/mascote/tex-busca.svg" alt=""><strong>${say('Nada encontrado para', 'Nothing found for')} «${esc(this.text.slice(0, 40))}»</strong><span>${this.kind === 'search' ? say('A amostra desta página é pequena. Tente notas, contrato ou praia.', 'The sample on this page is small. Try notas, contrato or praia.') : say('Continue digitando ou apague a palavra.', 'Keep typing or erase the word.')}</span></div>`;
      el.list.innerHTML = html; el.list.scrollTop = 0;
      el.tab.textContent = say('tex — pesquisa', 'tex — search');
      el.chip.hidden = !this.chip; el.chip.innerHTML = this.chip ? icon(/^g/.test(this.chip) ? 'arrows-clockwise-duotone' : 'copy-duotone') + esc(this.chip) : '';
      el.input.placeholder = !this.chip ? say('digite para buscar', 'type to search') : /^g/.test(this.chip) ? say('gerador e quantidade', 'generator and amount') : say('texto', 'text');
      el.input.setAttribute('aria-label', say('Pesquisa do Tex', 'Tex search'));
      el.seg.innerHTML = ['all', ...CATS].map(f => `<button type="button" data-f="${f}" aria-pressed="${f === this.filter}">${label[f][en ? 1 : 0]}${this.counts && f !== 'all' ? `<small>${this.counts[f]}</small>` : ''}</button>`).join('');
      this.after();
    }
    after() {
      const { el } = this, item = this.items[this.sel];
      el.input.setAttribute('aria-activedescendant', item ? `${this.id}-${this.sel}` : '');
      const what = !item ? '' : item.is === 'file' ? { apps: 'App', files: say('Arquivo', 'File'), folders: say('Pasta', 'Folder') }[item.f.cat] : item.is === 'system' ? say('Sistema', 'System') : item.is === 'window' ? say('Janela', 'Window') : this.kind === 'generate' ? say('Gerador', 'Generator') : this.kind === 'search' ? say('Conta', 'Sum') : say('Máscara', 'Mask');
      const does = !item ? '' : { file: say('Abrir', 'Open'), card: say('Copiar', 'Copy'), window: say('Aplicar', 'Apply'), system: item.is === 'system' && this.armed === item.i ? say('Confirmar', 'Confirm') : say('Executar', 'Run'), again: say('Gerar', 'Generate'), suggest: say('Completar', 'Complete'), clip: say('Copiar', 'Copy') }[item.is];
      el.foot.innerHTML = `<img src="${face}" alt=""><span>${what}</span>${item && item.is === 'file' ? `<span class="opt">· ${say(`amostra com ${FILES.length} itens`, `sample of ${FILES.length} items`)}</span>` : ''}${item ? `<button type="button" class="main" tabindex="-1">${does} ${T.kbd('↵')}</button>` : ''}${item && item.is === 'file' ? `<i></i><button type="button" tabindex="-1" aria-expanded="${!!this.acts}">${say('Ações', 'Actions')} <kbd>Ctrl</kbd><kbd>K</kbd></button>` : ''}`;
      this.drawActs();
      this.onview({ text: this.text, kind: this.kind, card: this.card, empty: !this.items.length, armed: this.armed !== null, secret: this.kind === 'generate' && this.card && /^(senha|password)$/.test(this.card.note), input: el.input });
    }
    select(i, scroll = true) {
      if (!this.items.length) return;
      this.sel = this.sel < 0 && i < 0 ? this.items.length - 1 : (i + this.items.length) % this.items.length; this.armed = null; this.acts = null;
      const item = this.items[this.sel];
      if (item.is === 'clip' && item.i !== this.chosen) { this.chosen = item.i; const keep = this.sel; this.render(); this.sel = Math.min(keep, this.items.length - 1); }
      const armed = this.el.list.querySelector('.armed');
      if (armed) { const keep = this.sel; this.render(); this.sel = keep; }
      for (const r of this.el.list.querySelectorAll('[data-i]')) { const on = +r.dataset.i === this.sel; r.setAttribute('aria-selected', on); if (on && scroll) { const l = this.el.list; if (r.offsetTop < l.scrollTop + 30) l.scrollTop = r.offsetTop - 34; else if (r.offsetTop + r.offsetHeight > l.scrollTop + l.clientHeight - 6) l.scrollTop = r.offsetTop + r.offsetHeight - l.clientHeight + 8; } }
      this.after();
    }
    run(how, repeat = false) {
      const item = this.items[this.sel]; if (!item) return;
      if (item.is === 'card' || item.is === 'clip') { if (!this.card) return; T.copy(this.card.copy); this.close(); return; }
      if (item.is === 'suggest') { this.set(item.next); this.el.input.focus({ preventScroll: true }); return; }
      if (item.is === 'again') { TexEngine.again(); const keep = this.sel; this.render(); this.select(keep, false); return; }
      if (item.is === 'window') { this.close(); T.page.window(item.i); return; }
      if (item.is === 'system') {
        if (T.system[item.i].asks && this.armed !== item.i) { if (!repeat) { this.armed = item.i; const keep = this.sel; this.render(); this.sel = keep; } return; }
        if (repeat) return;
        this.armed = null; this.render(); this.close(); T.page.system(item.i); return;
      }
      const f = item.f;
      if (how === 'path') T.copy(f.path === 'Microsoft Store' ? f.name : `${f.path}\\${f.name}`.replace('\\\\', '\\'));
      else if (how === 'name') T.copy(f.name);
      else if (how === 'star') { favorites.has(item.i) ? favorites.delete(item.i) : favorites.add(item.i); const keep = this.sel; this.render(); this.select(keep, false); }
      else if (how === 'read' && reads(f)) T.hud(say(`No seu PC, o leitor mostraria ${f.name}`, `On your PC, the reader would show ${f.name}`));
      else if (how === 'folder') T.hud(say(`No seu PC, a pasta de ${f.name} abriria agora`, `On your PC, the folder of ${f.name} would open now`));
      else T.hud(say(`No seu PC, ${f.name} abriria agora`, `On your PC, ${f.name} would open now`));
    }
    options() {
      const item = this.items[this.sel]; if (!item || item.is !== 'file') return [];
      const f = item.f, o = [['open', say('Abrir', 'Open'), ['↵']]];
      if (!f.store) o.push(['folder', say('Mostrar na pasta', 'Show in folder'), ['Ctrl', '↵']]);
      if (reads(f)) o.push(['read', say('Ler no Tex', 'Read in Tex'), ['Shift', '↵']]);
      o.push(['path', say('Copiar caminho', 'Copy path'), ['Ctrl', 'Shift', 'C']], ['name', say('Copiar nome', 'Copy name'), []], ['star', favorites.has(item.i) ? say('Remover dos favoritos', 'Remove from favorites') : say('Favoritar', 'Add to favorites'), ['Ctrl', 'D']]);
      return o;
    }
    toggleActs() { this.acts = this.acts || !this.options().length ? null : { sel: 0 }; this.after(); this.el.input.focus({ preventScroll: true }); }
    drawActs() {
      this.root.querySelector('.acts')?.remove(); if (!this.acts) return;
      const box = document.createElement('div'); box.className = 'acts';
      box.innerHTML = `<p>${esc(this.items[this.sel].f.name)}</p>` + this.options().map((o, i) => `<button type="button" tabindex="-1" data-a="${o[0]}" aria-selected="${i === this.acts.sel}"><span>${esc(o[1])}</span>${o[2].map(T.kbd).join('')}</button>`).join('');
      box.addEventListener('click', e => { const b = e.target.closest('button'); if (b) { this.acts = null; this.after(); this.run(b.dataset.a); } });
      this.el.win.append(box);
    }
    key(e) {
      const { key } = e, ctrl = e.ctrlKey || e.metaKey, done = () => { e.preventDefault(); e.stopPropagation(); };
      if (this.acts) {
        const o = this.options();
        if (key === 'ArrowDown' || key === 'ArrowUp') { done(); this.acts.sel = (this.acts.sel + (key === 'ArrowDown' ? 1 : -1) + o.length) % o.length; this.drawActs(); return; }
        if (key === 'Enter') { done(); const how = o[this.acts.sel][0]; this.acts = null; this.after(); this.run(how); return; }
        if (key === 'Escape' || (ctrl && key.toLowerCase() === 'k')) { done(); this.acts = null; this.after(); return; }
      }
      if (key === 'ArrowDown' || key === 'ArrowUp') { done(); this.select(this.sel + (key === 'ArrowDown' ? 1 : -1)); }
      else if (key === 'Enter') { done(); this.run(ctrl ? 'folder' : e.shiftKey ? 'read' : 'open', e.repeat); }
      else if (ctrl && key.toLowerCase() === 'k') { done(); this.toggleActs(); }
      else if (ctrl && e.shiftKey && key.toLowerCase() === 'c') { done(); if (this.items[this.sel]?.is === 'file') this.run('path'); }
      else if (ctrl && key.toLowerCase() === 'd') { done(); if (this.items[this.sel]?.is === 'file') this.run('star'); }
      else if (key === 'Escape') { if (this.armed !== null) { done(); this.armed = null; const k = this.sel; this.render(); this.select(k, false); } else if (this.query.trim()) { done(); this.set(''); } else if (this.onclose) { done(); this.close(); } }
      else if (key === 'Backspace' && this.chip && this.el.input.selectionStart === 0 && this.el.input.selectionEnd === 0) { done(); const word = this.chip; this.chip = ''; this.el.input.value = word + this.text; this.text = word + this.text; this.sel = null; this.render(); this.el.input.setSelectionRange(word.length, word.length); }
      else if (key === 'Tab' && !e.shiftKey && this.query.trim() && !this.chip) { const all = ['all', ...CATS], at = all.indexOf(this.filter); if (at < 3) { done(); this.filter = all[at + 1]; this.sel = null; this.render(); } }
    }
    close() { if (this.onclose) this.onclose(); }
  };

  /** O historico dentro de `root`. Copias feitas na pagina entram por `add`. */
  T.Clip = class {
    constructor(root, open) {
      const at = (m, d = 0) => { const t = new Date(); t.setDate(t.getDate() - d); if (d) t.setHours(18, 45 - m); else t.setMinutes(t.getMinutes() - m); return t; };
      Object.assign(this, { root, open, filter: 'all', sel: 0, find: '' });
      this.all = [
        { text: 'Oi, Marina!\n\nSegue o orçamento revisado, com o que combinamos ontem:\n\n- estrutura metálica: R$ 18.400,00\n- mão de obra (12 dias): R$ 9.600,00\n- frete e montagem: R$ 1.250,00\n\nTotal: R$ 29.250,00. Validade de 15 dias.', from: 'outlook', when: at(12) },
        { image: 'assets/mascote/tex-ola.svg', name: 'tex-acenando.png', size: '600 × 764', from: 'paint', when: at(31) },
        { text: 'https://github.com/LuizFer1/Tex/releases', from: 'firefox', when: at(44), star: true },
        { text: '12.345.678/0001-95', from: 'excel', when: at(58) },
        { text: "SELECT * FROM pedidos WHERE status = 'aberto' ORDER BY criado_em DESC;", from: 'code', when: at(75) },
        { text: 'Reunião às 15h na sala 3', from: 'teams', when: at(0, 1), star: true },
        { text: 'Lista: café, pão, leite, maçã', from: 'notepad', when: at(94, 1) },
      ];
      root.innerHTML = `<div class="tab"><img src="${face}" alt="">tex — clipboard</div><div class="win"><div class="ask"><b aria-hidden="true">›</b><input type="text" autocomplete="off" spellcheck="false"><span class="rec"></span></div><div class="segs"><div class="seg"></div></div><div class="body"><div class="list" role="listbox"></div><div class="detail"></div></div><div class="foot"></div></div>`;
      const q = s => root.querySelector(s);
      this.el = { input: q('input'), rec: q('.rec'), seg: q('.seg'), list: q('.list'), detail: q('.detail'), foot: q('.foot') };
      this.el.input.addEventListener('input', () => { this.find = this.el.input.value; this.sel = 0; this.render(); });
      this.el.input.addEventListener('keydown', e => {
        const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
        if (step) { e.preventDefault(); this.sel = Math.max(0, Math.min(this.shown.length - 1, this.sel + step)); this.render(true); }
        else if (e.key === 'Enter') { e.preventDefault(); this.act('copy'); }
        else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'd') { e.preventDefault(); this.act('star'); }
        else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'm') { e.preventDefault(); this.act('mask'); }
        else if (e.key === 'Delete' && !this.find) { e.preventDefault(); this.act('delete'); }
        else if (e.key === 'Escape' && this.find) { e.preventDefault(); this.find = this.el.input.value = ''; this.render(); }
      });
      this.el.seg.addEventListener('click', e => { const b = e.target.closest('button'); if (b) { this.filter = b.dataset.f; this.sel = 0; this.render(); } });
      this.el.list.addEventListener('click', e => { const r = e.target.closest('[data-i]'); if (r) { this.sel = +r.dataset.i; this.render(true); } });
      root.addEventListener('click', e => { const b = e.target.closest('[data-do]'); if (b) this.act(b.dataset.do); });
      this.render();
    }
    get texts() { return this.all.filter(c => c.text).map(c => c.text); }
    add(text) { this.all.unshift({ text, from: say('esta página', 'this page'), when: new Date() }); this.filter = 'all'; this.find = this.el.input.value = ''; this.sel = 0; this.render(); }
    act(what) {
      const c = this.shown[this.sel]; if (!c) return;
      if (what === 'copy') c.text ? T.copy(c.text) : T.hud(say('Imagem copiada', 'Image copied'), 'check-bold');
      if (what === 'star') { c.star = !c.star; this.render(true); }
      if (what === 'delete') { this.all.splice(this.all.indexOf(c), 1); this.render(true); }
      if (what === 'mask' && c.text) {
        TexEngine.clips([c.text, ...this.texts.filter(t => t !== c.text)]);
        const clean = TexEngine.ask(`limpar ${c.text}`, false)?.card;
        this.open(clean ? say('limpar ', 'clean ') : say('formatar ', 'maskup '));
      }
    }
    render(keep) {
      const { el } = this, en = T.lang === 'en', find = fold(this.find);
      const title = c => c.name || c.text.split('\n').find(l => l.trim()) || '';
      this.shown = this.all.filter(c => (this.filter === 'all' || (this.filter === 'star' ? c.star : this.filter === 'image' ? c.image : c.text)) && (!find || fold((c.name || '') + (c.text || '')).includes(find)));
      this.sel = Math.max(0, Math.min(this.sel, this.shown.length - 1));
      el.input.placeholder = say('buscar no histórico', 'search history'); el.input.setAttribute('aria-label', el.input.placeholder);
      el.rec.textContent = say('Gravando', 'Recording');
      el.seg.innerHTML = [['all', 'Tudo', 'All'], ['star', 'Favoritos', 'Favorites'], ['text', 'Texto', 'Text'], ['image', 'Imagens', 'Images']].map(f => `<button type="button" data-f="${f[0]}" aria-pressed="${f[0] === this.filter}">${f[en ? 2 : 1]}</button>`).join('');
      let day = '', html = ''; const today = new Date().toDateString(), top = el.list.scrollTop;
      this.shown.forEach((c, i) => {
        const d = c.when.toDateString() === today ? say('Hoje', 'Today') : say('Ontem', 'Yesterday');
        if (d !== day) html += `<div class="group" role="presentation">${day = d}</div>`;
        html += `<div class="row" role="option" data-i="${i}" aria-selected="${i === this.sel}">${c.image ? `<img class="thumb" src="${c.image}" alt="">` : `<span class="tile">${icon('file-text-fill')}</span>`}<span class="name">${esc(title(c))}</span><span class="star">${c.star ? icon('star-fill') : ''}</span><span class="when">${T.hour(c.when)}</span></div>`;
      });
      el.list.innerHTML = html || `<div class="none"><strong>${say('Nada por aqui', 'Nothing here')}</strong></div>`; el.list.scrollTop = keep ? top : 0;
      const c = this.shown[this.sel];
      if (!c) { el.detail.innerHTML = ''; el.foot.innerHTML = `<img src="${face}" alt="">`; return; }
      const bytes = c.text ? new TextEncoder().encode(c.text).length : 0;
      const facts = [[say('Copiado de', 'Copied from'), c.from], [say('Quando', 'When'), T.hour(c.when, { day: 'numeric', month: 'short', year: 'numeric' })], ...(c.text ? [[say('Tamanho', 'Size'), bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KB`], [say('Caracteres', 'Characters'), `${[...c.text].length} · ${c.text.trim().split(/\s+/).length} ${say('palavras', 'words')}`]] : [[say('Dimensões', 'Dimensions'), c.size]])];
      el.detail.innerHTML = `<div class="see" tabindex="0">${c.image ? `<img src="${c.image}" alt="">` : esc(c.text)}</div><dl class="facts">${facts.map(f => `<dt>${f[0]}</dt><dd>${esc(f[1])}</dd>`).join('')}</dl><div class="does"><button type="button" class="main" data-do="copy">${say('Copiar', 'Copy')}</button>${c.text ? `<button type="button" data-do="mask">${say('Máscara', 'Mask')}</button>` : ''}<button type="button" data-do="star" class="${c.star ? 'on' : ''}" aria-pressed="${!!c.star}" aria-label="${say('Favoritar', 'Favorite')}">${icon('star-fill')}</button><button type="button" class="del" data-do="delete" aria-label="${say('Excluir', 'Delete')}">${icon('trash-fill')}</button></div>`;
      el.foot.innerHTML = `<img src="${face}" alt=""><span>${c.text ? say('Texto', 'Text') : say('Imagem', 'Image')} · ${say('salvando novas cópias', 'saving new copies')}</span><button type="button" class="main" data-do="copy" tabindex="-1">${say('Copiar', 'Copy')} ${T.kbd('↵')}</button>`;
    }
  };
  T.esc = esc;
  return T;
})();
