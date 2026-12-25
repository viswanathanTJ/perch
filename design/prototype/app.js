{
const $=(s,r=document)=>r.querySelector(s),$$=(s,r=document)=>[...r.querySelectorAll(s)];
const P={
 overview:'M2 9 8 3l6 6M4 8v5h8V8',apps:'M2.5 3.5h11M2.5 8h11M2.5 12.5h11',
 cpu:'M4.5 4.5h7v7h-7zM6.5 2v2.5M9.5 2v2.5M6.5 11.5V14M9.5 11.5V14M2 6.5h2.5M2 9.5h2.5M11.5 6.5H14M11.5 9.5H14',
 mem:'M1.5 5h13v6h-13zM4.5 7v2M8 7v2M11.5 7v2M3.5 11v2M8 11v2M12.500 11v2',
 gpu:'M1.500 4h13v7h-13zM4 11v2M7 11v2M8 7.5a1.800 1.800 0 1 0 3.600 0 1.800 1.800 0 1 0-3.600 0',
 disk:'M3 2.500h10v11H3zM5.500 10.500h5M8 4.500a1.800 1.800 0 1 0 .01 0',net:'M5 13V3M2.500 5.500 5 3l2.500 2.500M11 3v10M8.500 10.500 11 13l2.500-2.500',
 bat:'M1.500 5h11v6h-11zM14.500 7v2M4 7.200v1.600M6.500 7.200v1.600',gear:'M2 4.500h7M12.500 4.500H14M2 11.500h1.500M7 11.500h7M10.700 6.300a1.800 1.800 0 1 0-.01 0M5.200 13.300a1.800 1.800 0 1 0-.01 0',
 search:'M7 11.500a4.500 4.500 0 1 0-.01 0M10.500 10.500 14 14',menu:'M2.500 4h11M2.500 8h11M2.500 12h11',side:'M2 3h12v10H2zM6 3v10',
 down:'M8 2.500v11M3.500 9 8 13.500 12.500 9',up:'M8 13.500v-11M3.500 7 8 2.500 12.500 7',right:'M6 3l5 5-5 5',ok:'M3 8.500 6.500 12 13 4.500',warn:'M8 2 14.500 13.500h-13zM8 6.500v3M8 11.500v.01',lock:'M4 7.500h8v6H4zM5.500 7.500V5a2.500 2.500 0 0 1 5 0v2.500',back:'M10 3 5 8l5 5',plug:'M5 2v3.500M11 2v3.500M3.500 5.500h9v2a4.500 4.500 0 0 1-9 0zM8 12v2.500'};
$('#icons').innerHTML=Object.entries(P).map(([k,d])=>`<symbol id="i-${k}" viewBox="0 0 16 16"><path d="${d}"/></symbol>`).join('');
const ic=(n,c='')=>`<svg class="i ${c}" aria-hidden="true"><use href="#i-${n}"/></svg>`;
const esc=s=>String(s).replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));

/* sample machine */
const APPS=[
 ['Chrome',39,4.1,2540,.12,1.42,'/opt/google/chrome/chrome','~','5 h',null,null,['Browser',310,1.1],['Video tab',620,1.8],['Mail tab',410,.4],['GPU process',280,.5]],
 ['VS Code',14,2.2,1310,.34,.02,'/usr/share/code/code ~/shop','~/shop','5 h',null,null,['Window: shop',540,1.2],['TypeScript server',430,.7],['Extension host',240,.3]],
 ['Slack',8,.6,720,.01,.03,'/usr/lib/slack/slack','~','5 h',null,null,['Workspace',420,.4]],
 ['Dev server',7,.1,1180,0,0,'node src/server.js','~/shop/api','2 days',null,'Its terminal was closed 2 days ago',['node src/server.js',180,0],['node src/server.js',176,0]],
 ['GNOME Shell',3,1.7,460,0,0,'/usr/bin/gnome-shell','/','9 h','part of the desktop',null],
 ['Firefox',11,.4,640,.02,.24,'/usr/lib/firefox/firefox','~','3 h',null,null],
 ['Files',1,0,92,0,0,'/usr/bin/nautilus','~','4 h',null,null],
 ['Terminal',5,.2,118,0,0,'/usr/bin/ptyxis','~','9 h',null,null],
 ['PostgreSQL',9,.1,210,.05,0,'/usr/lib/postgresql/bin/postgres','/var/lib','9 h','on your ignore list',null],
 ['Python notebook',2,0,540,0,0,'python -m jupyter lab','~/notes','6 days',null,'No window or activity for 6 days'],
 ['Old test watcher',3,0,310,0,0,'vitest --watch','~/shop/web','3 days',null,'Its terminal was closed 3 days ago'],
 ['cargo (perch-build)',4,6.2,860,.9,0,'podman run perch-build cargo test','~/perch','6 min',null,null,['cargo test',120,.4],['rustc',690,5.7],['conmon, runs the container',2,0]],
 ['Text Editor',1,0,74,0,0,'/usr/bin/gnome-text-editor','~','1 h',null,null],
 ['Spotify',5,.9,390,0,.11,'/usr/share/spotify/spotify','~','2 h',null,null]
].map(([n,p,cpu,mem,disk,net,cmd,cwd,age,prot,forgot,...kids],id)=>({id,n,p,cpu,mem,disk,net,cmd,cwd,age,prot,forgot,kids,sys:false}))
.concat([['System services',62,.5,380],['Network manager',2,.1,28],['Virus scanner',4,.8,240]].map(([n,p,cpu,mem],i)=>({id:100+i,n,p,cpu,mem,disk:null,net:null,cmd:n.toLowerCase(),cwd:'/',age:'9 h',prot:'a system process',forgot:null,kids:[],sys:true})));
const S={view:'overview',scene:'ok',theme:'system',side:true,sort:['mem',-1],filter:'all',q:'',sel:null,open:new Set,arm:null,admin:false,at:null,tab:'bar',pop:null,by:'mem',
 cfg:{look:'label',pos:'right',arrows:true,two:true,unit:'bytes',rows:8,items:['cpu','ram','ring','net','disk','bat'],on:{cpu:1,ram:1,ring:1,net:1,disk:0,bat:0},confirm:true,login:true,refresh:2,warn:80,bad:90,days:1,probe:true,accent:'Blue'}};
