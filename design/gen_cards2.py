IC={'cpu':'<rect x="6" y="6" width="12" height="12" rx="2.5"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/><path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3"/>',
'dollar':'<circle cx="12" cy="12" r="9"/><path d="M14.6 9.2c-.6-.8-1.5-1.2-2.6-1.2-1.5 0-2.6.8-2.6 2s1 1.7 2.6 2 2.6.8 2.6 2-1.1 2-2.6 2c-1.1 0-2-.4-2.6-1.2M12 6v2M12 16v2"/>',
'trash':'<path d="M4.5 7h15M9.5 7V4.8h5V7M6.5 7l1 12.5h9L17.5 7M10 11v5.5M14 11v5.5"/>',
'pulse':'<path d="M3 12h4l2-6 4 12 2-6h6"/>','shield':'<path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z"/><path d="M12 8v4M12 15v.1"/>','loop':'<path d="M20 12a8 8 0 0 1-14 5.3M4 12a8 8 0 0 1 14-5.3M18 3v4h-4M6 21v-4h4"/>'}
def svg(n,s=16): return f'<svg viewBox="0 0 24 24" width="{s}" height="{s}" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">{IC[n]}</svg>'
PERI,PEACH,MINT,LILAC,INDIGO,SLATE='#6C7BFF','#FF9F84','#2FD8B0','#B39DFF','#5865F2','#AAB0C4'
def tile(ic,c,size=30): return f'<span class="tile" style="--c:{c};width:{size}px;height:{size}px;border-radius:{size*.3:.0f}px">{svg(ic,round(size*.55))}</span>'
week=[3,5,4,3.5,6,.6,.4]; days='MTWTFSS'
def beads(c,states): return '<div class="beads">'+''.join(f'<i class="jelly" style="--c:{x}"></i>' for x in states)+'</div>'
def bars(c):
    pk=max(week); return '<div class="wk">'+''.join(f'<div><i class="jelly" style="--c:{c};height:{max(4,28*v/pk):.0f}px;opacity:{1 if i==6 else .6}"></i><b>{d}</b></div>' for i,(v,d) in enumerate(zip(week,days)))+'</div>'
def trust(): return f'<div class="trust"><i class="jelly" style="--c:{MINT};flex:1.73"></i><i class="jelly" style="--c:{PEACH};flex:15.25"></i></div><div class="leg"><span><u style="background:{MINT}"></u>Rebuildable</span><span><u style="background:{PEACH}"></u>Only here</span></div>'
CARDS=[('Agents','cpu','7 idle','Nothing waiting',None,INDIGO),('Spent today','dollar','$57.80','$1,673 in 7 days','−7% vs yesterday',PEACH),('Safe to reclaim','trash','1,73 GB','15,25 GB more needs a look',None,MINT)]
FOOT=[beads(INDIGO,[SLATE]*7),bars(PEACH),trust()]
def card(v,i):
    t,ic,val,note,chip,c=CARDS[i]
    ch=f'<em>{chip}</em>' if chip else ''
    return f'<div class="card {v}" style="--c:{c}"><div class="head">{tile(ic,c)}<span class="t">{t}</span>{ch}</div><div class="val">{val}</div><div class="note">{note}</div><div class="foot">{FOOT[i]}</div></div>'
def needs():
    rows=[('trash',MINT,'8 workspaces ready to remove','Merged or idle · 29 GB','Review',0),('pulse',INDIGO,'fix-billing-retry is waiting on you','Claude Code needs an approval','Open',1),('shield',PEACH,'3 skills have risky scripts','db-migrations, figma-sync','Look',0)]
    return '<div class="needs"><div class="nh">Needs you</div>'+''.join(f'<div class="nr">{tile(ic,c,34)}<div><b>{a}</b><span>{b}</span></div><i class="pill {"fill" if f else ""}">{btn}</i></div>' for ic,c,a,b,btn,f in rows)+'</div>'
