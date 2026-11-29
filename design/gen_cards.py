IC={'cpu':'<rect x="6" y="6" width="12" height="12" rx="2.5"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/><path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3"/>',
'dollar':'<circle cx="12" cy="12" r="9"/><path d="M14.6 9.2c-.6-.8-1.5-1.2-2.6-1.2-1.5 0-2.6.8-2.6 2s1 1.7 2.6 2 2.6.8 2.6 2-1.1 2-2.6 2c-1.1 0-2-.4-2.6-1.2M12 6v2M12 16v2"/>',
'trash':'<path d="M4.5 7h15M9.5 7V4.8h5V7M6.5 7l1 12.5h9L17.5 7M10 11v5.5M14 11v5.5"/>'}
def svg(n,s=16): return f'<svg viewBox="0 0 24 24" width="{s}" height="{s}" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">{IC[n]}</svg>'
P='#5B6CFF'; O='#FF8F6B'; M='#1FBE98'; S='#AAB0C4'
week=[3,5,4,3.5,6,.6,.4]; days='MTWTFSS'
def beads(c): return '<div class="beads">'+''.join(f'<i style="background:{c}"></i>' for _ in range(7))+'</div>'
def bars(c):
    pk=max(week); return '<div class="wk">'+''.join(f'<div><i style="height:{max(4,28*v/pk):.0f}px;background:{c};opacity:{1 if i==6 else .55}"></i><b>{d}</b></div>' for i,(v,d) in enumerate(zip(week,days)))+'</div>'
def trust(a,b): return f'<div class="trust"><i style="flex:1.73;background:{a}"></i><i style="flex:15.25;background:{b}"></i></div><div class="leg"><span><u style="background:{a}"></u>Rebuildable</span><span><u style="background:{b}"></u>Only here</span></div>'
CARDS=[('Agents','cpu','7 idle','Nothing waiting',None),('Spent today','dollar','$57.80','$1,673 in 7 days','−7% vs yesterday'),('Safe to reclaim','trash','1,73 GB','15,25 GB more needs a look',None)]
def card(v,i):
    t,ic,val,note,chip=CARDS[i]; col=[P,O,M][i]; ink=['#4553E8','#B8421C','#0A7A61'][i]
    chiph=f'<em>{chip}</em>' if chip else ''
    if v=='a': tile=f'<span class="tile" style="background:color-mix(in srgb,{col} 14%,#fff);color:{ink}">{svg(ic)}</span>'; foot=[beads(S),bars(col),trust(M,O)][i]
    if v=='b': tile=f'<span class="tile" style="background:#fff;color:{ink}">{svg(ic)}</span>'; foot=[beads(P),bars(col),trust(M,O)][i]
    if v=='d': tile=f'<span class="tile" style="background:rgba(255,255,255,.22);color:#fff">{svg(ic)}</span>'; foot=[beads('#fff'),bars('#fff'),trust('#fff','rgba(255,255,255,.45)')][i]
    if v=='c':
        tile=f'<span class="tile" style="background:{ink};color:#fff">{svg(ic)}</span>'
        band=[beads(P),bars(col),trust(M,O)][i]
        return f'<div class="card c"><div class="top"><div class="head">{tile}<span class="t">{t}</span>{chiph}</div><div class="val">{val}</div><div class="note">{note}</div></div><div class="band" style="background:color-mix(in srgb,{col} 11%,#fff)">{band}</div></div>'
    return f'<div class="card {v}"><div class="head">{tile}<span class="t">{t}</span>{chiph}</div><div class="val">{val}</div><div class="note">{note}</div><div class="foot">{foot}</div></div>'