const N=150,H={};let seed=7;const rnd=()=>(seed=(seed*16807)%2147483647)/2147483647;
const M={cpu:[12,5,3,70],sys:[4,1.5,1,20],mem:[56,.5,52,60],swap:[4,.1,3,6],gpu:[5,3,0,40],read:[1.2,1.4,0,22],write:[.4,.6,0,12],down:[2.1,1.6,.02,14],up:[.3,.25,.01,3],watts:[9.4,1.2,6,22],temp:[52,1,45,80]};
for(let i=0;i<12;i++)M['t'+i]=[8+i*7%26,9,0,100];
const step=(k,v)=>{const [m,j,lo,hi]=M[k];v+=(m-v)*.18+(rnd()-.5)*2*j;if('cpu gpu read down write'.includes(k)&&rnd()<.03)v+=m*2.5;return Math.max(lo,Math.min(hi,v))};
for(const k in M){let v=M[k][0];H[k]=Array.from({length:N},()=>v=step(k,v))}
const cur=k=>{const a=H[k];return a[S.at??N-1]};
const memGB=()=>cur('mem')*.1589,rate=v=>{let u=S.cfg.unit,f=u==='bits'?8:1,x=v*f,n=u==='bits'?'b/s':u==='short'?'/s':'B/s';return x<1?`${(x*1000).toFixed(x<.1?1:0)} K${n}`:`${x.toFixed(1)} M${n}`};
const mb=v=>v>=1000?`${(v/1000).toFixed(1)} GB`:`${Math.round(v)} MB`,pc=v=>`${v<10?v.toFixed(1):Math.round(v)}%`;
const live=()=>APPS.filter(a=>!a.gone),forgotten=()=>live().filter(a=>a.forgot);
const lvl=k=>{const v=Math.round(cur(k));return v>=S.cfg.bad?'bad':v>=S.cfg.warn?'warn':''};
const RES={cpu:{t:'CPU',c:'cpu',g:'cpu',v:()=>pc(cur('cpu')),s:()=>`${Math.round(cur('temp'))} °C, 12 threads`},
 mem:{t:'Memory',c:'mem',g:'mem',v:()=>pc(cur('mem')),s:()=>`${memGB().toFixed(1)} of 15.9 GB`},
 gpu:{t:'GPU',c:'gpu',g:'gpu',v:()=>pc(cur('gpu')),s:()=>'300 of 1250 MHz'},
 disk:{t:'Disk',c:'disk',g:'read,write',v:()=>rate(cur('read')+cur('write')),s:()=>'61% full, 181 GB free'},
 net:{t:'Network',c:'net',g:'down,up',v:()=>rate(cur('down')),s:()=>`${rate(cur('up'))} up`},
 bat:{t:'Battery',c:'bat',g:'watts',v:()=>'85%',s:()=>'about 4 h left'}};
const PAGES=['overview','apps','cpu','mem','gpu','disk','net','bat'],T={overview:'Overview',apps:'Apps',preferences:'Preferences'};
for(const k in RES)T[k]=RES[k].t;

/* text that changes on its own */
const B={res:k=>RES[k].v(),sub:k=>RES[k].s(),app:(id,f)=>{const a=APPS.find(a=>a.id==id);return cell(a,f)},
 mem:()=>`${memGB().toFixed(2)} GB of 15.9 GB`,down:()=>rate(cur('down')),up:()=>rate(cur('up')),read:()=>rate(cur('read')),write:()=>rate(cur('write')),
 core:i=>pc(cur('t'+i)),watts:()=>`${cur('watts').toFixed(1)} W`,temp:()=>`${Math.round(cur('temp'))} °C`,when:()=>S.at===null?'':ago(S.at)};
const ago=i=>{const s=(N-1-i)*4;return s<60?`${s} s ago`:`${Math.floor(s/60)} min ${s%60?s%60+' s ':''}ago`};
const b=(k,...a)=>`<span data-b="${[k,...a].join(':')}">${B[k](...a)}</span>`;
function cell(a,f){const v=a[f];if(v===null)return S.admin?(f==='net'?rate(.004):rate(.02)):'—';return f==='cpu'?pc(v):f==='mem'?mb(v):v?rate(v):'0'}
const cv=(g,c,x='')=>`<canvas data-g="${g}" data-c="${c}" ${x} role="img" aria-label="${T[c]||c} over the last 10 minutes"></canvas>`;

/* graphs */
function draw(c){const w=c.clientWidth,h=c.clientHeight;if(!w)return;const d=devicePixelRatio||1;if(c.width!==w*d||c.height!==h*d){c.width=w*d;c.height=h*d}
 const x=c.getContext('2d');x.setTransform(d,0,0,d,0,0);x.clearRect(0,0,w,h);const css=getComputedStyle(c),col=resolve(c.dataset.c),ks=c.dataset.g.split(',');
 const top=+c.dataset.max||(/mem|swap|cpu|gpu|sys|^t\d/.test(ks[0])?(ks[0]==='cpu'||ks[0]==='gpu'?Math.max(40,...H[ks[0]]):100):Math.max(1,...ks.flatMap(k=>H[k]))*1.1);
 if(h>90){x.strokeStyle=resolve('line');x.lineWidth=1;for(let i=1;i<4;i++){const y=Math.round(h*i/4)+.5;x.beginPath();x.moveTo(0,y);x.lineTo(w,y);x.stroke()}}
 ks.forEach((k,n)=>{const p=H[k].map((v,i)=>[i/(N-1)*w,h-1-Math.min(1,v/top)*(h-3)]);x.beginPath();p.forEach(([a,b],i)=>i?x.lineTo(a,b):x.moveTo(a,b));
  x.strokeStyle=col;x.lineWidth=1.6;x.setLineDash(n?[4,3]:[]);x.stroke();if(!n){x.lineTo(w,h);x.lineTo(0,h);x.globalAlpha=.2;x.fillStyle=col;x.fill();x.globalAlpha=1}});x.setLineDash([]);
 if(S.at!==null&&c.closest('.lanes,.plot')){const a=S.at/(N-1)*w;x.strokeStyle=resolve('ink');x.lineWidth=1;x.beginPath();x.moveTo(a,0);x.lineTo(a,h);x.stroke()}}
const probe=document.createElement('i');probe.hidden=true;document.body.append(probe);let cc={};
const resolve=n=>cc[n]??=(probe.style.color=`var(--${n})`,getComputedStyle(probe).color);
const paint=()=>{$$('canvas').forEach(draw);$$('[data-b]').forEach(e=>{const [k,...a]=e.dataset.b.split(':'),t=B[k](...a);if(e.textContent!==t)e.textContent=t});
 $$('.lane .big[data-l]').forEach(e=>{})};

