//! The value readout of an interactive chart and the guide of a line or area chart (docs
//! section 308): what they read, written as attributes, and the style and script that draw
//! them.

use rdg_chart::scene::{Guide, Item, Role, Scene, num};
use rdg_render_core::theme::Theme;

/// `data-name` and `data-value` of the group of marks whose first item is `i`, from its
/// first named mark. A name said again without its value (a journey step's card, after its
/// dot) takes the value too. A chart with a guide reads that instead.
pub(crate) fn mark_attrs(scene: &Scene, i: usize) -> Vec<(&'static str, String)> {
    let named = |it: &&Item| it.role == Role::Mark && it.name.is_some();
    let group = |it: &&Item| (it.datum, it.series) == (scene.items[i].datum, scene.items[i].series);
    let Some(name) = scene.items[i..].iter().take_while(group).find(named).and_then(|it| it.name.as_ref()).filter(|_| scene.guide.is_none()) else { return Vec::new() };
    let (who, mut value) = name.parts();
    if value.is_empty() {
        let same = scene.items.iter().filter(|it| it.datum == scene.items[i].datum).filter(named).filter_map(|it| it.name.as_ref()).map(|n| n.parts());
        value = same.filter(|p| p.0 == who).map(|p| p.1).find(|v| !v.is_empty()).unwrap_or_default();
    }
    [("data-name", who), ("data-value", value)].into_iter().filter(|a| !a.1.is_empty()).map(|(k, v)| (k, v.to_string())).collect()
}

/// `data-guide`, its fields separated by `|`: the plot's left, top, width and height; the
/// x px of the stops; the stops' labels, a field each; for each series its name, its
/// colour, its y px and its values (`-` where it has none); a stack's totals. Numbers and
/// formatted values hold no space, so a list of them is one field. In the texts `%` and
/// `|` are percent-encoded.
pub(crate) fn guide_attr(g: &Guide) -> String {
    fn text(s: &str) -> String {
        s.replace('%', "%25").replace('|', "%7C")
    }
    let list = |values: Vec<String>| values.join(" ");
    let (x, y, w, h) = g.plot;
    let mut fields = vec![list([x, y, w, h].map(num).to_vec()), list(g.stops.iter().map(|s| num(s.0)).collect())];
    fields.extend(g.stops.iter().map(|s| text(&s.1)));
    for s in &g.series {
        let each = |f: fn(&(f64, String)) -> String| list(s.values.iter().map(|v| v.as_ref().map_or("-".into(), f)).collect());
        fields.extend([text(&s.name), s.color.clone(), each(|v| num(v.0)), each(|v| text(&v.1))]);
    }
    fields.extend(g.totals.clone().map(list));
    fields.join("|")
}

/// The style and script of the readout, in the theme's own canvas and text colours; with a
/// `guide`, of that instead of the marks' panels. `ring`: with the marks' focus ring, which
/// highlight's style has already.
pub(crate) fn effects(theme: &Theme, guide: bool, ring: bool) -> (String, String) {
    let (style, script) = if guide { (GUIDE_STYLE, GUIDE) } else { ("", MARKS) };
    let css = format!("{STYLE}{style}{}", if ring { RING } else { "" });
    let css = css.replace("%b", &theme.canvas.background).replace("%m", &theme.text.muted).replace("%t", &theme.text.primary);
    (css, format!("{PANEL}{script}{POINTING}"))
}

const STYLE: &str = "\
#@@ .rdg-box{fill:%b;stroke:%m}\
#@@ .rdg-tip text{fill:%t;font-size:12px}\
#@@ .rdg-tip .rdg-value{font-size:13px;font-weight:bold;font-variant-numeric:tabular-nums}\
#@@ .rdg-tip .rdg-muted{fill:%m}";

const GUIDE_STYLE: &str = "\
#@@ .rdg-plot:focus:not(:focus-visible){outline:none}\
#@@ .rdg-plot:focus-visible{outline:2px solid %t}\
#@@ .rdg-tip .rdg-own{font-weight:bold}\
#@@ .rdg-row{fill:%t;fill-opacity:.1}\
#@@ .rdg-tip line{stroke:%m;shape-rendering:crispEdges}\
#@@ .rdg-tip .rdg-halo{stroke:%b;stroke-width:3}\
#@@ .rdg-tip circle{stroke:%b;stroke-width:2}\
#@@.rdg-focus .rdg-dim{opacity:.35}";

