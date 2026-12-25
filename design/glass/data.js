// Sample data and small helpers. Every total is the sum of the apps, so cards and tables agree.
const $=(s,r=document)=>r.querySelector(s),$$=(s,r=document)=>[...r.querySelectorAll(s)];
const PATH={cpu:'M4.5 4.5h7v7h-7zM6.5 2v2.5M9.5 2v2.5M6.5 11.5V14M9.5 11.5V14M2 6.5h2.5M2 9.5h2.5M11.5 6.5H14M11.5 9.5H14',mem:'M1.5 5h13v6h-13zM4.5 7v2M8 7v2M11.5 7v2M3.5 11v2M8 11v2M12.5 11v2',disk:'M3 2.5h10v11H3zM5.5 10.5h5M8 4.5a1.8 1.8 0 1 0 .01 0',net:'M5 13V3M2.5 5.5 5 3l2.5 2.5M11 3v10M8.5 10.5 11 13l2.5-2.5',bat:'M1.5 5h11v6h-11zM14.5 7v2M4 7.2v1.6M6.5 7.2v1.6',gpu:'M1.5 4h13v7h-13zM4 11v2M7 11v2M8 7.5a1.8 1.8 0 1 0 3.6 0 1.8 1.8 0 1 0-3.6 0',gear:'M2 4.5h7M12.5 4.5H14M2 11.5h1.5M7 11.5h7M10.7 6.3a1.8 1.8 0 1 0-.01 0M5.2 13.3a1.8 1.8 0 1 0-.01 0',search:'M7 11.5a4.5 4.5 0 1 0-.01 0M10.5 10.5 14 14',cup:'M3 6h8v4a3.5 3.5 0 0 1-3.5 3.5h-1A3.5 3.5 0 0 1 3 10zM11 7h1.2a1.8 1.8 0 0 1 0 3.6H11M5.5 1.8v2M8.5 1.8v2',down:'M8 2.5v11M3.5 9 8 13.5 12.5 9',up:'M8 13.5v-11M3.5 7 8 2.5 12.5 7',chev:'M4 6l4 4 4-4',right:'M6 4l4 4-4 4',left:'M10 4 6 8l4 4',x:'M4 4l8 8M12 4l-8 8',lock:'M4 7.5h8v6H4zM5.5 7.5V5a2.5 2.5 0 0 1 5 0v2.5',plus:'M8 3v10M3 8h10',rocket:'M8 13.5V6M4.5 9.5 8 6l3.5 3.5M3 2.8h10',grid:'M2.5 2.5h4.5v4.5H2.5zM9 2.5h4.5v4.5H9zM2.5 9h4.5v4.5H2.5zM9 9h4.5v4.5H9z',edit:'M3 13l.8-3L10.5 3.3l2.2 2.2L6 12.2z',wide:'M2 8h12M5 5 2 8l3 3M11 5l3 3-3 3',temp:'M6.5 9.3V3.5a1.5 1.5 0 0 1 3 0v5.8a3 3 0 1 1-3 0z',home:'M2.5 7.5 8 2.8l5.5 4.7M4 6.5v7h8v-7',clock:'M8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12zM8 4.8V8l2.3 1.5',port:'M2.5 8h7M7 5.5 9.5 8 7 10.5M8 2.5h5.5v11H8',pulse:'M1.5 8.5h3l2-5 3 9 2-4h3',laptop:'M3.5 3.5h9v6.5h-9zM1.5 12.5h13',sun:'M8 10.8a2.8 2.8 0 1 0 0-5.6 2.8 2.8 0 0 0 0 5.6zM8 1.5v1.3M8 13.2v1.3M1.5 8h1.3M13.2 8h1.3M3.400 3.400l.9.9M11.700 11.700l.9.9M3.400 12.6l.9-.9M11.700 4.3l.9-.9',chip:'M8 2.5 13.5 5.5v5L8 13.5l-5.5-3v-5zM2.5 5.5 8 8.5l5.5-3M8 8.5v5',list:'M2.5 3.5h11M2.5 8h11M2.5 12.5h11'};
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