/* pieces */
const stopBtn=(a,where)=>{if(a.prot)return `<span class="dim" title="Cannot be stopped: ${a.prot}">${ic('lock','lk')}<span style="position:absolute;clip-path:inset(50%)">Cannot be stopped: ${a.prot}</span></span>`;
 const on=S.arm?.id===a.id&&S.arm.where===where;return `<button class="btn sm ${on?'arm':''}" data-stop="${a.id}" data-where="${where}" id="st-${where}-${a.id}" aria-label="${on?'Press again to stop':'Stop'} ${esc(a.n)}">${on?'Sure?':'Stop'}</button>`};
const top=(f,n)=>live().filter(a=>a[f]).sort((x,y)=>y[f]-x[f]).slice(0,n);
const mini=(f,n,title,where,x='')=>`<div class="sec"><h2>${title}</h2>${x}<button class="lnk" data-apps="${f}">All apps</button></div><table><colgroup><col><col style="width:104px"><col style="width:84px"></colgroup><tbody>${top(f,n).map(a=>`<tr><td><div class="app"><span class="lt" aria-hidden="true">${a.n[0]}</span><span>${a.n}</span></div></td><td class="num">${b('app',a.id,f)}</td><td class="num">${stopBtn(a,where)}</td></tr>`).join('')}</tbody></table>`;
const props=o=>`<dl class="props">${Object.entries(o).filter(([,v])=>v!=null).map(([k,v])=>`<div><dt>${k}</dt><dd>${v}</dd></div>`).join('')}</dl>`;
const plot=(g,c,cap,max,foot='')=>`<div class="plot"><div class="cap">${cap}</div>${cv(g,c,(max?`data-max="${max}" `:'')+'tabindex="0" data-time')}<div class="ft"><span>10 min ago</span>${foot}<span>Now</span></div></div>`;
const key=(c,t,v,dash)=>`<span class="key ${dash?'dash':''}" style="--k:var(--${c})">${t} <b>${v}</b></span>`;
const lock=t=>S.admin?'':`<div class="lock">${ic('lock')}<span>${t}</span><button class="btn" data-unlock>Unlock…</button></div>`;

