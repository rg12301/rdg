//! The interactive structure of an SVG (docs section 300): ids and layers the effects
//! hang on, tooltips, and the scoped style and script of the highlight. Only called when
//! some effect is on; with every effect off the renderer writes none of it.

use std::collections::HashSet;

use anyhow::Result;
use petgraph::stable_graph::{EdgeIndex, NodeIndex};
use quick_xml::events::{BytesText, Event};

use rdg_graph::CompiledGraph;
use rdg_render_core::theme::Theme;
use rdg_render_core::typography::parse_inline_spans;

use crate::W;

/// The root id: `rdg-` and an FNV-1a hash of the title and the node ids, so it is the
/// same on every render and two diagrams on one page do not share their rules.
pub(crate) fn root_id(compiled: &CompiledGraph) -> String {
    let mut h: u32 = 0x811c_9dc5;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
    };
    eat(compiled.title.as_deref().unwrap_or("").as_bytes());
    for n in compiled.graph.node_indices() {
        eat(&[0]);
        eat(compiled.graph[n].id.as_bytes());
    }
    format!("rdg-{h:08x}")
}

/// Text as read aloud or shown in a tooltip: inline formatting dropped, one line.
pub(crate) fn plain(s: &str) -> String {
    let text: String = parse_inline_spans(s).into_iter().map(|span| span.text).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An arrow's two ends as the author wrote them (a reversed edge runs backwards in the graph).
pub(crate) fn user_ends(compiled: &CompiledGraph, e: EdgeIndex) -> Option<(NodeIndex, NodeIndex)> {
    let (s, t) = compiled.graph.edge_endpoints(e)?;
    Some(if compiled.graph[e].reversed { (t, s) } else { (s, t) })
}

/// `data-edge` of an arrow's label or badge: the arrow, and the arrows it speaks for. A
/// set's members share one label and one badge; a label said once for a fan of arrows
/// with the same text from (or into) one node speaks for every folded one.
pub(crate) fn owners(compiled: &CompiledGraph, e: EdgeIndex, drawn: &[EdgeIndex], folded: Option<&HashSet<EdgeIndex>>) -> String {
    let ed = &compiled.graph[e];
    let text = |x: EdgeIndex| compiled.graph[x].label.as_deref().map(str::trim).filter(|l| !l.is_empty());
    let speaks_for = |o: EdgeIndex| match (ed.set, compiled.graph[o].set) {
        (Some(a), Some(b)) => a == b,
        (None, None) => folded.is_some_and(|f| f.contains(&o)) && text(o).is_some() && text(o) == text(e) && {
            let (a, b) = (user_ends(compiled, e), user_ends(compiled, o));
            a.zip(b).is_some_and(|((s1, t1), (s2, t2))| s1 == s2 || t1 == t2)
        },
        _ => false,
    };
    let mut ids: Vec<usize> = drawn.iter().copied().filter(|&o| o == e || speaks_for(o)).map(EdgeIndex::index).collect();
    ids.sort_unstable();
    ids.iter().map(|k| format!("e{k}")).collect::<Vec<_>>().join(" ")
}

/// The steps of the drawn arrows, each once, in the order their badges read (docs
/// section 303): by number, a branch after its trunk (`16`, `16a`, `16b`, `17`). The
/// members of a set carry one step, so they are one step here.
pub(crate) fn step_order<'a>(compiled: &'a CompiledGraph, drawn: &[EdgeIndex]) -> Vec<&'a str> {
    // Runs of digits compare as numbers, the rest as text; a shorter label that is the
    // start of a longer one comes first.
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Run<'s> {
        Number(u64),
        Text(&'s str),
    }
    let runs = |s: &'a str| {
        let mut out = Vec::new();
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            let digit = c.is_ascii_digit();
            let end = rest.find(|ch: char| ch.is_ascii_digit() != digit).unwrap_or(rest.len());
            let (run, tail) = rest.split_at(end);
            // A step label is at most 6 characters, so a run of digits fits.
            out.push(if digit { Run::Number(run.parse().unwrap_or(u64::MAX)) } else { Run::Text(run) });
            rest = tail;
        }
        out
    };
    let mut steps: Vec<&str> = drawn.iter().filter_map(|&e| compiled.graph[e].step.as_deref()).collect();
    steps.sort_by_cached_key(|s| runs(s));
    steps.dedup();
    steps
}

