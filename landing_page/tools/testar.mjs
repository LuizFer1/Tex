import { open, S, browser, ms } from './navegador.mjs';
const ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, x);
await Promise.all([
  (async () => { // funcional
    const p = await open(); const calm = () => p.waitForFunction("!document.querySelector('#page').getAnimations().length"); const hero = '#hero-tex input';
    await p.click(hero); await p.fill(hero, 'metade esquerda'); await p.keyboard.press('Enter'); await ms(500); await calm();
    const r = await p.evaluate("(()=>{const r=page.getBoundingClientRect();return [r.x,r.y,r.width,r.height]})()"); ok('metade esquerda', r.join() === '0,0,720,856', r); await p.screenshot({ path: S + 'b-left.png' });
    await p.evaluate("document.activeElement.blur()"); await p.keyboard.press('Escape'); await ms(400); await calm(); ok('Esc restaura', await p.evaluate("!document.documentElement.classList.contains('snapped') && page.getBoundingClientRect().width===innerWidth"));
    await p.evaluate("document.querySelector('#glyphs').scrollIntoView({block:'center'})"); await ms(200);
    const before = await p.evaluate('scrollY'); await p.click('#glyphs [data-w="5"]'); await ms(500); await calm(); await p.screenshot({ path: S + 'b-q.png' });
    ok('verde ainda visivel no quarto', await p.evaluate("(()=>{const r=document.querySelector('.leaf').getBoundingClientRect(),q=page.getBoundingClientRect();return r.top<q.bottom&&r.bottom>q.top})()"));
    await p.click('#restore'); await ms(400); await calm(); ok('rolagem volta', Math.abs(await p.evaluate('scrollY') - before) < 60, [before, await p.evaluate('scrollY')]);
    await p.click('#glyphs [data-w="8"]'); await ms(500); await calm(); await p.screenshot({ path: S + 'b-third.png' }); await p.click('#restore'); await ms(300); await calm();
    await p.evaluate("document.querySelector('#glyphs').scrollIntoView({block:'center'})"); const y0 = await p.evaluate('scrollY'); await p.evaluate("Tex.page.window(0);Tex.page.window(5);Tex.page.window(13)"); await calm(); ok('comandos em sequencia', Math.abs(await p.evaluate('scrollY') - y0) < 60, [y0, await p.evaluate('scrollY')]); ok('bandeja aparece', await p.isVisible('#tray')); await p.click('#tray'); await ms(300); ok('abre popup', await p.isVisible('#call')); await p.keyboard.type('bloquear'); await ms(100); await p.screenshot({ path: S + 'b-call.png' }); await p.keyboard.press('Enter'); await ms(600); ok('bloqueia', await p.isVisible('#over.lock')); await p.screenshot({ path: S + 'b-lock.png' }); await p.keyboard.press('a'); await ms(100); ok('destrava', !await p.isVisible('#over'));
    await p.keyboard.press('/'); await ms(150); ok('/ abre', await p.isVisible('#call')); await p.keyboard.type('desligar'); await p.keyboard.press('Enter'); await ms(80); ok('pede 2o Enter', await p.isVisible('#call .armed') && !await p.isVisible('#over')); await p.keyboard.press('Enter'); await ms(500); ok('desliga', await p.isVisible('#over')); await p.keyboard.press('a'); await ms(100);
    await p.keyboard.press('/'); await p.keyboard.type('alternar tema'); await p.keyboard.press('Enter'); await ms(150); ok('tema escuro', await p.evaluate("document.documentElement.classList.contains('dark')")); await p.click('#theme'); 
    await p.evaluate("(()=>{const r=document.createRange();r.selectNodeContents(document.querySelector('.rules p'));getSelection().removeAllRanges();getSelection().addRange(r)})()"); await p.keyboard.press('Control+C'); await ms(150); ok('copia entra no historico', (await p.textContent('#clip .row .name')).startsWith('Cópias'), await p.textContent('#clip .row .name'));
    await p.locator('#clip .row').nth(4).click(); ok('cnpj', (await p.textContent('#clip .see')).includes('12.345'), await p.textContent('#clip .see')); await p.click('#clip [data-do=mask]'); await ms(200); ok('mascara abre limpar', (await p.textContent('#call .answer .to')).startsWith('12345678000195'), await p.textContent('#call .answer')); await p.screenshot({ path: S + 'b-mask.png' }); await p.keyboard.press('Escape'); await p.keyboard.press('Escape'); await p.keyboard.press('Escape'); await ms(100); ok('Esc fecha', !await p.isVisible('#call'));
    await p.keyboard.press('/'); await p.keyboard.type('trabalho/.pdf'); await ms(80); ok('busca em pasta', (await p.locator('#call .row').count()) === 3, await p.locator('#call .row').count()); await p.keyboard.press('Control+K'); await ms(150); await p.screenshot({ path: S + 'b-acts.png' }); await p.keyboard.press('Escape'); 
    await p.keyboard.press('Escape'); await p.keyboard.type('gerar cpf'); await ms(50); ok('chip', await p.isVisible('#call .chip')); for (const _ of 'cpf') await p.keyboard.press('Backspace'); await p.keyboard.press('Backspace'); ok('backspace devolve', await p.inputValue('#call input') === 'gerar', await p.inputValue('#call input'));
    await p.keyboard.press('Escape'); await p.keyboard.type('notas'); await p.keyboard.press('Tab'); await p.keyboard.press('Tab'); ok('tab filtra', (await p.textContent('#call [aria-pressed=true]')).startsWith('Arquivos'));
    console.log('erros', p.errs);
  })(),
  (async () => { // secoes de perto + todas as frases nas duas linguas
    const p = await open({ reducedMotion: 'reduce' }); const secs = await p.locator('section').count();
    for (let i = 0; i < secs; i++) await p.locator('section').nth(i).screenshot({ path: S + `b-s${i}.png` });
    for (const l of ['pt', 'en']) { if (l === 'en') { await p.click('#lang'); await ms(200); } console.log(l, JSON.stringify(await p.evaluate("[...document.querySelectorAll('#phrases button,#try button')].map(b=>{const a=TexEngine.ask(b.dataset.q,Tex.lang==='en');return b.dataset.q+' => '+(a.card?a.card.result:'')+' s'+(a.system||[]).filter(x=>x[1]).length+' w'+(a.window||[]).filter(x=>x[1]).length+' h'+(a.hits||[]).length})"))); }
    console.log('erros2', p.errs);
  })(),
  (async () => { const p = await open({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, reducedMotion: 'reduce', deviceScaleFactor: 1 }); await ms(300); for (let i = 0; i < 4; i++) { await p.evaluate(`scrollTo(0,${i * 800})`); await ms(60); await p.screenshot({ path: S + `b-m${i}.png` }); } console.log('mob', p.errs); })(),
]);
await browser.close();