const RING: &str = "\
#@@ .rdg-mark:focus:not(:focus-visible){outline:none}\
#@@ .rdg-mark:focus-visible{outline:2px solid %t;outline-offset:2px}";

// Drawn here, no bytes in the file: `T`, the last layer, takes no pointer and holds the
// guide's line and dots (`Q`) and the panel (`P`, `w` by `h`, drawn at scale `z` so it keeps
// its size on screen). `key` names what they show, so moving over it only moves the panel.
// The `<title>`s go, or the browser would show its own tooltip too.
const PANEL: &str = "\
var T=mk(R,'g',{class:'rdg-tip','pointer-events':'none','aria-hidden':'true'}),Q=mk(T,'g',{}),P=mk(T,'g',{}),\
VW=R.viewBox.baseVal.width,VH=R.viewBox.baseVal.height,key='',w,h,z,touch=false,box,max=Math.max,min=Math.min,\
hide=()=>{key=P.textContent=Q.textContent=''},\
open=k=>{hide();key=k;box=mk(P,'rect',{class:'rdg-box',rx:6})},\
size=(a,b)=>{w=a;h=b;box.setAttribute('width',w);box.setAttribute('height',h)},\
text=(s,x,y,c)=>{var t=mk(P,'text',{x:x,y:y,class:c});t.textContent=s;return t},wide=t=>t.getComputedTextLength(),\
swatch=(f,y)=>f.forEach(c=>mk(P,'rect',{x:10,y:y-10,width:10,height:10,rx:2,fill:c})),\
wrap=s=>s.split(' ').reduce((l,x)=>{var n=l.length-1;if(l[n]&&(l[n]+' '+x).length>40)l.push(x);else l[n]=l[n]?l[n]+' '+x:x;return l},['']),\
fit=()=>{var m=T.getScreenCTM();z=min(4,max(1,m?1/m.a:1),(VW-8)/w,(VH-8)/h)},\
keep=(v,n,N)=>max(4,min(v,N-n-4)),\
move=(x,y)=>P.setAttribute('transform','translate('+x+' '+y+') scale('+z+')'),\
pick=t=>{var x=t.closest?t.closest('.rdg-mark,.rdg-label,.rdg-hit'):null;return x&&R.contains(x)?x:null};\
A('title').forEach(t=>t.remove());";