/// The root's interactive attributes (docs sections 300 and 303): its id when any effect
/// is on, the document roles when the structure is written, and the step order.
pub(crate) fn root_attrs(attrs: &mut Vec<(&str, String)>, root: Option<&str>, on: bool, steps: &[&str]) {
    attrs.extend(root.map(|id| ("id", id.to_string())));
    if on {
        attrs.extend([("class", "rdg".into()), ("role", "graphics-document".into()), ("aria-roledescription", "diagram".into())]);
    }
    if !steps.is_empty() {
        attrs.push(("data-steps", steps.join(" ")));
    }
}

/// The style (and, with highlight or steps, the scripts) of the effects that are on,
/// every rule scoped by the root id (docs sections 300 to 303). No fetches, no `eval`;
/// the ring takes the theme's text colour, so it shows on light and dark canvases alike.
/// The step control's colours: the canvas (`bg`, drawn at 0.92) for the pill, the muted
/// text colour for its border, the badge colour for the buttons, the text colour for the count.
pub(crate) fn write_effects(w: &mut W, root: &str, theme: &Theme, bg: &str, highlight: bool, flow: bool, steps: bool) -> Result<()> {
    if !(highlight || flow || steps) {
        return Ok(());
    }
    let mut css = String::new();
    if highlight {
        css.push_str(&STYLE.replace("%%", &theme.text.primary));
    }
    if highlight || steps {
        css.push_str(RAISE);
    }
    if flow {
        css.push_str(FLOW);
    }
    if steps {
        css.push_str(&format!("#@@{{--rdg-cbg:{bg};--rdg-cline:{};--rdg-cbtn:{};--rdg-ctxt:{}}}", theme.text.muted, theme.badge.fill, theme.text.primary));
        css.push_str(STEPS_STYLE);
        // Highlight's style already eases the same opacities.
        if !highlight {
            css.push_str(STEPS_EASE);
        }
    }
    let style = format!("<style>{}</style>", css.replace("@@", root));
    w.write_event(Event::Text(BytesText::from_escaped(style)))?;
    let mut js = String::new();
    if highlight {
        js.push_str(SCRIPT);
    }
    if steps {
        js.push_str(STEPS_SCRIPT);
    }
    if !js.is_empty() {
        let script = format!("<script><![CDATA[{}]]></script>", js.replace("@@", root));
        w.write_event(Event::Text(BytesText::from_escaped(script)))?;
    }
    Ok(())
}

/// The flow properties of a dashed stroke (docs section 302): its anchored dash phase
/// `--o` (omitted at 0, rounded as its `stroke-dashoffset`) and `--p`, one period of its `dash` pattern, negative when the
/// arrow's head is at the path's start, so the dashes march towards the head.
pub(crate) fn flow_style(dash: &str, offset: Option<f64>, forward: bool) -> Option<String> {
    let marks: Vec<f64> = dash.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    // An odd list repeats to make an even one.
    let period = marks.iter().sum::<f64>() * if marks.len() % 2 == 1 { 2.0 } else { 1.0 };
    if period <= 0.0 {
        return None;
    }
    let p = if forward { period } else { -period };
    let num = |v: String| v.trim_end_matches('0').trim_end_matches('.').to_string();
    let p = num(format!("{p:.2}"));
    Some(match offset {
        Some(o) => format!("--o:{};--p:{p}", num(crate::f1(o))),
        None => format!("--p:{p}"),
    })
}

// Script tier: `.rdg-focus` on the root fades what is not `.rdg-on`; an arrow fades path
// by path, so a shared trunk stroke lit by another member stays while the rest of its
// arrow fades. CSS tier (scripts stripped, CSS kept): `.rdg-js` is missing, so hovering
// a node or arrow fades the rest.
const STYLE: &str = "\
#@@ :is(.rdg-node,.rdg-edge,.rdg-legend-item,.rdg-group-title):focus:not(:focus-visible){outline:none}\
#@@ :is(.rdg-node,.rdg-edge,.rdg-legend-item,.rdg-group-title):focus-visible{outline:2px solid %%;outline-offset:2px}\
#@@.rdg-js :is(.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-dot,.rdg-legend-item,.rdg-group-title){cursor:pointer}\
#@@.rdg-focus :is(.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note):not(.rdg-on),#@@.rdg-focus .rdg-edge:not(.rdg-on) path:not(.rdg-on){opacity:.18}\
#@@.rdg-focus :is(.rdg-frames,.rdg-groups:not(:has(.rdg-on))),#@@.rdg-focus .rdg-groups:has(.rdg-on) .rdg-group:not(.rdg-on),#@@.rdg-focus .rdg-legend>:not(.rdg-on){opacity:.5}\
#@@:not(.rdg-js):has(:is(.rdg-node,.rdg-edge):is(:hover,:focus)) :is(.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note):not(:hover,:focus){opacity:.18}\
@media (prefers-reduced-motion:no-preference){#@@ :is(.rdg-node,.rdg-edge path,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-frames,.rdg-groups,.rdg-group,.rdg-legend>*){transition:opacity .15s}}";