const V={
overview(){const f=forgotten(),held=f.reduce((s,a)=>s+a.mem,0),full=S.scene==='full',big=top('mem',1)[0];
 return `<div class="state"><span class="mark ${full?'bad':''}">${ic(full?'warn':'ok')}</span><div><h2>${full?'Memory is nearly full':'Running well'}</h2><p class="dim">${full?`${big?.n} holds ${mb(big?.mem)}.${f.length?` Stopping ${f.length} forgotten apps frees ${mb(held)}.`:''}`:'Nothing is close to its limit. Memory is the fullest.'}</p></div>${full&&f.length?`<button class="btn go" data-forgot>Review forgotten apps</button>`:''}</div>
 <div class="lanes" id="lanes" tabindex="0" role="slider" aria-label="Look back in time" aria-valuemin="0" aria-valuemax="${N-1}" aria-valuenow="${N-1}">${['cpu','mem','gpu','disk','net'].map(k=>`<div class="lane"><button class="nm" data-go="${k}" style="color:var(--${k})">${ic(k)}<span style="color:var(--ink)">${T[k]}</span></button>${cv(RES[k].g,k)}<div><span class="big">${b('res',k)}</span><span class="sub">${b('sub',k)}</span></div></div>`).join('')}
 <div class="axis"><span></span><div><span>10 min ago</span><span>5 min</span><span>Now</span></div><span>${b('when')}</span></div></div>
 <div class="two"><div>${mini(S.by,6,'Using the most',`ov`,`<div class="seg" role="group" aria-label="Rank by">${[['mem','Memory'],['cpu','CPU']].map(([v,t])=>`<button id="by-${v}" data-by="${v}" aria-pressed="${S.by===v}">${t}</button>`).join('')}</div>`)}</div><div><div class="sec"><h2>This laptop</h2></div>
 <div class="fact"><button class="lnk" data-forgot>Forgotten apps</button><b>${f.length||'None'}</b><span class="dim">${f.length?`Still running, not used, holding ${mb(held)}`:'Everything running is in use'}</span></div>
 <div class="fact"><button class="lnk" data-go="bat">Battery</button><b>85%</b><span class="dim">About 4 h left. Holds 89% of what it did new</span></div>
 <div class="fact"><button class="lnk" data-go="net">Internet</button><b>Good</b><span class="dim">24 ms to answer, nothing lost</span></div>
 <div class="fact"><span>Temperature</span><b>${b('temp')}</b><span class="dim">Fan at 2400 rpm</span></div>
 <div class="fact"><span>Running for</span><b>9 h 12 min</b><span class="dim">Ubuntu 26.04, kernel 7.0</span></div></div></div>`},
apps(){const f=forgotten(),[k,d]=S.sort;let L=live().filter(a=>S.filter==='all'||(S.filter==='forgot'?a.forgot:S.filter==='sys'?a.sys:!a.sys)).filter(a=>(a.n+a.cmd+a.kids.map(k=>k[0])).toLowerCase().includes(S.q.toLowerCase()));
 L.sort((x,y)=>k==='n'?d*x.n.localeCompare(y.n):d*((x[k]??-1)-(y[k]??-1)));S.list=L.map(a=>a.id);const C=[['n','App'],['cpu','CPU'],['mem','Memory'],['disk','Disk'],['net','Network']];const s=APPS.find(a=>a.id===S.sel&&!a.gone&&L.includes(a));
 return `<div class="tools"><div class="seg" role="group" aria-label="Show">${[['all','All'],['mine','My apps'],['forgot',`Forgotten ${f.length}`],['sys','System']].map(([v,t])=>`<button id="f-${v}" data-filter="${v}" aria-pressed="${S.filter===v}">${t}</button>`).join('')}</div>${S.filter==='forgot'&&f.length?`<span class="dim">Running with no window or terminal, and not used for a day or more</span><button class="btn ${S.arm?.id==='all'?'arm':''}" data-stopall id="st-all" style="margin-inline-start:auto">${S.arm?.id==='all'?`Stop all ${f.length}?`:'Stop all'}</button>`:''}</div>
 ${S.filter==='sys'?lock('System disk and network use needs your password. Perch can show these processes but never stops them.'):''}
 ${L.length?`<table role="grid" aria-label="Apps"><colgroup><col><col style="width:78px"><col style="width:98px"><col class="hs" style="width:102px"><col class="hs" style="width:102px"><col style="width:84px"></colgroup><thead><tr>${C.map(([f,t],i)=>`<th scope="col" class="${i?'num':''} ${i>2?'hs':''}" ${k===f?`aria-sort="${d<0?'descending':'ascending'}"`:''}><button id="so-${f}" data-sort="${f}">${t}${k===f?ic(d<0?'down':'up'):''}</button></th>`).join('')}<th><span style="position:absolute;clip-path:inset(50%)">Stop</span></th></tr></thead><tbody>${L.map((a,i)=>`<tr id="r-${a.id}" data-row="${a.id}" tabindex="${(S.sel===null||!s?i===0:S.sel===a.id)?0:-1}" aria-selected="${S.sel===a.id}"><td><div class="app">${a.kids.length?`<button class="tw" tabindex="-1" data-tw="${a.id}" aria-expanded="${S.open.has(a.id)}" aria-label="Processes of ${a.n}">${ic('right')}</button>`:'<span class="tw lt" style="background:none"></span>'}<span class="lt" aria-hidden="true">${a.n[0]}</span><span>${a.n} ${a.forgot?`<span class="why">${a.forgot}</span>`:a.p>1?`<span class="dim">${a.p} processes</span>`:''}</span></div></td>${['cpu','mem','disk','net'].map((f,i)=>`<td class="num ${a[f]?'':'z'} ${i>1?'hs':''}">${b('app',a.id,f)}</td>`).join('')}<td class="num">${stopBtn(a,'ap')}</td></tr>${S.open.has(a.id)?a.kids.map(([n,m,c])=>`<tr class="kid"><td><div class="app"><span>${n}</span></div></td><td class="num">${pc(c)}</td><td class="num">${mb(m)}</td><td class="hs"></td><td class="hs"></td><td></td></tr>`).join(''):''}`).join('')}</tbody></table>`
 :`<div class="empty">${ic(S.q?'search':'ok')}<h2>${S.q?`No app matches “${esc(S.q)}”`:'No forgotten apps'}</h2><p class="dim">${S.q?'Search looks at names, commands and process names.':'Everything running has a window, a terminal or recent activity.'}</p>${S.q?'<button class="btn" data-clear>Clear search</button>':''}</div>`}
 ${s?`<div class="insp" aria-label="Details of ${s.n}"><div><b>${s.n}</b><code>${esc(s.cmd)}</code><dl><div><dt>Folder</dt><dd>${s.cwd}</dd></div><div><dt>Running for</dt><dd>${s.age}</dd></div><div><dt>Processes</dt><dd>${s.p}</dd></div>${s.prot?`<div><dt>Cannot be stopped</dt><dd>${s.prot}</dd></div>`:''}</dl></div>${s.prot?'':stopBtn(s,'in')}</div>`:''}`},
cpu:()=>`<div class="lead"><b>${b('res','cpu')}</b><span class="dim">${b('temp')}, load 1.2</span></div>${plot('cpu,sys','cpu',key('cpu','All',b('res','cpu'))+key('cpu','System part','',1)+b('when'))}
 <div class="plot"><div class="cap"><span>Each thread</span></div><div class="cores">${Array.from({length:12},(_,i)=>`<div><span class="dim">${i+1} ${b('core',i)}</span>${cv('t'+i,'cpu')}</div>`).join('')}</div></div>
 <div class="sp">${mini('cpu',S.cfg.rows,'Apps using the CPU','cpu')}</div><div class="sp"><div class="sec"><h2>Processor</h2></div>${props({Model:'Example Core i5',Cores:'10, with 12 threads',Speed:'1.4 of 4.7 GHz',Temperature:b('temp'),'L3 cache':'12 MB',Virtualisation:'VT-x',Architecture:'x86_64','Power use':S.admin?'7.8 W':null})}${lock('Power use in watts needs your password.')}</div>`,
mem:()=>`<div class="lead"><b>${b('res','mem')}</b><span class="dim">${b('mem')}</span></div>${plot('mem','mem',key('mem','Memory',b('res','mem'))+b('when'),100)}
 <div class="plot"><div class="cap"><span>Where it goes</span></div><div class="meter" role="img" aria-label="Apps 8.2 GB, cache 4.1 GB, free 3.6 GB"><i style="width:52%;--k:var(--mem)"></i><i style="width:26%;--k:color-mix(in srgb,var(--mem) 40%,var(--card))"></i></div><div class="cap" style="margin:8px 0 0">${key('mem','Apps','8.2 GB')}<span class="key" style="--k:color-mix(in srgb,var(--mem) 40%,var(--card))">Cache, freed when needed <b>4.1 GB</b></span><span>Free <b>3.6 GB</b></span></div></div>
 <div class="sp">${mini('mem',S.cfg.rows,'Apps using memory','mem')}</div><div class="sp"><div class="sec"><h2>Memory modules</h2></div>${props({Installed:'16 GB','Slots used':'1 of 2',Type:'DDR5',Speed:'5200 MT/s','Form factor':'SODIMM',Swap:'0.4 of 12.2 GB','Memory pressure':'0.4%'})}</div>`,
gpu:()=>`<div class="lead"><b>${b('res','gpu')}</b><span class="dim">Example UHD Graphics</span></div>${plot('gpu','gpu',key('gpu','Busy',b('res','gpu'))+b('when'))}<p class="dim">Counted from your own apps, because this graphics driver gives no total.</p><div class="sp"><div class="sec"><h2>Graphics</h2></div>${props({Model:'Example UHD Graphics',Driver:'i915',Speed:'300 of 1250 MHz','Memory in use':'480 MB, shared with the system'})}</div>`,
disk:()=>`<div class="lead"><b>61% full</b><span class="dim">181 GB free of 464 GB</span></div>${plot('read,write','disk',key('disk','Reading',b('read'))+key('disk','Writing',b('write'),1)+b('when'))}
 <div class="plot"><div class="cap"><span>Space on <b>/</b></span><span>283 of 464 GB</span></div><div class="meter" role="img" aria-label="61 percent full"><i style="width:61%;--k:var(--disk)"></i></div><div class="cap" style="margin:14px 0 8px"><span>Space on <b>/boot</b></span><span>0.4 of 2 GB</span></div><div class="meter" role="img" aria-label="20 percent full"><i style="width:20%;--k:var(--disk)"></i></div></div>
 <div class="sp">${mini('disk',S.cfg.rows,'Apps using the disk','disk')}</div><div class="sp"><div class="sec"><h2>Example NVMe 512 GB</h2></div>${props({Kind:'NVMe SSD',Temperature:'41 °C','Read since start':'90 GB','Written since start':'60 GB',Health:S.admin?'Good, 4% worn':null,'Powered on':S.admin?'3,120 hours':null,'Written in its life':S.admin?'14.2 TB':null})}${lock('Drive health and wear need your password.')}</div>`,
net:()=>`<div class="lead"><b>${b('down')}</b><span class="dim">down, ${b('up')} up</span></div>${plot('down,up','net',key('net','Down',b('down'))+key('net','Up',b('up'),1)+b('when'))}
 <div class="sp"><div class="sec"><h2>Internet health: Good</h2></div><div class="scale"><span class="on" style="--k:var(--good)">${ic('ok')} Good</span><span style="--k:var(--warn)">Fair</span><span style="--k:var(--bad)">Poor</span></div>${props({Latency:'24 ms',Jitter:'4 ms, steady','Packets lost':'0%','Name lookup':'18 ms',Route:'Direct, no VPN'})}</div>
 <div class="sp">${mini('net',S.cfg.rows,'Apps using the internet','net')}</div><div class="sp"><div class="sec"><h2>Connections</h2></div>${props({'Wi-Fi':'Home, 82% signal','Link speed':'866 Mb/s',Address:'192.0.2.10','Received since start':'6.1 GB','Sent since start':'1.0 GB',Ethernet:'Not plugged in'})}</div>`,
bat:()=>`<div class="lead"><b>85%</b><span class="dim">About 4 h left at the current rate</span></div>${plot('watts','bat',key('bat','Power use',b('watts'))+b('when'),24)}
 <div class="plot"><div class="cap"><span>Battery health</span><span>Holds <b>89%</b> of what it did new</span></div><div class="meter" role="img" aria-label="89 percent"><i style="width:89%;--k:var(--bat)"></i></div><p class="dim" style="margin-top:8px">40.3 of 45.1 Wh. This is normal after 392 charge cycles.</p></div>
 <div class="sp"><div class="sec"><h2>Battery</h2></div>${props({State:'In use, not charging','Charge cycles':'392','Full charge now':'40.3 Wh','Full charge when new':'45.1 Wh',Voltage:'12.6 V',Temperature:'31 °C',Type:'Lithium polymer',Maker:'Example'})}</div>`,
preferences(){const c=S.cfg,sw=(k,t,s='')=>`<div class="row"><span id="l-${k}">${t}${s?`<small>${s}</small>`:''}</span><button class="sw" role="switch" id="sw-${k}" data-sw="${k}" aria-checked="${!!c[k]}" aria-labelledby="l-${k}"></button></div>`,
 seg=(k,t,o,s='')=>`<div class="row"><span>${t}${s?`<small>${s}</small>`:''}</span><div class="seg" role="group" aria-label="${t}">${o.map(([v,l])=>`<button id="sg-${k}-${v}" data-set="${k}" data-v="${v}" aria-pressed="${String(k==='theme'?S.theme:c[k])===String(v)}">${l}</button>`).join('')}</div></div>`,num=(k,t,s,a,z)=>`<div class="row"><label for="n-${k}" style="flex:1 1 200px">${t}<small>${s}</small></label><input type="number" id="n-${k}" data-num="${k}" min="${a}" max="${z}" value="${c[k]}"></div>`;
 const NM={cpu:'CPU',ram:'Memory',net:'Network speed',ring:'Internet health ring',disk:'Disk',bat:'Battery'};
 const X={bar:`<h2>Look</h2><div class="looks">${[['value','Numbers only'],['label','Names'],['icon','Icons'],['bars','Small bars']].map(([v,t])=>`<button class="look" id="lk-${v}" data-set="look" data-v="${v}" aria-pressed="${c.look===v}"><span class="s">${['cpu','ram'].map(k=>item(k,v)).join('')}</span>${t}</button>`).join('')}</div><p class="dim">The top bar above changes as you choose.</p>
  <h2>Items</h2>${c.items.map((k,i)=>`<div class="row"><span id="l-it-${k}">${NM[k]}</span><span class="mv"><button class="ib" id="up-${k}" data-mv="${k}" data-d="-1" ${i?'':'disabled'} aria-label="Move ${NM[k]} earlier">${ic('up')}</button><button class="ib" id="dn-${k}" data-mv="${k}" data-d="1" ${i<c.items.length-1?'':'disabled'} aria-label="Move ${NM[k]} later">${ic('down')}</button></span><button class="sw" role="switch" id="it-${k}" data-it="${k}" aria-checked="${!!c.on[k]}" aria-labelledby="l-it-${k}"></button></div>`).join('')}
  <h2>Position and numbers</h2>${seg('pos','Position',[['left','Left'],['center','Centre'],['right','Right']])}${seg('unit','Speed units',[['bytes','KB/s, MB/s'],['bits','Kb/s, Mb/s'],['short','K/s, M/s']])}${seg('two','Network layout',[[true,'Two lines'],[false,'One line']])}${sw('arrows','Arrows next to network speeds')}${num('rows','Apps in hover lists','Hover CPU, memory or network in the top bar',1,20)}`,
 look:`<h2>Theme</h2>${seg('theme','Colours',[['system','Follow system'],['light','Light'],['dark','Dark']],'The window and the hover lists')}${seg('accent','Accent',[['Blue','Blue'],['Teal','Teal'],['Orange','Orange'],['Purple','Purple']])}<h2>Starting up</h2>${sw('login','Start at login','Shows Perch in the top bar every time you log in')}${seg('refresh','Update every',[[1,'1 s'],[2,'2 s'],[5,'5 s']])}`,
 rules:`<h2>Warnings</h2>${num('warn','Turn amber at','Percent of CPU or memory',1,100)}${num('bad','Turn red at','Percent of CPU or memory',1,100)}<h2>Forgotten apps</h2>${seg('days','Forgotten after',[[1,'1 day'],[2,'2 days'],[7,'7 days']],'With no window, no terminal and almost no CPU use')}<h2>Stopping apps</h2>${sw('confirm','Ask before stopping','The Stop button asks “Sure?” and waits for a second press')}<h2>Internet check</h2>${sw('probe','Check the connection','Sends a tiny request every 10 seconds. This is the only traffic Perch makes itself')}`,
 adv:`<h2>More details with your password</h2><p style="max-width:62ch">Some numbers are only readable by the administrator. Unlocking adds:</p>${props({'Drive health':'Wear, hours, lifetime writes','Processor power':'Watts in use','System processes':'Disk and network use'})}<div class="row"><span>${S.admin?'Unlocked until you close Perch':'Locked'}<small>Perch only reads these numbers. It never stops system processes.</small></span>${S.admin?`<button class="btn" data-relock>Lock</button>`:`<button class="btn go" data-unlock>Unlock…</button>`}</div>`};
 return `<div class="pref"><div class="seg" role="group" aria-label="Preferences sections">${[['bar','Top bar'],['look','Appearance'],['rules','Rules'],['adv','Advanced']].map(([v,t])=>`<button id="pt-${v}" data-ptab="${v}" aria-pressed="${S.tab===v}">${t}</button>`).join('')}</div>${X[S.tab]}</div>`}
};