// `point` answers the pointer at `p` over `e` (a mark, its label or hit shape, or nothing),
// `focus` the keyboard on `t`; each says whether it showed something.
//
// `own` finds the named mark `e` belongs to. `round` looks for the panel's place round a box
// `b`: on rings 12 to 60 px out it tries above, right, left, below and the four corners, then
// slides along the ring's sides, and takes the first place in the view that covers nothing. What
// it can cover (`S`, found once by `clears`) is every named mark and every text of the chart; a
// line that leads to a label, a grid and an area's fill are no loss. Each has a cost (`s.c`): the
// mark itself is never covered; what it is read against (`beside`: a cell's row and column, with
// cells of no data; else the nearest mark on each side, of any series and of its own, and the
// data before and after it, all with their labels) only when nothing else will do; its own label
// next to nothing, as the panel says the same. With no clear place it takes the least share
// covered times distance, a slide only for a fifth less, and stays within 36 px, where the
// panel still reads as the mark's: a clear place further off wins only over a loss worth it
// (`o[2]>1`), and one that covers something only over covering what the mark is read against.
// `put` looks round the pointer, then round the mark's box; a heatmap's cell, a mark under 24 px
// and keyboard focus use the box alone. That place, `home`, is found once a mark, and what lies
// at each point of a 4 px grid (`hit`, kept in `G`) once a chart, so a move of the pointer only
// adds numbers. Texts, rectangles and shapes too small for the grid count by their boxes (`B`).
const MARKS: &str = "\
var M=A('.rdg-mark,.rdg-label'),X=A('text').filter(s=>!s.closest('.rdg-mark,.rdg-label')),S,B,G,C,g,home,kids=x=>Array.from(x.querySelectorAll('rect,path,circle,polygon,polyline,line,text')),\
own=x=>{var d=x.dataset,l=M.filter(m=>(m.dataset.name||m.dataset.value)&&m.dataset.datum==d.datum);return l.indexOf(x)<0?l.find(m=>m.dataset.series==d.series)||l[0]:x},\
paints=x=>{var l=kids(x).filter(s=>s.localName!='text'),of=a=>l.map(s=>s.getAttribute(a)).filter(c=>c&&c!='none'),f=of('fill');return f.length?f.slice(0,1).concat(f.slice(1).filter(c=>c.slice(0,4)=='url(').slice(0,1)):of('stroke').slice(0,1)},\
clears=()=>{g=4*z;C=Math.ceil(VW/g)+2;G=[];S=[];var add=(s,o)=>{var b=s.getBBox(),r=s.getAttribute('stroke-width')/2,W=b.width+2*r,H=b.height+2*r;S.push({s:s,o:o,x:b.x-r,y:b.y-r,X:b.x-r+W,Y:b.y-r+H,a:1/W/H,f:s.getAttribute('fill')=='none',b:/text|rect/.test(s.localName)||min(W,H)<3*g})};\
M.forEach(x=>{var e=x.dataset,k=x.matches('.rdg-mark');if(!k||e.name||e.value||e.row)kids(x).forEach(s=>{if(k||s.localName!='line'&&s.getAttribute('fill')!='none')add(s,x)})});X.forEach(s=>add(s))},\
hit=(i,j)=>{var n=j*C+i,x=i*g,y=j*g,q;if(!G[n]){q=new DOMPoint(x,y);G[n]=S.filter(s=>!s.b&&x>s.x&&x<s.X&&y>s.y&&y<s.Y&&(s.s.localName=='circle'?Math.hypot(x-(s.x+s.X)/2,y-(s.y+s.Y)/2)<(s.X-s.x)/2:s.s.isPointInFill(q)||s.f&&s.s.isPointInStroke(q)))}return G[n]},\
covers=(x,y,W,H,most)=>{var c=0,s,a,b,i,j;for(s of B)if((a=min(x+W,s.X)-max(x,s.x))>0&&(b=min(y+H,s.Y)-max(y,s.y))>0){if(s.c>1e5)return 1e7;c+=a*b*s.a*s.c;if(c>=most)return c}\
for(j=Math.ceil(y/g-1);j<=(y+H)/g+1;j++)for(i=Math.ceil(x/g-1);i<=(x+W)/g+1;i++)for(s of hit(i,j)){if(s.c>1e5)return 1e7;c+=g*g*s.a*s.c;if(c>=most)return c}return c},\
frame=m=>{var b=m.getBBox();return[b.x,b.y,b.x+b.width,b.y+b.height]},\
beside=m=>{var d=m.dataset,B=frame(m),n=[],q=[d.datum,d.datum-1+'',+d.datum+1+''];\
M.forEach(x=>{var e=x.dataset,b=frame(x),g=[0,1].map(i=>max(B[i],b[i])-min(B[i+2],b[i+2])),i=g[0]<-1?1:0,k=i*2+(b[i]>B[i]);if(x!=m&&(e.name||e.value)&&g[i]>=-1&&g[1-i]<-1)[k,e.series==d.series?k+4:k].forEach(k=>{if(!n[k]||g[i]<n[k][0])n[k]=[g[i],e.datum]})});\
n.forEach(v=>q.push(v[1]));return x=>{var e=x.dataset;return d.row?e.row==d.row||e.col==d.col:q.indexOf(e.datum)>=0}},\
round=b=>{var W=w*z,H=h*z,x=keep((b[0]+b[2]-W)/2,W,VW),y=keep((b[1]+b[3]-H)/2,H,VH),o=[x,y,1/0],d,k,u,v,L,R,\
go=(X,Y)=>{if(o[2]&&X>3.9&&Y>3.9&&X+W<VW-3.9&&Y+H<VH-3.9){var D=Math.hypot(max(0,b[0]-X-W,X-b[2]),max(0,b[1]-Y-H,Y-b[3]))/z,n=D>36?o[2]>1e3?40:1e-9:.8*o[2],c;if(D<=(o[2]>1?60:36)&&(c=D*covers(X,Y,W,H,n/D))<n)o=[X,Y,c]}};\
for(d=12*z;d<=60*z&&o[2];d+=12*z){u=b[1]-d-H;v=b[3]+d;L=b[0]-d-W;R=b[2]+d;go(x,u);go(R,y);go(L,y);go(x,v);go(R,u);go(L,u);go(R,v);go(L,v);\
for(k=4*z;k<max(R-L,v-u)&&o[2];k+=4*z)[k,-k].forEach(k=>{if(x+k>L&&x+k<R){go(x+k,u);go(x+k,v)}if(y+k>u&&y+k<v){go(R,y+k);go(L,y+k)}})}return o},\
put=(b,m,e)=>{var o=z,f=frame(m),r;fit();if(e==m&&max(f[2]-f[0],f[3]-f[1])<24*z)b=0;if(!S||o!=z){clears();B=0}\
if(!B){home=0;r=beside(m);S.forEach(s=>{var x=s.o;s.c=x==m||x==e?1e7:!x?1:x.dataset.datum==m.dataset.datum&&x.matches('.rdg-label')?.01:r(x)?1e4:1});B=S.filter(s=>s.b).sort((a,b)=>b.c-a.c)}\
o=b?round(b):[0,0,1/0];if(o[2]){home=home||round(f);if(!b||home[2]<o[2])o=home}move(o[0],o[1])},\
mark=(m,b,e)=>{var d=m.dataset,k='m'+M.indexOf(m)+' '+M.indexOf(e);if(key!=k){open(k);B=0;var f=R.dataset.lights=='series'?paints(m):[],x=f.length?26:10,y=20,W=0;\
(d.value?[[d.value,'rdg-value']]:[]).concat(d.name?wrap(d.name).map(s=>[s,d.value?'rdg-muted':'']):[]).forEach(r=>{W=max(W,wide(text(r[0],x,y,r[1])));y+=17});swatch(f,20);size(x+W+10,y-7)}put(b,m,e);return true},\
point=(e,p)=>{var m=e&&own(e);return m&&mark(m,m.dataset.row?0:[p.x,p.y,p.x,p.y],e)},\
focus=t=>{var e=pick(t),m=e&&own(e);return m&&mark(m,0,m)};";