// A lit item raised by a `<use>` copy (`.rdg-up`) paints nothing itself, so a
// translucent fill is not laid twice; it keeps its pointer events. The rule is scoped by
// the root id, which the copy (a clone in its own shadow tree) has no ancestor of, so the
// copy is drawn as at rest. Fill and stroke opacity, not `opacity`: that one eases, and
// the original would blink back in when the copy goes.
const RAISE: &str = "#@@ .rdg-up,#@@ .rdg-up *{fill-opacity:0;stroke-opacity:0}";

// Flow: dashes march one period per 0.8 s from each stroke's anchored phase (`--o`)
// towards its head (`--p` carries the direction). CSS only, so it plays in `<img>` too.
const FLOW: &str = "\
@media (prefers-reduced-motion:no-preference){#@@ .rdg-flow{animation:@@-flow .8s linear infinite}}\
@keyframes @@-flow{from{stroke-dashoffset:calc(var(--o,0)*1px)}to{stroke-dashoffset:calc((var(--o,0) - var(--p))*1px)}}";

// Hover or focus shows an item's neighbourhood; click, Enter or Space pins it; a click
// on the pinned item or the background, or Esc, clears. A legend row lights its nodes or
// arrows, a group title its members, their arrows and the nodes those reach, a stroke a
// bus shares (`data-edges`) or its dot every member. A node drawn in parts (a sequence
// participant's lifeline, bars and box) lights whole, with the notes over it. Arrows and
// lifelines get wide invisible hit paths here (no bytes in the file; painted by
// attributes, which `<use>` copies keep, not by the style), and `<use>` copies in a top
// layer raise what is lit, in paint order, over anything dimmed that covers it.
const SCRIPT: &str = "\
(function(){var S=document.currentScript,R=S?S.closest('.rdg'):document.getElementById('@@');if(!R)return;\
function go(){var W=R.namespaceURI,A=s=>Array.from(R.querySelectorAll(s)),N={},E={},T=document.createElementNS(W,'g'),P=null,H=null,on=[],k=0,ids=s=>s?s.split(' '):[],G=x=>document.getElementById(R.id+'-'+x),B=(a,b)=>a.compareDocumentPosition(b)&2?1:-1;\
R.classList.add('rdg-js');T.setAttribute('class','rdg-top');T.setAttribute('pointer-events','none');R.appendChild(T);\
A('.rdg-node').forEach(n=>{(N[n.dataset.id]=N[n.dataset.id]||[]).push(n)});\
A('.rdg-edge').forEach(g=>{E[g.dataset.edge]=g;Array.from(g.querySelectorAll('path')).forEach(p=>{var h=document.createElementNS(W,'path'),a=['d',p.getAttribute('d'),'class','rdg-hit','fill','none','stroke','transparent','stroke-width','12','pointer-events','stroke'];for(var i=0;i<a.length;i+=2)h.setAttribute(a[i],a[i+1]);if(p.dataset.edges)h.dataset.edges=p.dataset.edges;g.appendChild(h)})});\
A('.rdg-lifeline').forEach(l=>{var h=l.cloneNode();h.removeAttribute('class');h.removeAttribute('stroke-dasharray');h.setAttribute('stroke','transparent');h.setAttribute('stroke-width','12');l.parentNode.appendChild(h)});\
function clear(){R.classList.remove('rdg-focus');on.forEach(x=>x.classList.remove('rdg-on','rdg-up'));on=[];T.textContent=''}\
function show(el){clear();var es=[],ns=[],lit=[],up=[],c=el.classList,d=el.dataset,end=e=>{var g=E[e];if(g){es.push(e);ns.push(g.dataset.from,g.dataset.to)}},has=s=>ids(s).some(e=>es.indexOf(e)>=0),touch=x=>{ns.push(x);for(var e in E)if(E[e].dataset.from==x||E[e].dataset.to==x)end(e)};\
if(c.contains('rdg-node'))touch(d.id);\
else if(c.contains('rdg-group-title')){ids(d.nodes).forEach(n=>{var x=G(n);if(x)touch(x.dataset.id)});lit=ids(d.groups).map(G).concat(el)}\
else if(c.contains('rdg-legend-item')){for(var n in N)if(d.category&&N[n][0].dataset.category==d.category)ns.push(n);for(var e in E)if(d.style&&E[e].dataset.style==d.style)es.push(e);lit=[el]}\
else ids(d.edges||d.edge).forEach(end);\
R.classList.add('rdg-focus');lit.forEach(x=>{if(x){x.classList.add('rdg-on');on.push(x)}});\
[es.map(e=>E[e]),A('.rdg-edge path[data-edges]:not(.rdg-hit)').filter(p=>has(p.dataset.edges)&&es.indexOf(p.parentNode.dataset.edge)<0),A('.rdg-dot').filter(d=>has(d.dataset.edges)),[].concat(...ns.map(n=>N[n]||[])),A('.rdg-note').filter(x=>ids(x.dataset.over).some(n=>ns.indexOf(n)>=0)),A('.rdg-label,.rdg-badge').filter(l=>has(l.dataset.edge))].forEach(l=>l.forEach(x=>{if(x&&on.indexOf(x)<0&&up.indexOf(x)<0)up.push(x)}));\
up.sort(B).forEach(x=>{x.classList.add('rdg-on','rdg-up');on.push(x);if(!x.id)x.id=R.id+'-r'+k++;var u=document.createElementNS(W,'use');u.setAttribute('href','#'+x.id);T.appendChild(u)})}\
var pick=t=>{var x=t.closest?t.closest('[data-edges],.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-legend-item,.rdg-group-title'):null;return x&&R.contains(x)?x:null},pin=x=>{P=x;x?show(x):clear()};\
R.addEventListener('mouseover',v=>{var x=pick(v.target);if(x!=H){H=x;if(!P)x?show(x):clear()}});\
R.addEventListener('mouseleave',()=>{H=null;if(!P)clear()});\
R.addEventListener('click',v=>{var x=pick(v.target);pin(x&&x!=P?x:null)});\
R.addEventListener('focusin',v=>{var x=pick(v.target);if(x&&!P)show(x)});\
R.addEventListener('focusout',()=>{if(!P)clear()});\
R.addEventListener('keydown',v=>{var x=pick(v.target);if(v.key=='Escape')pin(null);else if(x&&(v.key=='Enter'||v.key==' ')){v.preventDefault();pin(x!=P?x:null);if(!P)show(x)}})}\
document.readyState=='loading'?document.addEventListener('DOMContentLoaded',go):go()})();";