/* shell */
function item(k,look){const m={cpu:'cpu',ram:'mem'}[k];if(!m)return'';const v=Math.round(cur(m)),l=lvl(m);return `<span class="bi" style="${look==='bars'?`color:${m==='cpu'?'#78aeed':'#dc8add'}`:''}">${look==='label'?`<small>${k.toUpperCase()}</small>`:look==='icon'?ic(m):look==='bars'?`<span class="vb"><b style="height:${v}%"></b></span>`:''}${look==='bars'?'':`<span class="${l?'lv-'+l:''}">${v}%</span>`}</span>`}
function bar(){const c=S.cfg;let e=$('#bar');if(!e){e=document.createElement('div');e.id='bar';e.setAttribute('aria-label','Perch in the top bar')}
 const z=$(`[data-zone=${c.pos}]`);if(e.parentNode!==z)c.pos==='right'?z.prepend(e):z.append(e);if(S.scene==='login'||S.scene==='off'){e.innerHTML=S.scene==='off'?'<button class="bi" data-bar="x"><small>CPU</small>— <small>RAM</small>—</button>':'';return}
 const h=c.items.filter(k=>c.on[k]).map(k=>{let x;if(k==='cpu'||k==='ram')x=item(k,c.look).replace(/^<span class="bi"[^>]*>|<\/span>$/g,'');else if(k==='ring')x='<span class="rg"></span>';else if(k==='net')x=`<span class="nets ${c.two?'':'one'}">${['down','up'].map(d=>`<span>${c.arrows?ic(d):''}<i style="font-style:normal;margin-inline-start:auto">${rate(H[d][N-1])}</i></span>`).join('')}</span>`;else{const n=k==='disk'?'disk':'bat',v=k==='disk'?'61%':'85%';x=(c.look==='label'?`<small>${n.toUpperCase()}</small>`:c.look==='value'?'':ic(n))+v}
  return `<button class="bi" id="b-${k}" data-bar="${k}" aria-haspopup="dialog" aria-expanded="${S.pop===k}" ${c.look==='bars'&&k!=='net'?`style="color:${k==='cpu'?'#78aeed':k==='ram'?'#dc8add':'#f2f2f2'}"`:''} aria-label="${NMS[k]}">${x}</button>`}).join('');keep(()=>e.innerHTML=h)}