V=[('v1','1. Clean','White card, one hairline. The glossy icon and the glossy bars carry all the colour.'),('v2','2. Soft tint','A flat pale tint of the card colour with a faint tinted outline. No wash, same glossy icon and bars.'),('v3','3. Colour ring','White card with a 1.5 px ring in the card colour. A quiet frame that echoes the lantern.'),('v4','4. Pastel solid','The Glacier pastels at full strength as flat fills, with dark ink text. The most colour, still the same glossy parts.')]
rows=''.join(f'<section><div class="lab"><h2>{n}</h2><p>{d}</p></div><h3>Four things need you</h3><div class="row">{"".join(card(k,i) for i in range(3))}</div>{needs()}</section>' for k,n,d in V)
css='''*{box-sizing:border-box}body{margin:0;background:#F6F8FD;color:#14161F;font:400 14px/20px -apple-system,BlinkMacSystemFont,"SF Pro Text","Inter",system-ui,sans-serif;-webkit-font-smoothing:antialiased;padding:40px 48px}
h1{font:600 30px/36px -apple-system,"SF Pro Display","Inter",sans-serif;letter-spacing:-.6px;margin:0 0 4px}.sub{color:#555869;margin:0 0 28px}
section{margin-bottom:44px;max-width:1240px}.lab{display:flex;align-items:baseline;gap:14px;margin-bottom:10px}.lab h2{font:600 17px/22px sans-serif;margin:0}.lab p{margin:0;color:#555869;font-size:13px}
h3{font:600 30px/34px -apple-system,"SF Pro Display",sans-serif;letter-spacing:-.6px;margin:0 0 14px}
.row{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px}
.card{border-radius:24px;padding:18px;height:200px;display:flex;flex-direction:column;position:relative}
.head{display:flex;align-items:center;gap:10px}.t{font-weight:600;font-size:14px;flex:1}
.tile{display:grid;place-items:center;flex:none;background:linear-gradient(180deg,rgba(255,255,255,.42),rgba(255,255,255,0) 52%),linear-gradient(180deg,color-mix(in srgb,var(--c) 78%,#fff),var(--c));box-shadow:inset 0 0 0 1px rgba(255,255,255,.35)}
.jelly{background:linear-gradient(180deg,rgba(255,255,255,.4),rgba(255,255,255,0) 55%),linear-gradient(180deg,color-mix(in srgb,var(--c) 78%,#fff),var(--c));box-shadow:inset 0 1px 0 rgba(255,255,255,.5)}
em{font-style:normal;font-weight:600;font-size:11.5px;padding:4px 9px;border-radius:999px;background:rgba(20,22,31,.07);color:#3f4252}
.val{font-size:34px;line-height:38px;font-weight:500;letter-spacing:-.8px;margin-top:auto;font-variant-numeric:tabular-nums}.note{color:#555869;font-size:14px;margin-top:1px}
.foot{height:46px;margin-top:10px;display:flex;flex-direction:column;justify-content:flex-end}
.beads{display:flex;gap:5px}.beads i{flex:1;height:10px;border-radius:5px}
.wk{display:flex;gap:6px;align-items:flex-end;height:46px}.wk div{flex:1;display:flex;flex-direction:column;gap:3px;align-items:stretch}.wk i{display:block;border-radius:4px}.wk b{font:500 10px/11px sans-serif;color:#5f6377;text-align:center}
.trust{display:flex;gap:3px;height:10px;margin-bottom:7px}.trust i{border-radius:5px}.leg{display:flex;gap:12px;font-size:11px;color:#4a4d5c}.leg u{display:inline-block;width:6px;height:6px;border-radius:50%;margin-right:4px;vertical-align:1px}
.v1{background:#fff;box-shadow:0 0 0 1px rgba(20,22,31,.09)}
.v2{background:color-mix(in srgb,var(--c) 11%,#fff);box-shadow:0 0 0 1px color-mix(in srgb,var(--c) 22%,transparent)}
.v3{background:#fff;box-shadow:0 0 0 1.5px color-mix(in srgb,var(--c) 60%,#fff)}
.v4{background:color-mix(in srgb,var(--c) 30%,#fff);box-shadow:0 0 0 1px color-mix(in srgb,var(--c) 35%,transparent)}.v4 em{background:rgba(255,255,255,.55)}.v4 .note{color:#2f3243}.v4 .leg{color:#2f3243}.v4 .wk b{color:#3f4252}
.needs{margin-top:16px;background:#fff;border-radius:24px;box-shadow:0 0 0 1px rgba(20,22,31,.09);overflow:hidden}.nh{font:600 16px/20px sans-serif;padding:16px 18px 10px}
.nr{display:flex;align-items:center;gap:14px;padding:10px 18px;border-top:1px solid rgba(20,22,31,.08)}.nr>div{flex:1}.nr b{display:block;font-size:14px;font-weight:600}.nr span{color:#555869;font-size:13px}
.pill{font-style:normal;font-weight:600;font-size:13px;padding:6px 14px;border-radius:999px;background:#fff;box-shadow:0 0 0 1px rgba(20,22,31,.12)}.pill.fill{color:#fff;background:linear-gradient(180deg,rgba(255,255,255,.3),rgba(255,255,255,0) 50%),#5B6CFF;box-shadow:inset 0 0 0 1px rgba(255,255,255,.3)}'''
open('today-cards-glacier.html','w').write(f'<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Today cards, Glacier variants</title><style>{css}</style></head><body><h1>Today cards, four ways that stay in the Glacier theme</h1><p class="sub">No wash. Every variant keeps the glossy icon tile, the glossy bars, the pill buttons and the Glacier pastels, shown with the headline and the Needs you panel so you can judge them in place.</p>{rows}</body></html>')
