import {readFileSync,writeFileSync} from 'node:fs';
const [header,...raw]=readFileSync('residuals.csv','utf8').trim().split('\n').map(s=>s.split(','));
const rows=raw.map(cols=>Object.fromEntries(header.map((key,i)=>[key,Number.isFinite(+cols[i])?+cols[i]:cols[i]])));
const pick=(scene,ms,from,to)=>rows.filter(r=>r.scenario===scene && r.cadence_ms===ms && r.index>=from && r.index<=to);
const navy='#142c40',muted='#526574',teal='#00756e',clay='#b74e2c',light='#dbe4e9';
let out='<svg xmlns="http://www.w3.org/2000/svg" width="1300" height="890" viewBox="0 0 1300 890" role="img" aria-labelledby="title desc"><title id="title">MIDI clock residuals at 48 kHz</title><desc id="desc">The offset-only smoother converges to 0.144, 1.44 or 14.4 frames of error depending on anchor cadence. Tracking the clock slope removes the lag after settling. A rate reversal temporarily increases error.</desc><rect width="100%" height="100%" fill="#f4f7f9"/><g font-family="DejaVu Sans,Arial,sans-serif">';
const text=(x,y,value,size=15,color=navy,weight=400,anchor='start')=>out+='<text x="'+x+'" y="'+y+'" text-anchor="'+anchor+'" font-size="'+size+'" fill="'+color+'" font-weight="'+weight+'">'+value+'</text>';
const line=(x1,y1,x2,y2,color=light,w=1,dash='')=>out+='<path d="M'+x1+' '+y1+'L'+x2+' '+y2+'" fill="none" stroke="'+color+'" stroke-width="'+w+'" stroke-dasharray="'+dash+'"/>';
const panel=(x,y,w,h)=>out+='<rect x="'+x+'" y="'+y+'" width="'+w+'" height="'+h+'" rx="14" fill="white" stroke="#dce5ea"/>';
function chart(data,x,y,w,h,lo,hi,yticks,xticks){
 const first=data[0].index,last=data.at(-1).index;
 const X=i=>x+w*(i-first)/(last-first),Y=v=>y+h*(hi-v)/(hi-lo);
 for(const t of yticks){line(x,Y(t),x+w,Y(t),t===0?'#9baeb8':light);text(x-10,Y(t)+5,t,13,muted,400,'end');}
 for(const t of xticks){line(X(t),y+h,X(t),y+h+5);text(X(t),y+h+23,t,13,muted,400,'middle');}
 for(const [key,col] of [['legacy_frames',clay],['tracked_frames',teal]]){
  const d=data.map((row,i)=>(i?'L':'M')+X(row.index).toFixed(2)+' '+Y(row[key]).toFixed(2)).join('');
  out+='<path d="'+d+'" fill="none" stroke="'+col+'" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>';
 }
}
text(46,47,'R11   /   MIDI CLOCKS',15,teal,700);
text(46,87,'How often do the clocks need to agree?',33,navy,700);
text(46,121,'Residual error in frames after each observation at 48 kHz. Positive values place events late.',17,muted);
line(835,48,868,48,clay,4);text(878,53,'Offset only',15);
line(1008,48,1041,48,teal,4);text(1051,53,'Offset and rate',15);
for(const [i,ms] of [10,100,1000].entries()){
 const x=42+i*410, scale=10**i;
 panel(x,148,394,316);
 text(x+23,184,ms===1000?'1 s anchors':ms+' ms anchors',20,navy,700);
 text(x+23,208,'Device runs 100 ppm fast',14,muted);
 chart(pick('fast',ms,0,24),x+65,230,300,145,-.008*scale,.16*scale,[0,.05*scale,.1*scale,.15*scale].map(x=>+x.toFixed(3)),[0,6,12,18,24]);
 text(x+23,439,'Offset-only lag after settling',14,muted);
 text(x+366,439,String(+(0.144*scale).toFixed(3))+' fr',20,clay,700,'end');
}
panel(42,483,599,288);panel(658,483,599,288);
text(65,520,'Direction reversal',20,navy,700);
text(65,545,'At observation 100, drift flips from +100 to −100 ppm.',15,muted);
chart(pick('reverse',100,94,124),108,565,500,147,-1.65,1.65,[-1.5,-.75,0,.75,1.5],[94,100,106,112,118,124]);
text(682,520,'Noisy 100 ms observations',20,navy,700);
text(682,545,'Observations 40 and 41 are missing. Timestamp jitter is ±10 μs.',15,muted);
chart(pick('noise',100,31,61),721,565,500,147,-.5,2.75,[-.5,0,1,2,2.5],[31,37,43,49,55,61]);
text(45,810,'Horizontal axis shows observation number. Each panel has its own vertical scale. The lower panels use 100 ms cadence.',15,muted);
text(45,842,'Synthetic paired timestamps, before queue rounding and late-event clamping. These observations do not measure physical audio drift.',15,muted);
out+='</g></svg>\n';
writeFileSync("clock-residuals.svg",out);