const NMS={cpu:'CPU',ram:'Memory',net:'Network',ring:'Internet health: good',disk:'Disk',bat:'Battery'};
function pop(){const p=$('#pop'),k=S.pop;if(!k||!NMS[k]){p.hidden=true;return}const n=S.cfg.rows,f={cpu:'cpu',ram:'mem',net:'net',ring:'net',disk:'disk'}[k];
 keep(()=>{if(k==='bat')p.innerHTML=`<div class="ptop"><b>Battery</b><b>85%</b></div><p class="dim">About 4 h left. Health 89%, 392 cycles.</p>`;
 else{const rows=top(f,n).map(a=>`<div class="pr"><span class="lt" aria-hidden="true">${a.n[0]}</span><span>${a.n}</span><b>${b('app',a.id,f)}</b><span class="num">${stopBtn(a,'pop')}</span></div>`).join('');const h=`<div class="ptop"><b>${T[f]}</b><b>${b('res',f)}</b></div>${rows}`;
  p.innerHTML=f==='net'?`<div class="cols"><div>${h}</div><div><div class="ptop"><b>Internet health</b><b>Good</b></div><div class="scale"><span class="on" style="--k:var(--good)">${ic('ok')} Good</span><span style="--k:var(--warn)">Fair</span><span style="--k:var(--bad)">Poor</span></div>${props({Latency:'24 ms',Jitter:'4 ms','Packets lost':'0%',Route:'Direct','Wi-Fi':'Home, 82%'})}</div></div>`:h}});
 p.className=f==='net'?'wide':'';p.hidden=false;p.setAttribute('role','dialog');p.setAttribute('aria-label',NMS[k]);const r=$('#b-'+k)?.getBoundingClientRect();if(!r)return;p.style.top='38px';p.style.left=Math.max(8,Math.min(r.left+r.width/2-p.offsetWidth/2,innerWidth-p.offsetWidth-8))+'px'}
function keep(f){const id=document.activeElement?.id;f();if(id&&document.activeElement?.id!==id)document.getElementById(id)?.focus({preventScroll:true})}
function side(){const f=forgotten().length;keep(()=>$('#side').innerHTML=`<div class="brand"><svg viewBox="0 0 20 20" width="20" height="20" aria-hidden="true"><rect width="20" height="20" rx="5" fill="#17798a"/><path d="M3 14.500h14M5.500 11l3-4 3 3 3.500-5" fill="none" stroke="#fff" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round"/></svg><span>Perch</span></div>`+PAGES.map(p=>`${p==='cpu'?'<div class="gap"></div>':''}<button class="nv" id="nv-${p}" data-go="${p}" ${S.view===p?'aria-current="page"':''} aria-label="${T[p]}" ${RES[p]?`style="--k:var(--${p})"`:''}><span style="display:contents${RES[p]?`;color:var(--${p})`:''}">${ic(p)}</span><span>${T[p]}</span>${RES[p]?`<span class="v">${b('res',p)}</span>${cv(RES[p].g,p)}`:p==='apps'&&f?`<span class="tag" title="${f} forgotten apps">${f} forgotten</span>`:'<span></span>'}</button>`).join(''))}
function head(){const pr=S.view==='preferences';keep(()=>$('#head').innerHTML=`${pr?`<button class="ib" id="hb" data-back aria-label="Back">${ic('back')}</button>`:`<button class="ib" id="hs" data-side aria-label="Show or hide the sidebar">${ic('side')}</button>`}<h1>${T[S.view]}</h1>${S.view==='apps'?`<label class="srch">${ic('search')}<input id="q" type="search" placeholder="Search apps" aria-label="Search apps" value="${esc(S.q)}"></label>`:`<button class="ib" id="hq" data-find aria-label="Search apps">${ic('search')}</button>`}<button class="ib" id="hk" data-keys aria-label="Keyboard shortcuts"><kbd>?</kbd></button><button class="ib" id="hp" data-go="preferences" aria-label="Preferences">${ic('gear')}</button>`);
 const bn=$('#banner');bn.hidden=S.scene!=='login';bn.innerHTML='<span>Log out and back in to finish updating Perch in the top bar</span><button class="btn sm" data-logout>Log Out…</button>'}