// `D` is `data-guide` read. Anywhere in the plot, or on a mark, `guide` snaps to the nearest
// stop `I`, puts a dot on each series there and lists them top to bottom, the row of the
// pointed series `s` marked; the panel stands beside the line and the pointer. The plot's
// rectangle `F`, under every mark, is the plot's one tab stop, a slider for screen readers.
const GUIDE: &str = "\
var f=R.getAttribute('data-guide').split('|'),n=f[1].split(' ').length,u=decodeURIComponent,I=0,D={b:f[0].split(' ').map(Number),x:f[1].split(' '),l:f.slice(2,2+n).map(u),s:[]};\
for(f=f.slice(2+n);f.length>1;f=f.slice(4))D.s.push({n:u(f[0]),c:f[1],y:f[2].split(' '),v:f[3].split(' ').map(u)});if(f.length)D.t=f[0].split(' ');\
var F=mk(R,'rect',{class:'rdg-plot',x:D.b[0],y:D.b[1],width:D.b[2],height:D.b[3],fill:'transparent',tabindex:0,role:'slider','aria-label':'Values along the x axis','aria-valuemin':1,'aria-valuemax':n}),\
rows=i=>D.s.map((s,j)=>({j:j,n:s.n,c:s.c,y:s.y[i],v:s.v[i]})).filter(r=>r.y!='-').sort((a,b)=>a.y-b.y||b.j-a.j).concat(D.t?{n:'Total',v:D.t[i]}:[]),\
say=(i,l)=>{F.setAttribute('aria-valuenow',i+1);F.setAttribute('aria-valuetext',D.l[i]+': '+l.map(r=>r.n?r.n+' '+r.v:r.v).join(', '))},\
guide=(i,s,px,py)=>{var X=+D.x[i],k='g'+i+'|'+s,W=0,H,V=0,y=20,x=D.s.length>1?26:10,l,r,b=D.b;I=i;\
if(key!=k){open(k);l=rows(i);say(i,l);['rdg-halo',''].forEach(c=>mk(Q,'line',{x1:X,y1:b[1],x2:X,y2:b[1]+b[3],class:c}));\
wrap(D.l[i]).forEach(t=>{W=max(W,wide(text(t,10,y,'rdg-muted'))+10-x);y+=17});y+=2;\
l.forEach(r=>{if(r.c)mk(Q,'circle',{cx:X,cy:r.y,r:4.5,fill:r.c,class:s!=null&&r.j!=s?'rdg-dim':''});else{r.r=mk(P,'line',{x1:10,x2:10,y1:y-11,y2:y-11});y+=5}\
if(r.me=s!=null&&r.j==s)r.b=mk(P,'rect',{class:'rdg-row',x:4,y:y-13.5,height:18,rx:3});if(r.c&&x>10)swatch([r.c],y);r.a=y;r.t=text(r.v,x,y,'rdg-value');V=max(V,wide(r.t));y+=18});\
l.forEach(r=>{r.t.setAttribute('x',x+V);r.t.setAttribute('text-anchor','end');W=max(W,V+(r.n?8+wide(text(r.n,x+V+8,r.a,r.me?'rdg-own':'rdg-muted')):0))});\
size(x+W+10,y-8);l.forEach(r=>{if(r.r)r.r.setAttribute('x2',w-10);if(r.b)r.b.setAttribute('width',w-8)})}\
fit();W=w*z;H=h*z;if(px==null)px=X;r=max(X,px)+12*z;l=min(X,px)-12*z-W;move(keep(r+W>b[0]+b[2]&&l>=4?l:r,W,VW),keep(py==null?b[1]+8*z:py-H/2,H,VH));return true},\
series=e=>e?e.dataset.series:null,\
point=(e,p)=>{var b=D.b,i=0;if(!e&&(p.x<b[0]||p.x>b[0]+b[2]||p.y<b[1]||p.y>b[1]+b[3]))return false;D.x.forEach((x,j)=>{if(Math.abs(x-p.x)<Math.abs(D.x[i]-p.x))i=j});return guide(i,series(e),p.x,p.y)},\
focus=t=>{var e=pick(t);return(e||t==F)&&guide(I,series(e))};\
R.insertBefore(F,Array.from(R.children).find(x=>x.localName=='rect').nextSibling);say(0,rows(0));\
R.addEventListener('keydown',v=>{var e=pick(v.target),i={ArrowLeft:I-1,ArrowRight:I+1,Home:0,End:n-1}[v.key];\
if(i==null||v.altKey||v.ctrlKey||v.metaKey||v.shiftKey||!e&&v.target!=F)return;v.preventDefault();guide(max(0,min(n-1,i)),series(e))});";

// A finger's tap answers as a click; its scrolling does not.
const POINTING: &str = "\
var at=v=>{var c=T.getScreenCTM();if(c&&!point(pick(v.target),new DOMPoint(v.clientX,v.clientY).matrixTransform(c.inverse())))hide()};\
R.addEventListener('pointerdown',v=>{touch=v.pointerType=='touch'});\
R.addEventListener('pointermove',v=>{if(v.pointerType!='touch')at(v)});\
R.addEventListener('pointerleave',v=>{if(v.pointerType!='touch')hide()});\
R.addEventListener('click',v=>{if(touch)at(v)});\
R.addEventListener('focusin',v=>{if(v.target.matches(':focus-visible'))focus(v.target)});\
R.addEventListener('focusout',hide);\
document.addEventListener('pointerdown',v=>{if(!R.contains(v.target))hide()});\
document.addEventListener('keydown',v=>{if(v.key=='Escape')hide()});";
