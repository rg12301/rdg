//! The value readout of an interactive chart (docs section 308): what it reads, written as
//! attributes, and the style and script that draw it.

use rdg_chart::scene::{Item, Role, Scene};
use rdg_render_core::theme::Theme;

/// `data-name` and `data-value` of the group of marks whose first item is `i`, from its
/// first named mark. A name said again without its value (a journey step's card, after its
/// dot) takes the value too.
pub(crate) fn mark_attrs(scene: &Scene, i: usize) -> Vec<(&'static str, String)> {
    let named = |it: &&Item| it.role == Role::Mark && it.name.is_some();
    let group = |it: &&Item| (it.datum, it.series) == (scene.items[i].datum, scene.items[i].series);
    let Some(name) = scene.items[i..].iter().take_while(group).find(named).and_then(|it| it.name.as_ref()) else { return Vec::new() };
    let (who, mut value) = name.parts();
    if value.is_empty() {
        let same = scene.items.iter().filter(|it| it.datum == scene.items[i].datum).filter(named).filter_map(|it| it.name.as_ref()).map(|n| n.parts());
        value = same.filter(|p| p.0 == who).map(|p| p.1).find(|v| !v.is_empty()).unwrap_or_default();
    }
    [("data-name", who), ("data-value", value)].into_iter().filter(|a| !a.1.is_empty()).map(|(k, v)| (k, v.to_string())).collect()
}

/// The style and script of the readout, in the theme's own canvas and text colours. `ring`:
/// with the marks' focus ring, which highlight's style has already.
pub(crate) fn effects(theme: &Theme, ring: bool) -> (String, String) {
    let css = format!("{STYLE}{}", if ring { RING } else { "" });
    let css = css.replace("%b", &theme.canvas.background).replace("%m", &theme.text.muted).replace("%t", &theme.text.primary);
    (css, format!("{PANEL}{MARKS}{POINTING}"))
}

const STYLE: &str = "\
#@@ .rdg-box{fill:%b;stroke:%m}\
#@@ .rdg-tip text{fill:%t;font-size:12px}\
#@@ .rdg-tip .rdg-value{font-size:13px;font-weight:bold;font-variant-numeric:tabular-nums}\
#@@ .rdg-tip .rdg-muted{fill:%m}";

const RING: &str = "\
#@@ .rdg-mark:focus:not(:focus-visible){outline:none}\
#@@ .rdg-mark:focus-visible{outline:2px solid %t;outline-offset:2px}";

// Drawn here, no bytes in the file: `T`, the last layer, takes no pointer and holds the
// panel (`P`, `w` by `h`, drawn at scale `z` so it keeps its size on screen). `key` names
// what it shows, so moving over it only moves the panel.
// The `<title>`s go, or the browser would show its own tooltip too.
const PANEL: &str = "\
var T=mk(R,'g',{class:'rdg-tip','pointer-events':'none','aria-hidden':'true'}),P=mk(T,'g',{}),\
VW=R.viewBox.baseVal.width,VH=R.viewBox.baseVal.height,key='',w,h,z,touch=false,box,max=Math.max,min=Math.min,\
hide=()=>{key=P.textContent=''},\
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
// `own` finds the named mark `e` belongs to. `put` tries above, right, left and below what
// the panel stands by (the pointer, or the mark's box for keyboard focus), further out in
// steps, for a place inside the view that covers none of the mark (`hides` samples the
// mark's shapes); with none it stays near, over the mark.
const MARKS: &str = "\
var M=A('.rdg-mark,.rdg-label'),kids=x=>Array.from(x.querySelectorAll('rect,path,circle,polygon,polyline,line,text')),\
own=x=>{var d=x.dataset,l=M.filter(m=>(m.dataset.name||m.dataset.value)&&m.dataset.datum==d.datum);return l.indexOf(x)<0?l.find(m=>m.dataset.series==d.series)||l[0]:x},\
paints=x=>{var l=kids(x).filter(s=>s.localName!='text'),of=a=>l.map(s=>s.getAttribute(a)).filter(c=>c&&c!='none'),f=of('fill');return f.length?f.slice(0,1).concat(f.slice(1).filter(c=>c.slice(0,4)=='url(').slice(0,1)):of('stroke').slice(0,1)},\
hides=(x,y,W,H,l)=>l.some(s=>{var b=s.getBBox(),r=s.getAttribute('stroke-width')/2,fill=s.getAttribute('fill')!='none',i,j,q;\
if(x>b.x+b.width+r||x+W<b.x-r||y>b.y+b.height+r||y+H<b.y-r)return false;if(!s.isPointInFill)return true;\
for(i=0;i<9;i++)for(j=0;j<5;j++){q=new DOMPoint(x+W*i/8,y+H*j/4);if(fill&&s.isPointInFill(q)||s.isPointInStroke(q))return true}return false}),\
put=(b,l)=>{fit();var W=w*z,H=h*z,x=keep((b[0]+b[2]-W)/2,W,VW),y=keep((b[1]+b[3]-H)/2,H,VH),near,at,d;\
for(d=12*z;d<=96*z&&!at;d+=12*z)[[x,b[1]-d-H],[b[2]+d,y],[b[0]-d-W,y],[x,b[3]+d]].forEach(p=>{if(!at&&p[0]>3.9&&p[1]>3.9&&p[0]+W<VW-3.9&&p[1]+H<VH-3.9){near=near||p;if(!hides(p[0],p[1],W,H,l))at=p}});\
at=at||near||[x,y];move(at[0],at[1])},\
mark=(m,b,l)=>{var d=m.dataset,k='m'+M.indexOf(m);if(key!=k){open(k);var f=R.dataset.lights=='series'?paints(m):[],x=f.length?26:10,y=20,W=0;\
(d.value?[[d.value,'rdg-value']]:[]).concat(d.name?wrap(d.name).map(s=>[s,d.value?'rdg-muted':'']):[]).forEach(r=>{W=max(W,wide(text(r[0],x,y,r[1])));y+=17});swatch(f,20);size(x+W+10,y-7)}put(b,l);return true},\
point=(e,p)=>{var m=e&&own(e);return m&&mark(m,[p.x,p.y,p.x,p.y],kids(m).concat(e==m?[]:kids(e)))},\
focus=t=>{var e=pick(t),m=e&&own(e),b=m&&m.getBBox();return m&&mark(m,[b.x,b.y,b.x+b.width,b.y+b.height],kids(m))};";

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