function view(){if(S.scene==='off'&&S.view!=='preferences'){$('#view').innerHTML=`<div class="empty">${ic('plug')}<h2>Perch’s background service has stopped</h2><p class="dim">No numbers are coming in. Starting it again takes a second and changes nothing else.</p><button class="btn go" data-start>Start the service</button></div>`;return}
 const v=$('#view'),t=v.scrollTop;keep(()=>v.innerHTML=V[S.view]());v.scrollTop=t}
function all(){cc={};document.documentElement.dataset.theme=S.theme==='system'?'':S.theme;$('#theme2').value=S.theme;$('#scene').value=S.scene;$('#win').classList.toggle('noside',!S.side);side();head();view();bar();pop();paint()}
function go(p){if(!V[p])p='overview';if(S.view!=='preferences')S.prev=S.view;S.view=p;S.at=null;S.arm=null;$('#view').scrollTop=0;if(location.hash.slice(1)!==p)history.replaceState(null,'','#'+p);all()}
let tt;function toast(m){$('#toast').textContent=m;clearTimeout(tt);tt=setTimeout(()=>$('#toast').textContent='',3500)}
let at;function press(id,where){const now=performance.now(),A=S.arm;clearTimeout(at);
 if(S.cfg.confirm&&!(A&&A.id===id&&A.where===where&&now-A.t>500)){if(!(A&&A.id===id&&A.where===where))S.arm={id,where,t:now};at=setTimeout(()=>{S.arm=null;view();pop();paint()},3000);view();pop();paint();return}
 S.arm=null;const L=id==='all'?forgotten():APPS.filter(a=>a.id===id),i=S.list?.indexOf(id);L.forEach(a=>a.gone=true);if(S.sel===id)S.sel=null;toast(`Stopped ${L.length===1?L[0].n:L.length+' apps'}, ${mb(L.reduce((s,a)=>s+a.mem,0))} freed`);all();if(S.view==='apps'&&where!=='pop'){const n=S.list[Math.min(i,S.list.length-1)];document.getElementById('r-'+n)?.focus()}}
function dlg(h){const d=$('#dlg');d.innerHTML=h;d.showModal()}
const keys=()=>dlg(`<h2>Keyboard shortcuts</h2><dl class="keys">${[['Pages 1 to 8','Alt 1 … 8'],['Next or previous page','Ctrl Tab'],['Search apps','Ctrl F'],['Move in the list','↑ ↓'],['Show or hide processes','→ ←'],['Show details','Enter'],['Stop the selected app','Delete, twice'],['Sort by a column','Tab to it, Enter'],['Look back in time on a graph','← →'],['Show or hide the sidebar','F9'],['Preferences','Ctrl ,'],['This list','?'],['Close or go back','Esc']].map(([a,k])=>`<dt>${a}</dt><dd><kbd>${k}</kbd></dd>`).join('')}</dl><div class="acts"><button class="btn" data-close>Close</button></div>`);

/* events */
document.addEventListener('click',e=>{const t=e.target.closest('button,[data-row]');if(!t)return;const d=t.dataset;
 if(d.stop!==undefined){e.stopPropagation();press(+d.stop,d.where)}else if('stopall'in d)press('all','ap');
 else if('tw'in d){const i=+d.tw;S.open.has(i)?S.open.delete(i):S.open.add(i);view();paint()}
 else if(d.row!==undefined){S.sel=S.sel===+d.row?null:+d.row;view();paint();document.getElementById('r-'+d.row)?.focus()}
 else if(d.go)go(d.go);else if(d.apps){S.sort=[d.apps,-1];S.filter='all';go('apps')}else if('forgot'in d){S.filter='forgot';go('apps')}
 else if(d.by){S.by=d.by;view();paint()}else if(d.filter){S.filter=d.filter;S.sel=null;S.arm=null;view();paint()}else if(d.sort){S.sort=S.sort[0]===d.sort?[d.sort,-S.sort[1]]:[d.sort,d.sort==='n'?1:-1];view();paint()}
 else if(d.set){const v=d.v==='true'?true:d.v==='false'?false:isNaN(d.v)?d.v:+d.v;d.set==='theme'?S.theme=v:S.cfg[d.set]=v;if(d.set==='accent')document.documentElement.style.setProperty('--accent-fill',{Blue:'#1c68c4',Teal:'#17707f',Orange:'#b04400',Purple:'#7d3696'}[v]);all()}
 else if(d.sw){S.cfg[d.sw]=!S.cfg[d.sw];all()}else if(d.it){S.cfg.on[d.it]=!S.cfg.on[d.it];all()}
 else if(d.mv){const L=S.cfg.items,i=L.indexOf(d.mv),j=i+ +d.d;[L[i],L[j]]=[L[j],L[i]];const id=t.id;all();const x=document.getElementById(id);(x.disabled?document.getElementById((id.startsWith('up')?'dn-':'up-')+d.mv):x).focus()}
 else if(d.ptab){S.tab=d.ptab;all()}else if('back'in d)go(S.prev||'overview');else if('side'in d){S.side=!S.side;all()}
 else if('find'in d){go('apps');$('#q').focus()}else if('clear'in d){S.q='';all();$('#q').focus()}else if('keys'in d)keys();else if('close'in d)$('#dlg').close();
 else if('unlock'in d)dlg('<h2>GNOME asks for your password here</h2><p>The real app opens the system’s own password window. Perch never sees the password. The extra numbers stay until you close Perch.</p><div class="acts"><button class="btn" data-close>Cancel</button><button class="btn go" data-ok>Continue as if entered</button></div>');
 else if('ok'in d){S.admin=true;$('#dlg').close();all();toast('Unlocked until you close Perch')}else if('relock'in d){S.admin=false;all()}
 else if('logout'in d)dlg('<h2>GNOME’s log out window opens here</h2><p>It asks before closing your apps.</p><div class="acts"><button class="btn" data-close>Cancel</button><button class="btn go" data-in>Show after login</button></div>');
 else if('in'in d){$('#dlg').close();S.scene='ok';all()}else if('start'in d){S.scene='ok';all();toast('Service started')}
 else if(d.bar&&NMS[d.bar]){S.pop=null;go({cpu:'cpu',ram:'mem',net:'net',ring:'net',disk:'disk',bat:'bat'}[d.bar])}});