// Steps: `.rdg-step` on the root fades everything but the step's own items (`.rdg-now`)
// and, at half strength, earlier steps' (`.rdg-past`). The control's colours come from
// the custom properties on the root.
const STEPS_STYLE: &str = "\
#@@.rdg-step :is(.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-edge path){opacity:.18}\
#@@.rdg-step :is(.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-edge path).rdg-past{opacity:.5}\
#@@.rdg-step :is(.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-edge path).rdg-now{opacity:1}\
#@@.rdg-step :is(.rdg-frames,.rdg-groups,.rdg-legend>*){opacity:.5}\
#@@:focus,#@@ .rdg-btn:focus:not(:focus-visible){outline:none}\
#@@ .rdg-btn:focus-visible{outline:2px solid var(--rdg-ctxt)}\
#@@ .rdg-ctl>rect{fill:var(--rdg-cbg);fill-opacity:.92;stroke:var(--rdg-cline)}\
#@@ .rdg-btn{cursor:pointer}\
#@@ .rdg-btn rect{fill:transparent}\
#@@ .rdg-btn path{fill:var(--rdg-cbtn)}\
#@@ .rdg-btn[aria-disabled=true]{opacity:.35;cursor:default}\
#@@ .rdg-ctl text{fill:var(--rdg-ctxt);font-size:12px;font-variant-numeric:tabular-nums}";

