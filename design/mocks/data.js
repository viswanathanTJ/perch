// Sample data and small helpers shared by the five designs.
const $=(s,r=document)=>r.querySelector(s),$$=(s,r=document)=>[...r.querySelectorAll(s)];
const PATH={cpu:'M4.5 4.5h7v7h-7zM6.5 2v2.5M9.5 2v2.5M6.5 11.5V14M9.5 11.5V14M2 6.5h2.5M2 9.5h2.5M11.5 6.5H14M11.5 9.5H14',mem:'M1.5 5h13v6h-13zM4.5 7v2M8 7v2M11.5 7v2M3.5 11v2M8 11v2M12.5 11v2',disk:'M3 2.5h10v11H3zM5.5 10.5h5M8 4.5a1.8 1.8 0 1 0 .01 0',net:'M5 13V3M2.5 5.5 5 3l2.5 2.5M11 3v10M8.5 10.5 11 13l2.5-2.5',bat:'M1.5 5h11v6h-11zM14.5 7v2M4 7.2v1.6M6.5 7.2v1.6',gpu:'M1.5 4h13v7h-13zM4 11v2M7 11v2M8 7.5a1.8 1.8 0 1 0 3.6 0 1.8 1.8 0 1 0-3.6 0',gear:'M2 4.5h7M12.5 4.5H14M2 11.5h1.5M7 11.5h7M10.7 6.3a1.8 1.8 0 1 0-.01 0M5.2 13.3a1.8 1.8 0 1 0-.01 0',search:'M7 11.5a4.5 4.5 0 1 0-.01 0M10.5 10.5 14 14',cup:'M3 6h8v4a3.5 3.5 0 0 1-3.5 3.5h-1A3.5 3.5 0 0 1 3 10zM11 7h1.2a1.8 1.8 0 0 1 0 3.6H11M5.5 1.8v2M8.5 1.8v2',down:'M8 2.5v11M3.5 9 8 13.5 12.5 9',up:'M8 13.5v-11M3.5 7 8 2.5 12.5 7',chev:'M4 6l4 4 4-4',right:'M6 4l4 4-4 4',left:'M10 4 6 8l4 4',x:'M4 4l8 8M12 4l-8 8',lock:'M4 7.5h8v6H4zM5.5 7.5V5a2.5 2.5 0 0 1 5 0v2.5',plus:'M8 3v10M3 8h10',rocket:'M8 13.5V6M4.5 9.5 8 6l3.5 3.5M3 2.8h10',grid:'M2.5 2.5h4.5v4.5H2.5zM9 2.5h4.5v4.5H9zM2.5 9h4.5v4.5H2.5zM9 9h4.5v4.5H9z',edit:'M3 13l.8-3L10.5 3.3l2.2 2.2L6 12.2z',wide:'M2 8h12M5 5 2 8l3 3M11 5l3 3-3 3',temp:'M6.5 9.3V3.5a1.5 1.5 0 0 1 3 0v5.8a3 3 0 1 1-3 0z',list:'M2.5 3.5h11M2.5 8h11M2.5 12.5h11'};
$('#icons').innerHTML=Object.entries(PATH).map(([k,d])=>`<symbol id="i-${k}" viewBox="0 0 16 16"><path d="${d}"/></symbol>`).join('');
const ic=n=>`<svg class="i" aria-hidden="true"><use href="#i-${n}"/></svg>`;
const esc=s=>String(s).replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));
const H1=60,D1=1440;
// name, processes, cpu %, MB, disk MB/s, net MB/s, minutes running, minutes since used, command, folder, port, why it cannot stop
const APPS=[
['Chrome',39,4.1,2540,.12,1.42,310,0,'/opt/google/chrome/chrome','~'],
['VS Code',14,2.2,1310,.34,.02,305,2,'/usr/share/code/code ~/shop','~/shop'],
['Dev server',7,.1,1180,0,0,2*D1+90,2*D1,'node src/server.js','~/shop/api',3000],
['cargo (perch-build)',4,6.2,860,.9,0,6,0,'podman run perch-build cargo test','~/perch'],
['Slack',8,.6,720,.01,.03,302,14,'/usr/lib/slack/slack','~'],
['Firefox',11,.4,640,.02,.24,190,31,'/usr/lib/firefox/firefox','~'],
['Python notebook',2,0,540,0,0,6*D1+200,6*D1,'python -m jupyter lab','~/notes',8888],
['GNOME Shell',3,1.7,460,0,0,552,0,'/usr/bin/gnome-shell','/',null,'part of the desktop'],
['Spotify',5,.9,390,0,.11,128,5,'/usr/share/spotify/spotify','~'],
['System services',62,.5,380,0,0,552,0,'systemd','/',null,'a system process'],
['Old test watcher',3,0,310,0,0,3*D1+45,3*D1,'vitest --watch','~/shop/web',5173],
['Virus scanner',4,.8,240,0,0,552,0,'scanner','/',null,'a system process'],
['PostgreSQL',9,.1,210,.05,0,552,40,'postgres','/var/lib',5432,'on your protected list'],
['Terminal',5,.2,118,0,0,548,0,'/usr/bin/ptyxis','~'],
['Files',1,0,92,0,0,240,75,'/usr/bin/nautilus','~'],
['Text Editor',1,0,74,0,0,61,50,'/usr/bin/gnome-text-editor','~']
].map(([n,p,cpu,mem,disk,net,age,idle,cmd,cwd,port,prot],id)=>({id,n,p,cpu,mem,disk,net,age,idle,cmd,cwd,port,prot,unused:idle>=D1}));
const START=[['Slack',1,'720 MB','Opens in the background'],['Spotify',0,'390 MB','Opens a window'],['Perch',1,'5 MB','Top bar and this window'],['Syncthing',1,'48 MB','File sync'],['Update notifier',1,'22 MB','Ubuntu'],['Bluetooth tray',0,'18 MB','Ubuntu'],['Chat client',1,'510 MB','Not opened for 3 weeks']].map(([n,on,mem,note],i)=>({i,n,on:!!on,mem,note}));
const INST=[['Chrome','Deb',412,0],['VS Code','Deb',398,0],['Slack','Snap',610,0],['Firefox','Snap',284,0],['Spotify','Snap',340,0],['LibreOffice','Deb',890,12],['GIMP','Flatpak',1240,64],['Chat client','Deb',520,21],['Blender','Flatpak',1720,140],['Text Editor','Deb',9,0],['Files','Deb',12,0],['VLC','Deb',160,33],['Docker Desktop','Deb',2100,95]].map(([n,kind,size,seen],i)=>({i,n,kind,size,seen}));
const N=150,H={};let seed=7;const rnd=()=>(seed=seed*16807%2147483647)/2147483647;
const M={cpu:[12,5,3,70],mem:[66,.3,20,97],gpu:[5,3,0,40],disk:[1.6,1.6,0,22],net:[2.1,1.6,.02,14],up:[.3,.25,.01,3],bat:[9.4,1.2,6,22],temp:[52,1,45,80]};for(let i=0;i<12;i++)M['t'+i]=[8+i*7%26,9,0,100];
const step=(k,v)=>{const [m,j,lo,hi]=M[k];v+=(m-v)*.18+(rnd()-.5)*2*j;if(/cpu|gpu|disk|net/.test(k)&&rnd()<.03)v+=m*2.5;return Math.max(lo,Math.min(hi,v))};
for(const k in M){let v=M[k][0];H[k]=Array.from({length:N},()=>v=step(k,v))}
const cur=k=>H[k][N-1],pc=v=>`${v<10?v.toFixed(1):Math.round(v)}%`,mb=v=>v>=1000?`${(v/1000).toFixed(1)} GB`:`${Math.round(v)} MB`,rate=v=>v<1?`${(v*1000).toFixed(v<.1?1:0)} KB/s`:`${v.toFixed(1)} MB/s`;
const span=m=>m<H1?`${m} min`:m<D1?`${Math.floor(m/60)} h`:`${Math.floor(m/D1)} ${m<2*D1?'day':'days'}`;
const NAME={cpu:'CPU',mem:'Memory',gpu:'GPU',disk:'Disk',net:'Network',bat:'Battery',age:'Age'};
const VAL={cpu:()=>pc(cur('cpu')),mem:()=>pc(cur('mem')),gpu:()=>pc(cur('gpu')),disk:()=>rate(cur('disk')),net:()=>rate(cur('net')),up:()=>rate(cur('up')),bat:()=>'85%',temp:()=>`${Math.round(cur('temp'))} °C`,watts:()=>`${cur('bat').toFixed(1)} W`};
const NOTE={cpu:'12 threads, up to 4.7 GHz',mem:'10.5 of 15.9 GB',gpu:'300 of 1250 MHz',disk:'181 GB free of 464 GB',net:'Internet is good, 24 ms',bat:'About 4 h left, health 89%'};
const FACTS={cpu:{Model:'Example Core i5',Cores:'10, 12 threads',Now:'1.4 of 4.7 GHz',Cache:'12 MB'},mem:{Installed:'16 GB DDR5',Speed:'5200 MT/s',Slots:'1 of 2 used',Swap:'0.4 of 12.2 GB'},gpu:{Model:'Example UHD Graphics',Memory:'480 MB, shared',Driver:'i915'},disk:{Drive:'NVMe 512 GB',Free:'181 GB',Temperature:'41 °C','Written since start':'60 GB'},net:{'Wi-Fi':'Home, 82%',Latency:'24 ms','Packets lost':'0%',Route:'Direct, no VPN'},bat:{Health:'89% of new',Cycles:'392','Full charge':'40.3 of 45.1 Wh',Temperature:'31 °C'}};
const fmt=(a,f)=>f==='cpu'?pc(a.cpu):f==='mem'?mb(a.mem):f==='age'?span(a.age):f==='port'?(a.port||''):a[f]?rate(a[f]):'0';