document.addEventListener('input',e=>{const t=e.target;if(t.id==='q'){S.q=t.value;view();paint()}else if(t.dataset.num&&t.value&&t.validity.valid){S.cfg[t.dataset.num]=+t.value;bar();pop();paint()}});
$('#scene').onchange=e=>{S.scene=e.target.value;M.mem=S.scene==='full'?[93,.6,90,96]:[56,.5,52,60];H.mem=H.mem.map((v,i)=>S.scene==='full'?58+36*Math.min(1,Math.max(0,(i-60)/60))+rnd():step('mem',56));APPS[0].mem=S.scene==='full'?6100:2540;APPS.forEach(a=>a.gone=false);S.view==='overview'?all():go('overview')};
$('#theme2').onchange=e=>{S.theme=e.target.value;all()};
let ot;const hov=(k,ms)=>{clearTimeout(ot);ot=setTimeout(()=>{if(S.pop!==k){S.pop=k;S.arm=null;bar();pop();paint()}},ms)};
$('#panel').addEventListener('pointerover',e=>{const t=e.target.closest('[data-bar]');if(t&&e.pointerType!=='touch')hov(t.dataset.bar,S.pop?60:180)});
$('#panel').addEventListener('pointerout',e=>{if(!e.relatedTarget?.closest?.('#bar,#pop'))hov(null,280)});
$('#pop').addEventListener('pointerover',()=>clearTimeout(ot));$('#pop').addEventListener('pointerleave',()=>hov(null,280));
const setAt=i=>{S.at=i;const l=$('#lanes');if(l){l.setAttribute('aria-valuenow',i??N-1);l.setAttribute('aria-valuetext',`${B.when()}: ${['cpu','mem','gpu','disk','net'].map(k=>T[k]+' '+RES[k].v()).join(', ')}`)}paint()};
$('#view').addEventListener('pointermove',e=>{const c=e.target.closest('.lanes canvas,canvas[data-time]');if(c){const r=c.getBoundingClientRect();setAt(Math.max(0,Math.min(N-1,Math.round((e.clientX-r.left)/r.width*(N-1)))))}else if(S.at!==null&&document.activeElement.id!=='lanes'&&!document.activeElement.matches('canvas'))setAt(null)});
$('#view').addEventListener('pointerleave',()=>S.at!==null&&setAt(null));$('#view').addEventListener('focusout',e=>{if(e.target.matches('#lanes,canvas'))setAt(null)});
document.addEventListener('keydown',e=>{const a=document.activeElement,typing=a.matches('input,select'),k=e.key;if($('#dlg').open)return;
 if(e.repeat&&(k==='Delete'||k==='Enter'&&a.dataset.stop)){e.preventDefault();return}
 if(e.altKey&&/^[1-8]$/.test(k)){e.preventDefault();go(PAGES[k-1]);$('#nv-'+PAGES[k-1])?.focus();return}
 if(e.ctrlKey&&k==='Tab'){e.preventDefault();go(PAGES[(PAGES.indexOf(S.view)+(e.shiftKey?-1:1)+8)%8]);return}
 if(e.ctrlKey&&k==='f'||k==='/'&&!typing){e.preventDefault();go('apps');$('#q').focus();return}
 if(e.ctrlKey&&k===','){e.preventDefault();go('preferences');return}if(k==='F9'){e.preventDefault();S.side=!S.side;all();return}if(k==='?'&&!typing){keys();return}
 if(k==='Escape'){if(S.pop){const p=S.pop;S.pop=null;bar();pop();$('#b-'+p)?.focus()}else if(a.id==='q'){S.q='';view();paint();$('#q').value='';$('[data-row]')?.focus()}else if(S.sel!==null){S.sel=null;view();paint()}else if(S.view==='preferences')go(S.prev||'overview');return}
 if(a.dataset.bar&&(k==='ArrowLeft'||k==='ArrowRight')){const L=$$('#bar button');L[(L.indexOf(a)+(k==='ArrowRight'?1:-1)+L.length)%L.length].focus();return}
 if(a.dataset.bar&&k==='ArrowDown'){e.preventDefault();S.pop=a.dataset.bar;bar();pop();paint();$('#pop button')?.focus();return}
 if(a.closest('#pop')&&/^Arrow(Up|Down)$/.test(k)){e.preventDefault();const L=$$('#pop button');L[(L.indexOf(a)+(k==='ArrowDown'?1:-1)+L.length)%L.length]?.focus();return}
 if(a.closest('#side')&&/^Arrow(Up|Down)$/.test(k)){e.preventDefault();const L=$$('.nv');L[(L.indexOf(a)+(k==='ArrowDown'?1:-1)+L.length)%L.length].focus();return}
 if((a.id==='lanes'||a.matches('canvas'))&&/^Arrow(Left|Right)$|^Home$|^End$/.test(k)){e.preventDefault();const s=e.shiftKey?10:1;setAt(k==='Home'?0:k==='End'?N-1:Math.max(0,Math.min(N-1,(S.at??N-1)+(k==='ArrowLeft'?-s:s))));return}
 if(a.id==='q'&&k==='ArrowDown'){e.preventDefault();$('[data-row]')?.focus();return}
 if(a.dataset.row!==undefined){const id=+a.dataset.row,i=S.list.indexOf(id),to=n=>{e.preventDefault();const j=S.list[Math.max(0,Math.min(S.list.length-1,n))];if(S.sel!==null){S.sel=j;view();paint()}else $$('[data-row]').forEach(r=>r.tabIndex=r.dataset.row==j?0:-1);const r=document.getElementById('r-'+j);r.focus();r.scrollIntoView({block:'nearest'})};
  if(k==='ArrowDown')to(i+1);else if(k==='ArrowUp')i?to(i-1):$('#q').focus();else if(k==='Home')to(0);else if(k==='End')to(S.list.length-1);
  else if(k==='ArrowRight'||k==='ArrowLeft'){if(APPS.find(x=>x.id===id).kids.length)k==='ArrowRight'?S.open.add(id):S.open.delete(id);view();paint()}
  else if(k==='Enter'||k===' '){e.preventDefault();S.sel=S.sel===id?null:id;view();paint()}
  else if(k==='Delete'){const x=APPS.find(x=>x.id===id);x.prot?toast(`${x.n} cannot be stopped: ${x.prot}`):press(id,'ap')}}});
addEventListener('hashchange',()=>go(location.hash.slice(1)));addEventListener('resize',paint);matchMedia('(prefers-color-scheme:dark)').addEventListener('change',all);
$('#tray').innerHTML=ic('net')+ic('bat');const tick=()=>{$('#clock').textContent=new Date().toLocaleString('en-GB',{weekday:'short',hour:'2-digit',minute:'2-digit'})};tick();
setInterval(()=>{tick();if(S.scene==='off')return;for(const k in H){H[k].push(step(k,H[k][N-1]));H[k].shift()}APPS.forEach(a=>{for(const f of ['cpu','disk','net'])if(a[f])a[f]=Math.max(.01,a[f]*(1+(rnd()-.5)*.24))});bar();paint()},2000);
document.fonts?.ready.then(paint);go(location.hash.slice(1)||'overview');
}