const N=121,RANGES={live:['5 min',2.5],hour:['1 hour',30],half:['12 hours',360]};
let seed=11;const rnd=()=>(seed=seed*16807%2147483647)/2147483647;
const SYS={temp:[52,1.2,44,82],drive:[41,.4,38,47],btemp:[31,.2,29,36],wifi:[45,.6,40,55],bat:[9.4,1.2,6,22],up:[.35,.2,.02,3],write:[.5,.4,0,8]};for(let i=0;i<12;i++)SYS['t'+i]=[10+i*7%22,8,0,100];
const walk=(v,[m,j,lo,hi],burst=.03)=>{v+=(m-v)*.22+(rnd()-.5)*2*j;if(rnd()<burst)v+=m*2.2;return Math.max(lo,Math.min(hi,v))};
const GPU={0:2.1,1:.8,5:.4,7:2.4,8:.3};APPS.forEach(a=>a.gpu=GPU[a.id]||0);
const appSpec=(a,f)=>f==='mem'?[a.mem,a.mem*.012,0,99999]:[a[f],a[f]*.35,0,a[f]*7];
const D={};for(const [r,[,sec]] of Object.entries(RANGES)){const d=D[r]={sec,end:Date.now(),sys:{},app:{}};for(const k in SYS){let v=SYS[k][0];d.sys[k]=Array.from({length:N},()=>v=walk(v,SYS[k]))}
 for(const a of APPS){d.app[a.id]={};for(const f of ['cpu','mem','gpu','disk','net']){let v=a[f];d.app[a.id][f]=Array.from({length:N},(_,i)=>{v=walk(v,appSpec(a,f),f==='mem'?0:.035);return (N-1-i)*sec/60>a.age?0:v})}}}
const sum=(d,f)=>Array.from({length:N},(_,i)=>APPS.reduce((s,a)=>s+d.app[a.id][f][i],f==='mem'?450:0));
const mb=v=>v>=1000?`${(v/1000).toFixed(1)} GB`:`${Math.round(v)} MB`,pc=v=>`${v<10?v.toFixed(1):Math.round(v)}%`,rate=v=>v<.0005?'0':v<1?`${Math.round(v*1000)} KB/s`:`${v.toFixed(1)} MB/s`;
const span=m=>m<60?`${m} min`:m<D1?`${Math.floor(m/60)} h`:`${Math.floor(m/D1)} days`;
const FACTS={cpu:{Model:'Example Core i5',Cores:'10 (12 threads)',Speed:'1.4 of 4.7 GHz',Cache:'12 MB',Load:'1.2, 1.4, 1.1','Virtual machines':'Supported'},mem:{Installed:'16 GB DDR5',Speed:'5200 MT/s',Slots:'1 of 2 used',Swap:'0.4 of 12.2 GB'},gpu:{Model:'Example UHD Graphics',Speed:'300 of 1250 MHz',Memory:'480 MB, shared',Driver:'i915','Video decoding':'2%'},disk:{Drive:'Example NVMe 512 GB',Health:'Good',Temperature:'41 °C','Written since start':'60 GB',Type:'NVMe, not removable'},net:{Connection:'Wi-Fi, Home',Signal:'82%',Latency:'24 ms',Jitter:'4 ms','Packets lost':'0%',Route:'Direct, no VPN','Used today':'3.1 GB'},temp:{Processor:'52 °C',Drive:'41 °C','Wi-Fi card':'45 °C',Battery:'31 °C',Fan:'2400 rpm'},bat:{State:'In use, not charging','Time left':'About 4 h','Charge cycles':'392',Voltage:'12.6 V',Temperature:'31 °C',Type:'Lithium polymer'}};