V=[('a','A. Flat white','White, one hairline. Colour lives only in the icon and the data. Calm, the closest to Apple.'),('b','B. Flat tint','One flat pale tint per card, no gradient and no border. The icon sits on white.'),('c','C. Two-tone','White on top, a flat tinted band underneath that holds the data. Structure carries the colour.'),('d','D. Solid colour','Saturated flat fills with white type. The boldest, closest to CleanMyMac, and the weakest contrast on small text.')]
rows=''.join(f'<section><div class="lab"><h2>{n}</h2><p>{d}</p></div><div class="row">{"".join(card(k,i) for i in range(3))}</div></section>' for k,n,d in V)
css='''*{box-sizing:border-box}body{margin:0;background:#F6F8FD;color:#14161F;font:400 14px/20px -apple-system,BlinkMacSystemFont,"SF Pro Text","Inter",system-ui,sans-serif;-webkit-font-smoothing:antialiased;padding:40px 48px}
h1{font:600 30px/36px -apple-system,"SF Pro Display","Inter",sans-serif;letter-spacing:-.6px;margin:0 0 4px}.sub{color:#555869;margin:0 0 28px}
section{margin-bottom:34px}.lab{display:flex;align-items:baseline;gap:14px;margin-bottom:12px}.lab h2{font:600 17px/22px -apple-system,sans-serif;margin:0}.lab p{margin:0;color:#555869;font-size:13px}
.row{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px;max-width:1240px}
.card{border-radius:24px;padding:18px;height:200px;display:flex;flex-direction:column}
.head{display:flex;align-items:center;gap:10px}.tile{width:30px;height:30px;border-radius:9px;display:grid;place-items:center;flex:none}.t{font-weight:600;font-size:14px;flex:1}
em{font-style:normal;font-weight:600;font-size:11.5px;padding:4px 9px;border-radius:999px;background:rgba(20,22,31,.07);color:#3f4252}
.val{font-size:34px;line-height:38px;font-weight:500;letter-spacing:-.8px;margin-top:auto;font-variant-numeric:tabular-nums}.note{color:#555869;font-size:14px;margin-top:1px}
.foot{height:46px;margin-top:10px;display:flex;flex-direction:column;justify-content:flex-end}
.beads{display:flex;gap:5px}.beads i{flex:1;height:10px;border-radius:5px}
.wk{display:flex;gap:6px;align-items:flex-end;height:46px}.wk div{flex:1;display:flex;flex-direction:column;gap:3px;align-items:stretch}.wk i{display:block;border-radius:4px}.wk b{font:500 10px/11px sans-serif;color:#5f6377;text-align:center}
.trust{display:flex;gap:3px;height:10px;margin-bottom:7px}.trust i{border-radius:5px}.leg{display:flex;gap:12px;font-size:11px;color:#4a4d5c}.leg u{display:inline-block;width:6px;height:6px;border-radius:50%;margin-right:4px;vertical-align:1px}
.a{background:#fff;box-shadow:0 0 0 1px rgba(20,22,31,.09)}
.b:nth-child(1){background:#EBEEFF}.b:nth-child(2){background:#FFF0EA}.b:nth-child(3){background:#E3F7F0}.b em{background:rgba(255,255,255,.7)}
.c{padding:0;background:#fff;box-shadow:0 0 0 1px rgba(20,22,31,.09);overflow:hidden}.c .top{padding:18px 18px 0;display:flex;flex-direction:column;flex:1}.c .band{padding:12px 18px 14px;height:78px;display:flex;flex-direction:column;justify-content:flex-end}
.d{color:#fff}.d:nth-child(1){background:#4553E8}.d:nth-child(2){background:#C2451F}.d:nth-child(3){background:#0A7A61}.d .note{color:#fff}.d em{background:rgba(0,0,0,.2);color:#fff}.d .leg{color:#fff}.d .wk b{color:#fff}'''
open('today-cards.html','w').write(f'<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Today cards, four variants</title><style>{css}</style></head><body><h1>Today cards, four ways without the gradient</h1><p class="sub">Same three cards and the same data in each row. Bars are flat here too, so you can judge colour and structure on their own.</p>{rows}</body></html>')
print('ok')
