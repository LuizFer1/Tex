/* Gerado de mascote/tex.mjs por mascote/render.mjs. */
self.TexMascot = (() => {
// O Tex em vetor. A geometria segue a arte original do app (capuz em sino, tres espinhos, franja
// repicada); o volume vem de um filtro de luz so, igual em todas as pecas.
// Unidades da arte: 4 por pixel do original de 480x756, com x=0 no meio do personagem.
const C = {
  green: '#3DBD3A', greenDark: '#1B8130', spike: '#1F8A31', deep: '#0C3B19',
  belly: '#FFF3CC', stripe: '#F1DC98', claw: '#FFF6DF',
  skin: '#FFD0A6', skinDark: '#F3A06D', hair: '#54301F', hairDark: '#3A1D12', brown: '#33160C',
  mouth: '#7E1823', tongue: '#E4505A', cheek: '#FF8E74', yellow: '#FDD52F', yellowShade: '#E9B414',
};

/** Luz de cima e da esquerda: clareia uma borda e escurece a outra, por dentro da forma. */
const puff = (id, d, blur, lit, litOn, dark, darkOn) => `<filter id="${id}" x="-20%" y="-20%" width="140%" height="140%" color-interpolation-filters="sRGB">
<feOffset in="SourceAlpha" dx="${-d}" dy="${-d * 1.15}" result="a"/><feGaussianBlur in="a" stdDeviation="${blur}" result="a"/><feFlood flood-color="${dark}" flood-opacity="${darkOn}"/><feComposite in2="a" operator="out" result="s"/>
<feOffset in="SourceAlpha" dx="${d * .8}" dy="${d}" result="b"/><feGaussianBlur in="b" stdDeviation="${blur * .8}" result="b"/><feFlood flood-color="${lit}" flood-opacity="${litOn}"/><feComposite in2="b" operator="out" result="l"/>
<feMerge result="m"><feMergeNode in="SourceGraphic"/><feMergeNode in="s"/><feMergeNode in="l"/></feMerge><feComposite in="m" in2="SourceAlpha" operator="in"/></filter>`;
const blur = (id, n) => `<filter id="${id}" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="${n}"/></filter>`;
const radial = (id, cx, cy, r, ...stops) => `<radialGradient id="${id}" gradientUnits="userSpaceOnUse" cx="${cx}" cy="${cy}" r="${r}">${stops.map(([o, c, a = 1]) => `<stop offset="${o}" stop-color="${c}" stop-opacity="${a}"/>`).join('')}</radialGradient>`;
const linear = (id, x1, y1, x2, y2, ...stops) => `<linearGradient id="${id}" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}">${stops.map(([o, c]) => `<stop offset="${o}" stop-color="${c}"/>`).join('')}</linearGradient>`;

const HOOD = 'M0 240 C455 240 823 607 823 1060 C823 1190 776 1290 762 1420 C748 1590 690 1710 575 1762 C430 1834 200 1862 0 1862 C-200 1862 -430 1834 -575 1762 C-690 1710 -748 1590 -762 1420 C-776 1290 -823 1190 -823 1060 C-823 607 -455 240 0 240Z';
const BODY = 'M-548 1700 C-580 1940 -655 2150 -655 2370 C-655 2670 -430 2808 0 2808 C430 2808 655 2670 655 2370 C655 2150 580 1940 548 1700Z';
const BELLY = 'M-250 1780 C-360 1920 -440 2110 -437 2310 C-433 2560 -230 2716 0 2716 C230 2716 433 2560 437 2310 C440 2110 360 1920 250 1780Z';

/** Tudo o que as pecas referenciam. Um por SVG. */
const defs = (id = 't') => `<defs>
${puff(id + 'big', 62, 58, '#A5F58F', .55, '#0B6A2A', .62)}${puff(id + 'mid', 30, 26, '#A5F58F', .55, '#0B6A2A', .6)}${puff(id + 'low', 20, 17, '#5CCB5B', .6, '#08451C', .6)}
${puff(id + 'cream', 13, 11, '#FFFFFF', .9, '#D9AE55', .75)}${puff(id + 'belly', 46, 46, '#FFFFFF', .7, '#DDB55C', .6)}${puff(id + 'face', 44, 44, '#FFF0DC', .6, '#E2814E', .55)}${puff(id + 'white', 22, 20, '#FFFFFF', 0, '#9DB6A6', .7)}${puff(id + 'hair', 26, 24, '#9A6245', .5, '#210D06', .5)}${puff(id + 'thing', 12, 9, '#FFFFFF', .5, '#1A1030', .32)}
${blur(id + 'b10', 10)}${blur(id + 'b26', 26)}${blur(id + 'b46', 46)}
${radial(id + 'g', -190, 700, 1500, [0, '#4FCB47'], [.45, '#3DBD3A'], [1, '#2AA236'])}${radial(id + 'gb', -150, 2150, 900, [0, '#45C540'], [.6, '#3AB938'], [1, '#2AA236'])}
${radial(id + 'arm', 560, 1700, 900, [0, '#43C33E'], [1, '#36B337'])}${linear(id + 's', 0, 0, .4, 1, [0, '#2FA23F'], [1, '#17742A'])}${radial(id + 'p', 0, 96, 190, [0, '#2F8A58'], [.42, '#165237'], [.8, '#0A2A18'], [1, '#07210F'])}${radial(id + 'k', 0, 60, 110, [0, '#7A4427'], [.5, '#43200F'], [1, '#2A1008'])}
${radial(id + 'c', 0, 0, 1, [0, C.cheek, .85], [.55, C.cheek, .6], [1, C.cheek, 0])}
<clipPath id="${id}hood"><path d="${HOOD}"/></clipPath><clipPath id="${id}hole"><ellipse cx="0" cy="1281" rx="578" ry="486"/></clipPath><clipPath id="${id}body"><path d="${BODY}"/></clipPath><clipPath id="${id}all"><path d="${BODY}"/><path d="${HOOD}"/></clipPath><clipPath id="${id}tum"><path d="${BELLY}"/></clipPath><clipPath id="${id}eye"><ellipse rx="208" ry="192"/></clipPath><clipPath id="${id}kid"><ellipse rx="84" ry="88"/></clipPath>
</defs>`;

const claw = (id, x, y, deg = 0, s = 1) => `<path transform="translate(${x} ${y}) rotate(${deg}) scale(${s})" d="M0 -58 C36 -58 50 -30 50 -2 C50 32 24 60 0 60 C-24 60 -50 32 -50 -2 C-50 -30 -36 -58 0 -58Z"/>`;
const claws = (id, list) => `<g opacity=".45" filter="url(#${id}b10)" transform="translate(6 14)" fill="#0A5A22">${list.map(c => claw(id, ...c)).join('')}</g><g filter="url(#${id}cream)" fill="${C.claw}">${list.map(c => claw(id, ...c)).join('')}</g>`;
const tooth = (a, b, tip) => `<path d="M${a} Q${(a[0] + b[0]) / 2 + (a[2] || 0)} ${(a[1] + b[1]) / 2 + (b[2] || 0)} ${b[0]} ${b[1]} L${tip} Z"/>`.replace(/M([-\d.]+),([-\d.]+)[^Q]*Q/, 'M$1 $2 Q');

const fur = `M-437 -54 C-400 -132 -300 -192 -166 -258 C-176 -228 -198 -196 -222 -170 C-110 -172 40 -204 120 -292 C104 -238 78 -200 44 -168 C152 -176 250 -246 276 -322 C290 -232 340 -140 437 -64`;
const HAIR = `M-420 116 C-428 62 -432 0 -430 -54 ${fur.slice(fur.indexOf('C'))} C428 0 426 62 420 116 C462 88 500 52 510 22 C552 -60 566 -160 566 -300 V-720 H-590 V-200 C-582 -120 -566 -80 -546 -45 C-538 -8 -526 10 -515 18 C-482 72 -452 98 -420 116Z`;

const FACES = {
  open: { eyes: 'open', mouth: 'open', brow: 0 }, smile: { eyes: 'open', mouth: 'smile', brow: 6 }, shy: { eyes: 'arc', mouth: 'smile', brow: 84 }, happy: { eyes: 'arc', mouth: 'big', brow: -12 },
  wow: { eyes: 'open', mouth: 'o', brow: -34 }, think: { eyes: 'open', mouth: 'side', brow: 2, uneven: 26 }, sleep: { eyes: 'closed', mouth: 'nap', brow: 20 },
};
const MOUTHS = {
  open: `<path d="M-118 172 Q8 192 134 172 Q152 170 150 192 C142 270 84 326 8 326 C-68 326 -126 270 -134 192 Q-136 170 -118 172Z" fill="${C.mouth}"/><path d="M-78 304 C-62 246 78 246 94 304 C66 320 38 326 8 326 C-22 326 -50 320 -78 304Z" fill="${C.tongue}"/><path d="M-84 178 Q8 192 100 178 C92 210 58 224 8 224 C-42 224 -76 210 -84 178Z" fill="#fff"/>`,
  big: `<path d="M-136 158 Q8 182 152 158 Q172 156 170 180 C160 282 96 344 8 344 C-80 344 -144 282 -154 180 Q-156 156 -136 158Z" fill="${C.mouth}"/><path d="M-92 318 C-74 246 90 246 108 318 C78 338 44 344 8 344 C-28 344 -62 338 -92 318Z" fill="${C.tongue}"/><path d="M-100 166 Q8 184 116 166 C108 206 66 222 8 222 C-50 222 -92 206 -100 166Z" fill="#fff"/>`,
  smile: `<path d="M-84 196 Q8 276 100 196" fill="none" stroke="${C.mouth}" stroke-width="26" stroke-linecap="round"/>`,
  side: `<path d="M-46 226 Q24 250 78 200" fill="none" stroke="${C.mouth}" stroke-width="26" stroke-linecap="round"/>`,
  o: `<ellipse cx="8" cy="238" rx="56" ry="68" fill="${C.mouth}"/><path d="M-32 276 C-20 246 36 246 48 276 C36 298 24 306 8 306 C-8 306 -20 298 -32 276Z" fill="${C.tongue}"/>`,
  nap: `<ellipse cx="8" cy="230" rx="34" ry="26" fill="${C.mouth}"/>`,
};
/** Olhos, sobrancelhas, nariz, bochechas e boca do menino, no espaco do rosto. */
function face(mood = 'open', { id = 't', look = [0, 0] } = {}) {
  const f = FACES[mood], [dx, dy] = look;
  const eye = s => {
    const at = `translate(${s * 221} 40)`;
    if (f.eyes === 'arc') return `<path transform="${at}" d="M-74 34 Q0 -74 74 34" fill="none" stroke="${C.brown}" stroke-width="30" stroke-linecap="round"/>`;
    if (f.eyes === 'closed') return `<g transform="${at}" fill="none" stroke="${C.brown}" stroke-linecap="round"><path d="M-72 8 Q0 78 72 8" stroke-width="26"/><path d="M${s * 60} 30 l${s * 26} 22" stroke-width="16"/></g>`;
    return `<g transform="${at}"><ellipse rx="84" ry="88" fill="#fff"/><g clip-path="url(#${id}kid)"><g class="iris" transform="${irisAt(s, dx, dy)}"><ellipse rx="66" ry="84" fill="url(#${id}k)"/><circle cx="${8}" cy="-32" r="24" fill="#fff"/><circle cx="-20" cy="34" r="11" fill="#fff" opacity=".75"/></g></g><path d="M${s * 86} 14 C${s * 88} -56 ${s * 50} -92 0 -92 C${s * -36} -92 ${s * -60} -76 ${s * -72} -50" fill="none" stroke="${C.brown}" stroke-width="17" stroke-linecap="round"/></g>`;
  };
  const brow = s => { const y = f.brow - (s > 0 ? f.uneven || 0 : 0); return `<path d="M${s * 176} ${-142 + y} Q${s * 236} ${-196 + y} ${s * 312} ${-112 + y}" fill="none" stroke="${C.hairDark}" stroke-width="27" stroke-linecap="round"/>`; };
  return `<g class="face">${[-1, 1].map(s => `<g transform="translate(${s * 292} 182) scale(98 74)"><circle r="1" fill="url(#${id}c)"/></g>`).join('')}${brow(-1)}${brow(1)}${eye(-1)}${eye(1)}<path d="M-20 116 Q10 84 40 116" fill="none" stroke="#EB8E58" stroke-width="17" stroke-linecap="round"/>${MOUTHS[f.mouth]}</g>`;
}

const KID = 'translate(-10 1300) rotate(-4)';
const kid = (id, mood, look, part) => `<g transform="${KID}">
<g filter="url(#${id}cream)" fill="#FFC092"><ellipse cx="-468" cy="122" rx="72" ry="104"/><ellipse cx="466" cy="118" rx="72" ry="104"/></g><g fill="none" stroke="#E58C57" stroke-width="16" stroke-linecap="round"><path d="M-486 74 C-520 104 -512 160 -478 176"/><path d="M484 70 C518 100 510 156 476 172"/></g>
<path d="M-440 -60 C-440 60 -430 130 -420 205 C-405 330 -220 414 0 414 C220 414 405 330 420 205 C430 130 440 60 440 -60 V-420 H-440Z" fill="${C.skin}" filter="url(#${id}face)"/>
<path d="${fur} V-420 H-437Z" transform="translate(6 24)" fill="#E98A55" opacity=".6" filter="url(#${id}b10)"/>
${part === 'base' ? '' : face(mood, { id, look })}
<path d="${HAIR}" fill="${C.hair}" filter="url(#${id}hair)"/>
<g fill="none" stroke="#8A563C" stroke-width="13" stroke-linecap="round" opacity=".55"><path d="M-330 -210 C-250 -262 -150 -300 -60 -330"/><path d="M-60 -222 C10 -250 70 -290 110 -340"/><path d="M150 -226 C200 -256 236 -296 256 -344"/><path d="M340 -200 C370 -160 400 -130 440 -100"/></g></g>`;

const SPIKES = `<path d="M-196 330 C-150 190 -90 62 -46 8 Q-14 -24 18 8 C66 64 116 176 160 330Z"/><path d="M-560 560 C-612 440 -640 300 -636 232 Q-630 186 -584 198 C-500 218 -400 280 -310 350Z"/><path d="M560 560 C600 440 604 300 592 218 Q586 172 542 184 C470 206 380 260 280 340Z"/>`;
function hoodEye(id, s, [dx, dy], shut, part) {
  const white = `<ellipse rx="214" ry="198" transform="translate(10 26) rotate(${s * 40})" fill="#0B5A22" opacity=".5" filter="url(#${id}b26)"/><g transform="rotate(${s * 40})"><ellipse rx="208" ry="192" fill="#fff" filter="url(#${id}white)"/></g>`;
  const pupil = `<g transform="rotate(${s * 40})" clip-path="url(#${id}eye)"><g transform="rotate(${s * -40})"><g class="pupil" transform="${pupilAt(s, dx, dy)}"><circle r="118" fill="url(#${id}p)"/><circle cx="37" cy="-49" r="41" fill="#fff"/><circle cx="-40" cy="38" r="17" fill="#fff" opacity=".7"/></g></g></g>
<g class="lid" opacity="${shut ? 1 : 0}"><ellipse transform="rotate(${s * 40})" rx="212" ry="196" fill="#37B338" filter="url(#${id}mid)"/><path d="M-128 16 Q0 128 128 16" fill="none" stroke="#0E4A20" stroke-width="32" stroke-linecap="round"/></g>`;
  return `<g transform="translate(${s * 401} 640)">${part === 'live' ? '' : white}${part === 'base' ? '' : pupil}</g>`;
}
/** Para onde vao a pupila do capuz (s = lado) e a iris do menino quando ele olha para (dx, dy). */
const pupilAt = (s, dx, dy) => `translate(${(s * -29 + dx * 62).toFixed(1)} ${(17 + dy * 52).toFixed(1)})`;
const irisAt = (s, dx, dy) => `translate(${(s * -15 + dx * 20).toFixed(1)} ${(2 + dy * 18).toFixed(1)})`;

/** A cabeca. `mood` muda o menino; `shut` fecha os olhos do capuz. `part`: 'base' e a parte parada, 'live' so olhos e rosto. */
function head({ id = 't', look = [0, 0], shut = false, mood = 'open', tilt = 0, extra = '', part = '' } = {}) {
  const eyes = hoodEye(id, -1, look, shut, part) + hoodEye(id, 1, look, shut, part);
  if (part === 'live') return `<g transform="rotate(${tilt} 0 1700)">${eyes}<g transform="${KID}">${face(mood, { id, look })}</g></g>`;
  return `<g class="head" transform="rotate(${tilt} 0 1700)">
<g fill="url(#${id}s)" filter="url(#${id}mid)">${SPIKES}</g>
<path d="${HOOD}" fill="url(#${id}g)" filter="url(#${id}big)"/>
<g clip-path="url(#${id}hood)"><path d="M-330 330 Q0 236 330 330 Q0 292 -330 330Z" transform="translate(-40 40)" fill="#D8FFC8" opacity=".55" filter="url(#${id}b26)"/></g>
<g fill="#0F4A20"><ellipse cx="-94" cy="417" rx="31" ry="38" transform="rotate(38 -94 417)"/><ellipse cx="94" cy="417" rx="31" ry="38" transform="rotate(-38 94 417)"/></g>
<ellipse cx="0" cy="1287" rx="612" ry="520" fill="#1D8A31" opacity=".5" filter="url(#${id}b26)"/><ellipse cx="0" cy="1284" rx="604" ry="512" fill="#45C440" filter="url(#${id}low)"/>
<ellipse cx="0" cy="1281" rx="578" ry="486" fill="${C.deep}"/>
${eyes}
<g clip-path="url(#${id}hole)">${kid(id, mood, look, part)}${extra}<ellipse cx="0" cy="1330" rx="640" ry="570" fill="none" stroke="#06230E" stroke-width="110" opacity=".5" filter="url(#${id}b26)"/></g>
<g fill="#fff" stroke="#fff" stroke-width="16" stroke-linejoin="round" filter="url(#${id}white)">${TEETH}</g></g>`;
}
const TEETH = '<path d="M-74 802 Q4 792 82 802 L18 902 Q4 920 -10 902Z"/><path d="M-342 905 Q-276 858 -206 838 L-222 958 Q-228 976 -246 966Z"/><path d="M342 905 Q276 858 206 838 L222 958 Q228 976 246 966Z"/><path d="M-545 1094 Q-508 1028 -448 984 L-424 1096 Q-424 1116 -444 1114Z"/><path d="M545 1094 Q508 1028 448 984 L424 1096 Q424 1116 444 1114Z"/><path d="M-262 1728 Q-198 1758 -134 1768 L-164 1662 Q-176 1642 -192 1660Z"/><path d="M262 1728 Q198 1758 134 1768 L164 1662 Q176 1642 192 1660Z"/>';

// ---------- corpo ----------
const chin = 'M-700 1640 C-450 1885 -200 1905 0 1905 C200 1905 450 1885 700 1640Z';
const torso = (id = 't') => `<path d="${BODY}" fill="url(#${id}gb)" filter="url(#${id}big)"/><g clip-path="url(#${id}body)"><path d="${chin}" fill="#0A5A22" opacity=".6" filter="url(#${id}b26)"/></g>
<path d="${BELLY}" fill="${C.belly}" filter="url(#${id}belly)"/><g fill="none" stroke="${C.stripe}" stroke-width="44" stroke-linecap="round"><path d="M-262 2010 Q0 2078 262 2010"/><path d="M-322 2218 Q0 2314 322 2218"/><path d="M-308 2448 Q0 2546 308 2448"/></g><g clip-path="url(#${id}tum)"><path d="${chin}" fill="#A8741E" opacity=".5" filter="url(#${id}b26)"/></g>`;
const feet = (id = 't') => [-1, 1].map(s => `<g transform="scale(${s} 1)"><path d="M84 2700 V2830 C90 2944 206 2974 360 2977 C510 2980 610 2946 610 2850 C608 2750 530 2670 400 2660Z" fill="#37B638" filter="url(#${id}mid)"/>${claws(id, [[520, 2896, 180, .96], [396, 2920, 180, 1.02]])}</g>`).join('');
const tail = (id = 't') => `<g fill="url(#${id}s)" filter="url(#${id}mid)"><path d="M-950 2520 C-992 2400 -1008 2290 -1002 2222 Q-996 2168 -950 2182 C-880 2206 -790 2262 -690 2340Z"/></g><path d="M-560 2160 C-660 2260 -760 2440 -950 2496 C-990 2508 -1012 2512 -1036 2514 Q-1100 2524 -1096 2580 C-1080 2690 -900 2778 -730 2778 C-640 2776 -560 2750 -470 2716Z" fill="url(#${id}g)" filter="url(#${id}mid)"/>`;

/** Um braco: manga curta e gordinha que nasce sob o capuz. A sombra so cai no proprio Tex. */
const sleeve = (id, s, d, nails = [], on = .6) => `<g clip-path="url(#${id}all)"><path transform="scale(${s} 1) translate(${-34 * s * s} 42)" d="${d}" fill="#0A5A22" opacity="${on}" filter="url(#${id}b26)"/></g><g transform="scale(${s} 1)"><path d="${d}" fill="url(#${id}arm)" filter="url(#${id}mid)"/>${nails.length ? claws(id, nails) : ''}</g>`;
const DOWN = 'M500 1730 C680 1716 836 1838 838 1966 C838 2084 742 2146 640 2144 C536 2140 462 2070 460 1960 C458 1880 470 1800 500 1730Z';
const HOLD = 'M480 1730 C660 1716 806 1866 808 2060 C808 2250 690 2410 516 2436 C384 2452 262 2450 236 2366 C218 2286 290 2236 384 2214 C436 2196 454 2146 450 2076 C446 1960 440 1840 480 1730Z';
const REST = 'M480 1730 C690 1716 850 1880 862 2120 C870 2300 850 2440 806 2530 C770 2600 560 2610 510 2530 C470 2460 520 2340 512 2230 C500 2080 450 1900 480 1730Z';
const armDown = (id, s, on) => sleeve(id, s, DOWN, [[738, 2052, -10], [640, 2094, 0], [560, 2042, 14]], on);
const PEEP = 'M470 1760 C640 1700 850 1770 880 1930 C902 2080 800 2190 660 2184 C530 2176 452 2080 452 1960Z';
/** Capsula entre duas bolas: o braco dobrado ou erguido, sempre curto. */
const reach = (id, s, [x1, y1, r1], [x2, y2, r2], on = .5) => {
  const d = Math.hypot(x2 - x1, y2 - y1), a = Math.atan2(y2 - y1, x2 - x1), b = Math.acos((r1 - r2) / d), at = (x, y, q, t) => `${(x + q * Math.cos(t)).toFixed(0)} ${(y + q * Math.sin(t)).toFixed(0)}`;
  return sleeve(id, s, `M${at(x1, y1, r1, a + b)} A${r1} ${r1} 0 1 1 ${at(x1, y1, r1, a - b)} L${at(x2, y2, r2, a - b)} A${r2} ${r2} 0 0 1 ${at(x2, y2, r2, a + b)}Z`, [], on);
};
const armUp = (id, s) => reach(id, s, [590, 1900, 196], [930, 1616, 186], 0) + `<g transform="scale(${s} 1)">${claws(id, [[884, 1454, 158, 1.14], [1020, 1458, 200, 1.18], [1100, 1562, 240, 1.14]])}</g>`;
/** Os dois bracos em repouso, recortados pelo capuz: servem de camada na frente da janela da pagina. */
const rest = (id = 't') => `<mask id="${id}out" maskUnits="userSpaceOnUse" x="-1200" y="1500" width="2400" height="900"><rect x="-1200" y="1500" width="2400" height="900" fill="#fff"/><path d="${HOOD}" fill="#000"/></mask><g mask="url(#${id}out)">${armDown(id, -1, 0)}${armDown(id, 1, 0)}</g>`;
/** Os dois bracos na frente do rosto do menino. */
const COVER = 'M452 1990 C500 2110 640 2140 740 2080 C850 2010 872 1870 810 1756 C752 1656 640 1580 548 1500 C486 1440 454 1390 430 1310 C396 1196 280 1140 176 1180 C70 1222 30 1340 74 1440 C116 1530 220 1570 300 1640 C386 1716 430 1780 436 1860 C438 1910 438 1950 452 1990Z';
const cover = (id = 't') => [-1, 1].map(s => `<g clip-path="url(#${id}hood)"><path transform="scale(${s} 1) translate(-6 46)" d="${COVER}" fill="#0A3A18" opacity=".5" filter="url(#${id}b26)"/></g>` + sleeve(id, s, COVER, [[116, 1240, 152, 1.16], [226, 1190, 178, 1.2], [336, 1232, 206, 1.16]], .5)).join('');

let floor = true;
const withFloor = on => { floor = on; };
const ground = (rx = 880, cx = -40) => !floor ? '' : `<ellipse cx="${cx}" cy="2946" rx="${rx}" ry="88" fill="${C.yellowShade}" opacity=".7"/>`;

// ---------- objetos ----------
const sheet = (id, x, y, deg, color, art, s = 1) => `<g transform="translate(${x} ${y}) rotate(${deg}) scale(${s})"><path d="M-150 -196 Q-176 -196 -176 -170 V170 Q-176 196 -150 196 H150 Q176 196 176 170 V-96 L76 -196Z" fill="${color}" filter="url(#${id}thing)"/><path d="M76 -196 V-120 Q76 -96 100 -96 H176Z" fill="#000" opacity=".22"/>${art}</g>`;
const lines = '<g stroke="#fff" stroke-width="32" stroke-linecap="round" opacity=".9"><path d="M-96 -36 H70"/><path d="M-96 40 H96"/><path d="M-96 116 H40"/></g>';
const picture = '<g fill="#fff" opacity=".9"><circle cx="-60" cy="-44" r="38"/><path d="M-122 130 L-34 12 Q-24 0 -14 12 L28 68 L66 24 Q78 12 88 26 L126 130 Q128 140 116 140 H-112 Q-126 140 -122 130Z"/></g>';
const folder = (id, back) => back ? `<path d="M-690 2330 Q-690 2262 -622 2262 H-330 Q-290 2262 -268 2296 L-220 2366 H620 Q690 2366 690 2436 V2900 H-690Z" fill="#D9870C" filter="url(#${id}thing)"/>` : `<path d="M-742 2560 Q-752 2486 -676 2486 H676 Q752 2486 742 2560 L700 2900 Q690 2966 624 2966 H-624 Q-690 2966 -700 2900Z" fill="#F8A81F" filter="url(#${id}thing)"/><path d="M-690 2512 H690" stroke="#FFD27A" stroke-width="16" stroke-linecap="round" opacity=".9"/>`;
const lens = (id, x, y, deg, inside) => `<g transform="translate(${x} ${y})"><g transform="rotate(${deg})"><rect x="-46" y="280" width="92" height="390" rx="46" fill="#2C3345" filter="url(#${id}thing)"/><rect x="-32" y="226" width="64" height="76" fill="#8C94A8"/></g><clipPath id="${id}lens"><circle r="214"/></clipPath><g clip-path="url(#${id}lens)">${inside}<circle r="214" fill="#D9F5FF" opacity=".08"/><path d="M-150 -60 Q-110 -160 0 -176" fill="none" stroke="#fff" stroke-width="34" stroke-linecap="round" opacity=".85"/></g><circle r="228" fill="none" stroke="#2C3345" stroke-width="54" filter="url(#${id}thing)"/></g>`;
const board = (id, x, y, deg) => `<g transform="translate(${x} ${y}) rotate(${deg})"><rect x="-330" y="-420" width="660" height="850" rx="64" fill="#0A5A22" opacity=".45" transform="translate(16 40)" filter="url(#${id}b26)"/><rect x="-330" y="-420" width="660" height="850" rx="64" fill="#343B4F" filter="url(#${id}thing)"/><rect x="-270" y="-330" width="540" height="700" rx="30" fill="#FFFCF1"/>
${['#4A8BF7', '#F8A81F', '#8B4FD9', '#2FA844'].map((c, i) => `<rect x="-216" y="${-250 + i * 150}" width="96" height="96" rx="24" fill="${c}" filter="url(#${id}thing)"/><g stroke="#D9CDB0" stroke-width="28" stroke-linecap="round"><path d="M-70 ${-222 + i * 150} H${[196, 150, 200, 120][i]}"/><path d="M-70 ${-174 + i * 150} H${[90, 60, 40, 80][i]}"/></g>`).join('')}
<path d="M-130 -450 Q-130 -496 -84 -496 H84 Q130 -496 130 -450 V-356 H-130Z" fill="#8C94A8" filter="url(#${id}thing)"/><circle cy="-440" r="26" fill="#343B4F"/></g>`;
const zzz = '<g fill="none" stroke="#1F8A31" stroke-linecap="round" stroke-linejoin="round"><path d="M880 520 H1010 L880 680 H1010" stroke-width="48"/><path d="M1040 270 H1136 L1040 390 H1136" stroke-width="38"/></g>';
const sparks = [-1, 1].map(s => `<g stroke="#fff" stroke-width="44" stroke-linecap="round"><path d="M${s * 1080} 1120 L${s * 1150} 1080"/><path d="M${s * 1040} 960 L${s * 1080} 890"/></g>`).join('');

// ---------- poses ----------
const S = .25, TOP = -296;
/** Passa das unidades da arte para as da pagina (cabeca de y=-300 a y=170). */
const art = inner => `<g transform="translate(0 ${TOP}) scale(${S})">${inner}</g>`;
const svg = (box, id, inner, title) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box}" role="img" aria-label="${title}">${defs(id)}${art(inner)}</svg>\n`;
const FULL = '-300 -304 600 764';
const poses = {
  'tex-ola': () => svg(FULL, 'a', ground() + tail('a') + feet('a') + armUp('a', 1) + torso('a') + armDown('a', -1) + head({ id: 'a', look: [.1, 0], tilt: -2 }), 'Tex, a criança de capuz de dinossauro, acenando'),
  'tex-busca': () => svg(FULL, 'b', ground(900) + tail('b') + torso('b') + sleeve('b', 1, REST) + folder('b', 1) + sheet('b', -260, 2420, -10, '#8B4FD9', picture) + sheet('b', 130, 2390, 7, '#4A8BF7', lines) + folder('b') + claws('b', [[566, 2520, 8, 1.05], [672, 2544, 0, 1.05], [776, 2520, -8, 1.05]]) + head({ id: 'b', mood: 'open', look: [-.5, .5], tilt: 3 }) + sleeve('b', -1, PEEP) + lens('b', -330, 1420, 34, `<circle r="230" fill="#FFD9B4"/><g transform="translate(6 10) scale(1.75)"><ellipse rx="84" ry="88" fill="#fff"/><ellipse cx="10" cy="4" rx="66" ry="82" fill="url(#bk)"/><circle cx="20" cy="-30" r="24" fill="#fff"/><circle cx="-12" cy="36" r="11" fill="#fff" opacity=".75"/></g>`) + claws('b', [[-556, 1760, 64, 1.05], [-580, 1856, 84, 1.05], [-612, 1950, 104, 1.05]]), 'Tex procurando arquivos com uma lupa'),
  'tex-copia': () => svg(FULL, 'c', ground() + tail('c') + feet('c') + torso('c') + sleeve('c', -1, HOLD) + sleeve('c', 1, HOLD) + head({ id: 'c', mood: 'happy', look: [0, .75], tilt: 2 }) + board('c', 0, 2300, -3) + claws('c', [[-338, 2256, -80, 1.05], [-330, 2356, -92, 1.05], [-344, 2452, -106, 1.05], [330, 2222, 78, 1.05], [336, 2322, 90, 1.05], [330, 2420, 102, 1.05]]), 'Tex segurando uma prancheta'),
  'tex-nao-olha': () => svg(FULL, 'd', ground() + tail('d') + feet('d') + torso('d') + head({ id: 'd', mood: 'shy', shut: true }) + cover('d'), 'Tex tapando os olhos'),
  'tex-dorme': () => svg(FULL, 'e', ground() + tail('e') + feet('e') + torso('e') + armDown('e', -1) + armDown('e', 1) + head({ id: 'e', mood: 'sleep', shut: true, tilt: 4 }) + zzz, 'Tex dormindo'),
  'tex-pronto': () => svg(FULL, 'f', ground() + tail('f') + feet('f') + armUp('f', -1) + armUp('f', 1) + torso('f') + head({ id: 'f', mood: 'happy', look: [0, -.35] }) + sparks, 'Tex comemorando'),
  'tex-busto': () => svg('-264 -300 528 600', 'g', torso('g') + armDown('g', -1) + armDown('g', 1) + head({ id: 'g', look: [.1, .1] }), 'Tex'),
  'tex-icone': () => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-256 -256 512 512" role="img" aria-label="Tex">${defs('h')}<clipPath id="q"><rect x="-256" y="-256" width="512" height="512" rx="116"/></clipPath><g clip-path="url(#q)"><rect x="-256" y="-256" width="512" height="512" fill="${C.yellow}"/><g transform="translate(0 -240) scale(.29)">${head({ id: 'h' })}</g></g></svg>\n`,
};

return { defs, art, head, face, torso, cover, rest, pupilAt, irisAt };
})();
