//! The interactive structure of an SVG (docs section 300): ids and layers the effects
//! hang on, tooltips, and the scoped style and script of the highlight. Only called when
//! some effect is on; with every effect off the renderer writes none of it.

use std::collections::HashSet;

use anyhow::Result;
use petgraph::stable_graph::{EdgeIndex, NodeIndex};
use quick_xml::events::{BytesText, Event};

use rdg_graph::CompiledGraph;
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

/// The style (and, with highlight, the script) of the effects that are on, every rule
/// scoped by the root id (docs sections 300 to 302). No fetches, no `eval`; the ring
/// takes the theme's text colour, so it shows on light and dark canvases alike.
pub(crate) fn write_effects(w: &mut W, root: &str, ring: &str, highlight: bool, flow: bool) -> Result<()> {
    let mut css = String::new();
    if highlight {
        css.push_str(&STYLE.replace("%%", ring));
    }
    if flow {
        css.push_str(FLOW);
    }
    let style = format!("<style>{}</style>", css.replace("@@", root));
    w.write_event(Event::Text(BytesText::from_escaped(style)))?;
    if highlight {
        let script = format!("<script><![CDATA[{}]]></script>", SCRIPT.replace("@@", root));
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
#@@.rdg-focus :is(.rdg-node,.rdg-label,.rdg-badge,.rdg-dot):not(.rdg-on),#@@.rdg-focus .rdg-edge:not(.rdg-on) path:not(.rdg-on){opacity:.18}\
#@@.rdg-focus .rdg-groups:not(:has(.rdg-on)),#@@.rdg-focus .rdg-groups:has(.rdg-on) .rdg-group:not(.rdg-on),#@@.rdg-focus .rdg-legend>:not(.rdg-on){opacity:.5}\
#@@:not(.rdg-js):has(:is(.rdg-node,.rdg-edge):is(:hover,:focus)) :is(.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-dot):not(:hover,:focus){opacity:.18}\
@media (prefers-reduced-motion:no-preference){#@@ :is(.rdg-node,.rdg-edge path,.rdg-label,.rdg-badge,.rdg-dot,.rdg-groups,.rdg-group,.rdg-legend>*){transition:opacity .15s}}";

// Flow: dashes march one period per 0.8 s from each stroke's anchored phase (`--o`)
// towards its head (`--p` carries the direction). CSS only, so it plays in `<img>` too.
const FLOW: &str = "\
@media (prefers-reduced-motion:no-preference){#@@ .rdg-flow{animation:@@-flow .8s linear infinite}}\
@keyframes @@-flow{from{stroke-dashoffset:calc(var(--o,0)*1px)}to{stroke-dashoffset:calc((var(--o,0) - var(--p))*1px)}}";

// Hover or focus shows an item's neighbourhood; click, Enter or Space pins it; a click
// on the pinned item or the background, or Esc, clears. A legend row lights its nodes or
// arrows, a group title its members, their arrows and the nodes those reach, a stroke a
// bus shares (`data-edges`) or its dot every member. Arrows get wide invisible hit paths
// here (no bytes in the file; painted by attributes, which `<use>` copies keep, not by
// the style), and `<use>` copies in a top layer raise what is lit over anything dimmed
// that covers it.
const SCRIPT: &str = "\
(function(){var S=document.currentScript,R=S?S.closest('.rdg'):document.getElementById('@@');if(!R)return;\
function go(){var W=R.namespaceURI,A=s=>Array.from(R.querySelectorAll(s)),N={},E={},T=document.createElementNS(W,'g'),P=null,H=null,on=[],k=0,ids=s=>s?s.split(' '):[],G=x=>document.getElementById(R.id+'-'+x);\
R.classList.add('rdg-js');T.setAttribute('class','rdg-top');T.setAttribute('pointer-events','none');R.appendChild(T);\
A('.rdg-node').forEach(n=>{N[n.dataset.id]=n});\
A('.rdg-edge').forEach(g=>{E[g.dataset.edge]=g;Array.from(g.querySelectorAll('path')).forEach(p=>{var h=document.createElementNS(W,'path'),a=['d',p.getAttribute('d'),'class','rdg-hit','fill','none','stroke','transparent','stroke-width','12','pointer-events','stroke'];for(var i=0;i<a.length;i+=2)h.setAttribute(a[i],a[i+1]);if(p.dataset.edges)h.dataset.edges=p.dataset.edges;g.appendChild(h)})});\
function clear(){R.classList.remove('rdg-focus');on.forEach(x=>x.classList.remove('rdg-on'));on=[];T.textContent=''}\
function show(el){clear();var es=[],ns=[],lit=[],c=el.classList,d=el.dataset,end=e=>{var g=E[e];if(g){es.push(e);ns.push(g.dataset.from,g.dataset.to)}},has=s=>ids(s).some(e=>es.indexOf(e)>=0),touch=x=>{ns.push(x);for(var e in E)if(E[e].dataset.from==x||E[e].dataset.to==x)end(e)};\
if(c.contains('rdg-node'))touch(d.id);\
else if(c.contains('rdg-group-title')){ids(d.nodes).forEach(n=>{var x=G(n);if(x)touch(x.dataset.id)});lit=ids(d.groups).map(G).concat(el)}\
else if(c.contains('rdg-legend-item')){for(var n in N)if(d.category&&N[n].dataset.category==d.category)ns.push(n);for(var e in E)if(d.style&&E[e].dataset.style==d.style)es.push(e);lit=[el]}\
else ids(d.edges||d.edge).forEach(end);\
R.classList.add('rdg-focus');lit.forEach(x=>{if(x){x.classList.add('rdg-on');on.push(x)}});\
[es.map(e=>E[e]),A('.rdg-edge path[data-edges]:not(.rdg-hit)').filter(p=>has(p.dataset.edges)&&es.indexOf(p.parentNode.dataset.edge)<0),A('.rdg-dot').filter(d=>has(d.dataset.edges)),ns.map(n=>N[n]),A('.rdg-label,.rdg-badge').filter(l=>has(l.dataset.edge))].forEach(l=>l.forEach(x=>{if(x&&on.indexOf(x)<0){x.classList.add('rdg-on');on.push(x);if(!x.id)x.id=R.id+'-r'+k++;var u=document.createElementNS(W,'use');u.setAttribute('href','#'+x.id);T.appendChild(u)}}))}\
var pick=t=>{var x=t.closest?t.closest('[data-edges],.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-legend-item,.rdg-group-title'):null;return x&&R.contains(x)?x:null},pin=x=>{P=x;x?show(x):clear()};\
R.addEventListener('mouseover',v=>{var x=pick(v.target);if(x!=H){H=x;if(!P)x?show(x):clear()}});\
R.addEventListener('mouseleave',()=>{H=null;if(!P)clear()});\
R.addEventListener('click',v=>{var x=pick(v.target);pin(x&&x!=P?x:null)});\
R.addEventListener('focusin',v=>{var x=pick(v.target);if(x&&!P)show(x)});\
R.addEventListener('focusout',()=>{if(!P)clear()});\
R.addEventListener('keydown',v=>{var x=pick(v.target);if(v.key=='Escape')pin(null);else if(x&&(v.key=='Enter'||v.key==' ')){v.preventDefault();pin(x!=P?x:null);if(!P)show(x)}})}\
document.readyState=='loading'?document.addEventListener('DOMContentLoaded',go):go()})();";