const STEPS_EASE: &str = "\
@media (prefers-reduced-motion:no-preference){#@@ :is(.rdg-node,.rdg-edge path,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-frames,.rdg-groups,.rdg-legend>*){transition:opacity .15s}}";

// The steps in `data-steps` order; step k lights its arrows (strokes, labels, badges,
// dots, and the shared strokes of a bus they ride), their ends (every part of each) and
// the notes over those, earlier steps at half strength, and raises the step's own items
// with `<use>` copies, in paint order. A control (drawn here, no bytes in the file) sits
// at the first free spot that covers no node, label, badge, title or legend: the top
// corners, then along the top edge, then the bottom corners (a tall diagram opens at its
// top): prev, play/pause, next and "k / n". Arrow keys, Home and End
// step; Esc or a click on the background goes back to the resting picture; a badge
// (or its raised copy) jumps to its step. While a step shows, capture listeners keep hover, focus, clicks and
// pins from the highlight; entering or leaving clears the highlight's state through the
// events it already answers (Esc, pointer leaving), sent untrusted so these listeners let
// them pass.
const STEPS_SCRIPT: &str = "\
(function(){var S=document.currentScript,R=S?S.closest('.rdg'):document.getElementById('@@');if(!R)return;\
function go(){var W=R.namespaceURI,A=s=>Array.from(R.querySelectorAll(s)),O=R.getAttribute('data-steps').split(' '),n=O.length,k=0,t=null,M=[],q=0,N={},I={},ids=s=>s?s.split(' '):[],\
mk=(p,e,a)=>{var x=document.createElementNS(W,e);for(var i in a)x.setAttribute(i,a[i]);p.appendChild(x);return x},\
PLAY='M9 7v10l8-5z',PAUSE='M8 7h3v10h-3zM13 7h3v10h-3z',T=mk(R,'g',{class:'rdg-raise','pointer-events':'none'}),C=mk(R,'g',{class:'rdg-ctl',role:'group','aria-label':'Steps'}),\
pill=mk(C,'rect',{height:28,rx:14}),btn=(x,l,d)=>{var b=mk(C,'g',{class:'rdg-btn',role:'button',tabindex:0,'aria-label':l,transform:'translate('+x+' 2)'});mk(b,'rect',{width:24,height:24,rx:12});b.P=mk(b,'path',{d:d});return b},\
bp=btn(4,'Previous step','M16 7v10l-8-5z'),bq=btn(28,'Play',PLAY),bn=btn(52,'Next step','M7 7v10l7-5zM15 7h2v10h-2z'),tx=mk(C,'text',{x:86,y:18,'aria-live':'polite'}),w;\
A('.rdg-node').forEach(x=>{(N[x.dataset.id]=N[x.dataset.id]||[]).push(x)});A('.rdg-edge').forEach(g=>{I[g.dataset.edge]=O.indexOf(g.dataset.step)});\
if(!R.hasAttribute('tabindex'))R.setAttribute('tabindex','-1');\
tx.textContent=n+' / '+n;try{w=tx.getComputedTextLength()}catch(e){w=0}w=96+Math.ceil(w||(String(n).length*2+3)*7);pill.setAttribute('width',w);\
var vb=R.viewBox.baseVal,VW=vb.width,VH=vb.height,r=R.getBoundingClientRect(),z=Math.min(4,Math.max(1,r.width?VW/r.width:1)),cw=w*z,ch=28*z,m=8*z,bx=[];\
A('.rdg-node,.rdg-label,.rdg-badge,.rdg-legend,.rdg-group-title').concat(Array.from(R.children).filter(x=>/^(text|line)$/.test(x.localName))).forEach(x=>{try{var b=x.getBBox();if(b.width||b.height)bx.push(b)}catch(e){}});\
var at=[[VW-cw-m,m],[m,m]],free=s=>!bx.some(b=>b.x<s[0]+cw+4&&s[0]-4<b.x+b.width&&b.y<s[1]+ch+4&&s[1]-4<b.y+b.height);\
for(var x=VW-cw-m-8;x>m;x-=8)at.push([x,m]);at.push([VW-cw-m,VH-ch-m],[m,VH-ch-m]);at=at.find(free)||at[0];C.setAttribute('transform','translate('+at[0]+' '+at[1]+') scale('+z+')');\
function light(L,c){var has=s=>ids(s).some(e=>e in L),G=[],ns=[],P,D,B,X,Q,on=x=>{if(x){x.classList.add(c);M.push(x)}};\
for(var e in L){G.push(L[e]);ns.push(L[e].dataset.from,L[e].dataset.to)}\
X=[].concat(...ns.map(i=>N[i]||[]));Q=A('.rdg-note').filter(x=>ids(x.dataset.over).some(i=>ns.indexOf(i)>=0));\
P=A('.rdg-edge path[data-edges]:not(.rdg-hit)').filter(p=>has(p.dataset.edges));D=A('.rdg-dot').filter(d=>has(d.dataset.edges));B=A('.rdg-label,.rdg-badge').filter(l=>has(l.dataset.edge));\
G.forEach(g=>g.querySelectorAll('path').forEach(on));[P,D,X,Q,B].forEach(l=>l.forEach(on));\
if(c=='rdg-now'){var got=[];[G,P.filter(p=>!(p.parentNode.dataset.edge in L)),D,X,Q,B].forEach(l=>l.forEach(x=>{if(x&&got.indexOf(x)<0)got.push(x)}));\
got.sort((a,b)=>a.compareDocumentPosition(b)&2?1:-1).forEach(x=>{x.classList.add('rdg-up');M.push(x);if(!x.id)x.id=R.id+'-s'+q++;mk(T,'use',{href:'#'+x.id})})}}\
function set(j){j=Math.max(0,Math.min(n,j));if(!j!=!k){R.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}));R.dispatchEvent(new MouseEvent('mouseleave'))}\
k=j;M.forEach(x=>x.classList.remove('rdg-now','rdg-past','rdg-up'));M=[];T.textContent='';R.classList.toggle('rdg-step',k>0);\
if(k){var now={},past={};for(var e in I)if(I[e]>=0&&I[e]<k)(I[e]==k-1?now:past)[e]=R.querySelector('.rdg-edge[data-edge=\"'+e+'\"]');light(past,'rdg-past');light(now,'rdg-now')}paint()}\
function paint(){tx.textContent=k+' / '+n;bp.setAttribute('aria-disabled',!k);bn.setAttribute('aria-disabled',k>=n);bq.setAttribute('aria-label',t?'Pause':'Play');bq.P.setAttribute('d',t?PAUSE:PLAY)}\
function stop(){clearInterval(t);t=null}\
function act(b){if(b.getAttribute('aria-disabled')=='true')return;if(b!=bq){stop();set(k+(b==bp?-1:1))}else if(t){stop();paint()}else{set(k<n?k+1:1);if(k<n)t=setInterval(()=>{set(k+1);if(k>=n){stop();paint()}},1600);paint()}}\
var up=(v,s)=>{var x=v.target;if(x.parentNode==T)x=R.querySelector(x.getAttribute('href'));return x&&x.closest?x.closest(s):null},quiet=v=>{if(k&&v.isTrusted)v.stopImmediatePropagation()};\
['mouseover','mouseleave','focusin','focusout'].forEach(e=>R.addEventListener(e,quiet,true));\
R.addEventListener('click',v=>{var b=up(v,'.rdg-btn'),g=up(v,'.rdg-badge'),i;\
if(C.contains(v.target)){v.stopImmediatePropagation();if(b)act(b)}\
else if(g&&R.contains(g)&&(i=I[ids(g.dataset.edge)[0]])>=0){v.stopImmediatePropagation();stop();set(i+1)}\
else if(k){v.stopImmediatePropagation();if(!up(v,'[data-edges],.rdg-node,.rdg-edge,.rdg-label,.rdg-legend-item,.rdg-group-title')){stop();set(0)}}},true);\
R.addEventListener('keydown',v=>{if(!v.isTrusted)return;var K=v.key,b=up(v,'.rdg-btn'),f={ArrowLeft:k-1,ArrowRight:k+1,Home:1,End:n}[K];\
if(b&&(K=='Enter'||K==' ')){v.preventDefault();v.stopImmediatePropagation();act(b)}\
else if(f!=null){v.preventDefault();v.stopImmediatePropagation();stop();set(f)}\
else if(k&&K=='Escape'){v.stopImmediatePropagation();stop();set(0)}\
else if(k&&(K=='Enter'||K==' ')){v.preventDefault();v.stopImmediatePropagation()}},true);paint()}\
document.readyState=='loading'?document.addEventListener('DOMContentLoaded',go):go()})();";
