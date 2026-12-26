//! The interactive structure of an SVG (docs section 300): ids and layers the effects
//! hang on, tooltips, and the scoped style and script of the highlight. Only called when
//! some effect is on; with every effect off the renderer writes none of it.

use std::collections::HashSet;

use anyhow::Result;
use petgraph::stable_graph::{EdgeIndex, NodeIndex};
use quick_xml::events::{BytesText, Event};

use rdg_chart::scene::Lights;
use rdg_graph::CompiledGraph;
use rdg_render_core::theme::Theme;
use rdg_render_core::typography::parse_inline_spans;
use rdg_schema::Interactive;

use crate::{W, readout};

/// The root id of a diagram, from its title and node ids: the same on every render, and
/// two diagrams on one page do not share their rules.
pub(crate) fn root_id(compiled: &CompiledGraph) -> String {
    let mut parts = vec![compiled.title.as_deref().unwrap_or("")];
    parts.extend(compiled.graph.node_indices().map(|n| compiled.graph[n].id.as_str()));
    hashed_id(&parts.join("\0"))
}

/// `rdg-` and the FNV-1a hash of `text`.
pub(crate) fn hashed_id(text: &str) -> String {
    let h = text.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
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
/// `control`, with steps: how far the drawing, and so the control, keeps from the canvas's
/// sides and top.
pub(crate) fn write_effects(w: &mut W, root: &str, theme: &Theme, bg: &str, highlight: bool, flow: bool, control: Option<(f64, f64)>) -> Result<()> {
    let steps = control.is_some();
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
    if flow || steps {
        css.push_str(FLOW_KEYS);
    }
    if flow && highlight {
        css.push_str(FLOW_LIT);
    }
    if flow && (highlight || steps) {
        css.push_str("#@@.rdg-still .rdg-flow:not(.@@-m){animation:none}");
    }
    if steps || (flow && highlight) {
        css.push_str(MOVE_STYLE);
    }
    if steps {
        css.push_str(&format!("#@@{{--rdg-cbg:{bg};--rdg-cline:{};--rdg-cbtn:{};--rdg-ctxt:{}}}", theme.text.muted, theme.badge.fill, theme.text.primary));
        css.push_str(STEPS_STYLE);
        css.push_str(STREAK_STYLE);
        // Highlight's style already eases the same opacities.
        if !highlight {
            css.push_str(STEPS_EASE);
        }
    }
    let style = format!("<style>{}</style>", css.replace("@@", root));
    w.write_event(Event::Text(BytesText::from_escaped(style)))?;
    let (x, y) = control.unwrap_or_default();
    let steps_js = STEPS_SCRIPT.concat().replace("%flow%", if flow { "1" } else { "0" }).replace("%margin%", &format!("{},{}", x.round(), y.round()));
    let js: String = [(highlight, SCRIPT.concat()), (highlight && flow && !steps, format!("{ARROWS}{MARCH}")), (steps, steps_js)].iter().filter(|(on, _)| *on).map(|(_, body)| format!("{OPEN}{body}{CLOSE}")).collect();
    if !js.is_empty() {
        let script = format!("<script><![CDATA[{}]]></script>", js.replace("@@", root));
        w.write_event(Event::Text(BytesText::from_escaped(script)))?;
    }
    Ok(())
}

/// The style and scripts of an interactive chart's highlight (docs sections 305 to 307) and
/// readout (section 308; `guide`: a line or area chart's), scoped by the root id as the graph
/// kinds' are.
pub(crate) fn write_chart_effects(w: &mut W, root: &str, theme: &Theme, lights: &Lights, fx: Interactive, guide: bool) -> Result<()> {
    let (mut css, mut js) = (String::new(), String::new());
    if fx.highlight {
        let (style, setup, pick) = match lights {
            Lights::Series | Lights::Sets(_) | Lights::Datum => ("", String::new(), CHART_PICK.to_string()),
            Lights::Flow(_) => (FLOW_CHART_STYLE, FLOW_SETUP.concat(), FLOW_PICK.concat()),
            Lights::Cross { .. } => (CROSS_STYLE, CROSS_SETUP.to_string(), CROSS_PICK.to_string()),
        };
        css = format!("{CHART_STYLE}{style}{RAISE}").replace("%%", &theme.text.primary);
        js = [OPEN, &CHART_SETUP.concat(), &setup, SHOW, CHART_ITEM, &pick, &CHART_LIGHT.concat(), CLOSE].concat();
    }
    if fx.tooltips {
        let (style, script) = readout::effects(theme, guide, !fx.highlight);
        css.push_str(&style);
        js.push_str(&format!("{OPEN}{script}{CLOSE}"));
    }
    let effects = format!("<style>{css}</style><script><![CDATA[{js}]]></script>").replace("@@", root);
    w.write_event(Event::Text(BytesText::from_escaped(effects)))?;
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

/// Items by number, as the scripts look them up: `n0 n4 n12`.
pub(crate) fn keys(prefix: char, items: impl Iterator<Item = usize>) -> String {
    let mut ks: Vec<usize> = items.collect();
    ks.sort_unstable();
    ks.iter().map(|k| format!("{prefix}{k}")).collect::<Vec<_>>().join(" ")
}

// Script tier: `.rdg-focus` on the root fades what is not `.rdg-on`; an arrow fades path
// by path, so a shared trunk stroke lit by another member stays while the rest of its
// arrow fades. CSS tier (scripts stripped, CSS kept): `.rdg-js` is missing, so hovering
// a node or arrow fades the rest. A held finger must not select the node's text.
const STYLE: &str = "\
#@@ :is(.rdg-node,.rdg-edge,.rdg-legend-item,.rdg-group-title):focus:not(:focus-visible){outline:none}\
#@@ :is(.rdg-node,.rdg-edge,.rdg-legend-item,.rdg-group-title):focus-visible{outline:2px solid %%;outline-offset:2px}\
#@@:focus,#@@.rdg.rdg-ptr :focus,#@@.rdg-js .rdg-node:focus-visible{outline:none}\
#@@ .rdg-ring>*{fill:none;stroke:%%;stroke-width:2;stroke-opacity:1;stroke-dasharray:none;vector-effect:non-scaling-stroke;filter:none}\
#@@.rdg-js :is(.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-dot,.rdg-legend-item,.rdg-group-title){cursor:pointer}\
@media (any-pointer:coarse){#@@.rdg-js .rdg-node{-webkit-user-select:none;user-select:none;-webkit-touch-callout:none}}\
#@@.rdg-focus :is(.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-frames,.rdg-legend-item):not(.rdg-on),#@@.rdg-focus .rdg-edge:not(.rdg-on) path:not(.rdg-on){opacity:.18}\
#@@.rdg-focus .rdg-group:not(.rdg-on){opacity:.5}\
#@@:not(.rdg-js):has(:is(.rdg-node,.rdg-edge):is(:hover,:focus)) :is(.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-frames):not(:hover,:focus){opacity:.18}\
@media (prefers-reduced-motion:no-preference){#@@ :is(.rdg-node,.rdg-edge path,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-frames,.rdg-group,.rdg-legend>*){transition:opacity .15s}}";

// A lit item raised by a `<use>` copy (`.rdg-up`) paints nothing itself, so a
// translucent fill is not laid twice; it keeps its pointer events, and the copy never
// takes one (nothing in it may set `pointer-events` itself). The rule is scoped by
// the root id, which the copy (a clone in its own shadow tree) has no ancestor of, so the
// copy is drawn as at rest. Fill and stroke opacity, not `opacity`: that one eases, and
// the original would blink back in when the copy goes. An icon's shapes stand behind a
// `<use>`, out of the rule's reach where they set their own fill opacity, so the `<use>`
// (which nothing eases) takes `opacity`.
const RAISE: &str = "#@@ .rdg-up,#@@ .rdg-up *{fill-opacity:0;stroke-opacity:0}#@@ .rdg-up use{opacity:0}";

// Flow: dashes march one period per 0.8 s from each stroke's anchored phase (`--o`)
// towards its head (`--p` carries the direction). CSS only, so it plays in `<img>` too.
const FLOW: &str = "\
@media (prefers-reduced-motion:no-preference){#@@ .rdg-flow{animation:@@-flow .8s linear infinite}}";
const FLOW_KEYS: &str = "@keyframes @@-flow{from{stroke-dashoffset:calc(var(--o,0)*1px)}to{stroke-dashoffset:calc((var(--o,0) - var(--p))*1px)}}";

// Without the script an arrow that hovering fades stops where it is.
const FLOW_LIT: &str = "#@@:not(.rdg-js):has(:is(.rdg-node,.rdg-edge):is(:hover,:focus)) .rdg-edge:not(:hover,:focus) .rdg-flow{animation-play-state:paused}";

// The arrows' animation wherever there is a script (docs section 500): CSS animations that
// the script only switches, by the classes `@@-m` (a marching stroke), `@@-s` (a stroke's
// streaks) and `@@-p` (the pale line under them). The rules that start them have no ancestor
// selector, so they also run in a raised copy, which is always lit; the root-scoped ones,
// which a copy does not match, stop or fade what is not lit and stop what stands hidden under
// its copy, or a raised arrow would be animated twice. `--d` is a copy's start (minus the time
// since the mode was switched on), which the originals ignore. While arrows move (`rdg-move`)
// their layer is kept apart from the rest (docs section 502), or a browser paints the nodes and
// text they cross again on every frame.
const MOVE_STYLE: &str = "\
.@@-m{animation:@@-flow .8s linear var(--d,0s) infinite}\
#@@ .@@-m{animation-delay:0s}\
#@@.rdg-focus .rdg-edge:not(.rdg-on) .@@-m:not(.rdg-on),#@@.rdg-step .@@-m:not(.rdg-now),#@@ .rdg-up.@@-m,#@@ .rdg-up .@@-m{animation-play-state:paused}\
#@@.rdg-move>.rdg-edges{will-change:opacity}";
// The layers of a streak carry the animation, not their group: a browser recalculates a value
// it animates cheaply, and one that is inherited from an animated parent dearly. Streaks of
// faded arrows fade out and stop. Under a raised copy the group is hidden and its layers keep
// their strength, which would else ease back in when the copy goes.
const STREAK_STYLE: &str = "\
.@@-s>path{stroke-opacity:var(--a);animation:@@-run 1.81818s linear calc(var(--s) + var(--d,0s)) infinite}\
.@@-p{stroke:var(--c)}\
@keyframes @@-run{to{stroke-dashoffset:var(--t)}}\
#@@ .rdg-edge .@@-s>path{animation-delay:var(--s);transition:stroke-opacity .3s linear,opacity .15s}\
#@@ .rdg-edge .@@-p{transition:stroke .3s linear,opacity .15s}\
#@@ .rdg-up .@@-s>path{stroke-opacity:var(--a)}\
#@@ .rdg-up .@@-s,#@@ .rdg-up+.@@-s{visibility:hidden}\
#@@ .rdg-up .@@-s>path,#@@ .rdg-up+.@@-s>path{animation-play-state:paused}\
#@@.rdg-focus .rdg-edge:not(.rdg-on) :not(.rdg-on)+.@@-s>path,#@@.rdg-step :not(.rdg-now)+.@@-s>path{stroke-opacity:0;transition-duration:.15s;animation-play-state:paused}\
#@@.rdg-focus .rdg-edge:not(.rdg-on) .@@-p:not(.rdg-on),#@@.rdg-step .@@-p:not(.rdg-now){stroke:var(--k);transition-duration:.15s}";

// `U` is every stroke: its path, group and `style` as drawn, direction (`v`, -1 when only its
// start has a head), dash period (`q`) and, once made, its streaks (`w`). `move` switches the
// mode, and `t0` is when it did: the arrows' one clock runs from there. `ride` runs when a
// layer of raised copies changes, before the next paint: it writes the clock as `--d` on the
// strokes that were raised, raises a lone shared stroke's streaks with it (`XS`), and sets
// every original that moves to the clock (`sync`, once more when those that start again have
// started, which takes a frame), so that streaks meet at junctions and the dashes of arrows
// on one line coincide. With no part of the drawing in view (`seen`) the mode is `off`, and
// the one asked for (`want`) runs when it is back (docs section 503).
const ARROWS: &str = "\
var RM=matchMedia('(prefers-reduced-motion:reduce)'),now='off',want=now,seen=true,t0=0,XS=[],\
U=A('.rdg-edge path:not(.rdg-hit)').filter(p=>p.getAttribute('fill')=='none').map(p=>{var g=p.parentNode,l=(p.getAttribute('stroke-dasharray')||'').split(/[ ,]+/);return{p:p,g:g,y:p.getAttribute('style'),v:g.querySelector('[marker-start]')&&!g.querySelector('[marker-end]')?-1:1,\
q:l.reduce((a,b)=>a+(+b||0),0)*(1+l.length%2)}}),MO=new MutationObserver(ride);\
var an=y=>y.getAnimations&&y.getAnimations().find(a=>a.animationName),\
clk=()=>document.timeline.currentTime-t0,\
sync=()=>[].concat(...U.map(u=>now=='dashes'?u.p:now=='off'?[]:Array.from(u.w.children))).map(an).filter(a=>a&&a.playState=='running').map(a=>{a.currentTime=clk();return a.ready});\
function ride(){XS.forEach(x=>x.remove());XS=[];if(now!='off')A('.rdg-top>use,.rdg-raise>use').forEach(x=>{var e=document.getElementById(x.getAttribute('href').slice(1));if(e)U.forEach(u=>{var y=now=='dashes'?u.p:u.w,a;if(e!=u.p&&!e.contains(y)||now=='dashes'&&!u.q)return;\
if(e==u.p&&y!=e){a=mk(x.parentNode,'use',{href:'#'+y.id});x.after(a);XS.push(a)}y.style.setProperty('--d',-clk()+'ms')})});Promise.all(sync()).then(sync,()=>{});MO.takeRecords()}\
function move(m){want=m;if(!seen)m='off';if(m==now)return;now=m;if(m!='off')t0=document.timeline.currentTime;R.classList.toggle('rdg-move',m!='off');U.forEach(u=>{var p=u.p,c=p.classList;c.remove('@@-m','@@-p');if(u.y==null)p.removeAttribute('style');else p.setAttribute('style',u.y);if(u.w)u.w.remove();\
if(m=='dashes'&&u.q){if(!c.contains('rdg-flow')){p.style.setProperty('--o',p.getAttribute('stroke-dashoffset')||0);p.style.setProperty('--p',u.v*u.q)}c.add('@@-m')}});if(m=='streaks')streaks();ride()}\
A('.rdg-top,.rdg-raise').forEach(l=>MO.observe(l,{childList:true}));R.classList.add('rdg-still');\
if(window.IntersectionObserver)new IntersectionObserver(l=>{seen=l.pop().isIntersecting;move(want)}).observe(R);";
// With highlight and flow but no step control, the dashes march unless motion is unwanted.
const MARCH: &str = "var run=()=>move(RM.matches?'off':'dashes');RM.addEventListener('change',run);run()";

// Each script runs inside this: the root, then helpers to select, make an element, and
// find what goes with any of a list of lit items: the legend rows that describe one, and the
// boxes of the groups a lit node is in.
const OPEN: &str = "\
(function(){var S=document.currentScript,R=S?S.closest('.rdg'):document.getElementById('@@');if(!R)return;\
function go(){var W=R.namespaceURI,A=s=>Array.from(R.querySelectorAll(s)),ids=s=>s?s.split(' '):[],\
mk=(p,e,a)=>{var x=document.createElementNS(W,e);for(var i in a)x.setAttribute(i,a[i]);p.appendChild(x);return x},\
rows=l=>A('.rdg-legend-item').filter(r=>l.some(x=>['category','style'].some(k=>r.dataset[k]&&r.dataset[k]==x.dataset[k]))).concat(A('.rdg-groups [data-nodes]').filter(g=>ids(g.dataset.nodes).some(n=>l.some(x=>x.id==R.id+'-'+n))).map(g=>g.closest('.rdg-group')));";
const CLOSE: &str = "}\
document.readyState=='loading'?document.addEventListener('DOMContentLoaded',go):go()})();";

// Hover or focus shows an item's neighbourhood; click, Enter or Space pins it; a click
// on the pinned item or the background, or Esc, clears. A legend row lights its nodes or
// arrows, a group title its members, their arrows and the nodes those reach, a stroke a
// bus shares (`data-edges`) or its dot every member. A node drawn in parts (a sequence
// participant's lifeline, bars and box) lights whole. `K` names what an item shows, so
// moving over an arrow's stroke, label and badge, or a node's parts, rebuilds nothing.
// A note lights with a participant it is over when that is the thing pointed at, or with
// the message it follows; legend rows light with what they describe.
// Holding a node (or Shift+Enter) pins its entire flow (`walk`).
// Arrows, lifelines and legend rows get invisible hit shapes here (no bytes in the file;
// painted by attributes, which `<use>` copies keep, not by the style), and `<use>` copies
// in a top layer raise what is lit, in paint order, over anything dimmed that covers it.
const SCRIPT: &[&str] = &["var N=Object.create(null),E={},", STATE, "\
K=x=>{if(!x)return null;var d=x.dataset;return d.edges||d.edge||(d.id?'n '+d.id:[d.group,d.category,d.style].join('|'))},", WALK, ";\
R.classList.add('rdg-js');\
A('.rdg-node').forEach(n=>{(N[n.dataset.id]=N[n.dataset.id]||[]).push(n)});\
A('.rdg-edge').forEach(g=>{E[g.dataset.edge]=g;Array.from(g.querySelectorAll('path')).forEach(p=>{var h=mk(g,'path',{d:p.getAttribute('d'),class:'rdg-hit',fill:'none',stroke:'transparent','stroke-width':12});if(p.dataset.edges)h.dataset.edges=p.dataset.edges})});\
A('.rdg-lifeline').forEach(l=>{var h=l.cloneNode();h.removeAttribute('class');h.removeAttribute('stroke-dasharray');h.setAttribute('stroke','transparent');h.setAttribute('stroke-width','12');l.parentNode.appendChild(h)});", SHOW, "var es=[],ns=[],said=[],over,lit=[],up=[],c=el.classList,d=el.dataset,end=e=>{var g=E[e];if(g){es.push(e);ns.push(g.dataset.from,g.dataset.to)}},has=s=>ids(s).some(e=>es.indexOf(e)>=0),touch=x=>{ns.push(x);for(var e in E)if(E[e].dataset.from==x||E[e].dataset.to==x)end(e)};\
if(f){[ns,es]=walk(d.id,Object.keys(E).map(e=>[e,E[e].dataset.from,E[e].dataset.to]));said=es}\
else if(c.contains('rdg-node')){touch(d.id);over=d.id}\
else if(c.contains('rdg-group-title')){ids(d.nodes).forEach(n=>{var x=G(n);if(x)touch(x.dataset.id)});lit=ids(d.groups).map(G).concat(el)}\
else if(c.contains('rdg-legend-item')){for(var n in N)if(d.category&&N[n].some(x=>x.dataset.category==d.category))ns.push(n);for(var e in E)if(d.style&&E[e].dataset.style==d.style)es.push(e)}\
else{ids(d.edges||d.edge).forEach(end);said=es}\
R.classList.add('rdg-focus');\
[es.map(e=>E[e]),A('.rdg-edge path[data-edges]:not(.rdg-hit)').filter(p=>has(p.dataset.edges)&&es.indexOf(p.parentNode.dataset.edge)<0),A('.rdg-dot').filter(d=>has(d.dataset.edges)),[].concat(...ns.map(n=>N[n]||[])),A('.rdg-note').filter(x=>said.indexOf(x.dataset.after)>=0||ids(x.dataset.over).indexOf(over)>=0),A('.rdg-label,.rdg-badge').filter(l=>has(l.dataset.edge))].forEach(l=>l.forEach(x=>{if(x&&up.indexOf(x)<0)up.push(x)}));\
lit.concat(rows(up)).forEach(x=>{if(x){x.classList.add('rdg-on');on.push(x)}});", LIFT, ".rdg:not(.rdg-off) :is([data-edges],.rdg-node,.rdg-edge,.rdg-label,.rdg-badge,.rdg-legend-item,.rdg-group-title)", EVENTS, RING];

// `walk` over `L`, arrows as [key, from, to], gives the nodes and the arrows that lead to `s`
// and that it leads to; the graph and the chart script share it. A depth-first walk marks
// the arrows that close a loop (`b`); up skips them, down shows them but does not walk on
// from a node of the way up, so a retry does not pull in its other branches.
const WALK: &str = "\
walk=(s,L)=>{var b=new Set(),t={},u=new Set([s]),d=new Set(),e=new Set(),\
dfs=n=>{t['$'+n]=1;L.forEach(a=>{if(a[1]==n){var m=t['$'+a[2]];if(m==1)b.add(a[0]);else if(!m)dfs(a[2])}});t['$'+n]=2},\
up=n=>L.forEach(a=>{if(a[2]==n&&!b.has(a[0])){e.add(a[0]);if(!u.has(a[1])){u.add(a[1]);up(a[1])}}}),\
down=n=>L.forEach(a=>{if(a[1]==n){e.add(a[0]);if(!u.has(a[2])&&!d.has(a[2])){d.add(a[2]);down(a[2])}}});\
L.filter(a=>!L.some(c=>c[2]==a[1]&&c[1]!=a[1])).concat(L).forEach(a=>{if(!t['$'+a[1]])dfs(a[1])});up(s);down(s);return[[...u,...d],[...e]]}";

// The parts the graph and the chart highlight share: the state (`T` the layer of raised
// copies, `C` the key shown, `P` the key pinned, `H` the key hovered, `on` what is lit);
// legend rows' hit rectangles, clearing, and `show` up to where each kind picks what is
// lit into `up`; the end of `show`, which raises `up`; and the pointer, focus and key
// handling, whose first line opens in LIFT (`pick` finds the item of an event by the
// selector each kind puts between LIFT and EVENTS; the graph's finds none while the control's
// switch is off). The root is `rdg-ptr` while the pointer gave the focus, since Esc after a
// click would make that focus `:focus-visible` and draw its ring. `K` (each kind's own) names what an item lights.
const STATE: &str = "T=mk(R,'g',{class:'rdg-top','pointer-events':'none'}),C='',P=null,H=null,on=[],k=0,q=0,held=0,px,py,pt,G=x=>document.getElementById(R.id+'-'+x),B=(a,b)=>a.compareDocumentPosition(b)&2?1:-1,";
const SHOW: &str = "\
A('.rdg-legend-item').forEach(g=>{try{var b=g.getBBox();mk(g,'rect',{x:b.x,y:b.y,width:b.width,height:b.height,fill:'transparent'})}catch(e){}});\
function clear(){C='';R.classList.remove('rdg-focus');on.forEach(x=>x.classList.remove('rdg-on','rdg-up'));on=[];T.textContent=''}\
function show(el,f){var key=(f?'f':'')+K(el);if(key==C)return;clear();C=key;";
const LIFT: &str = "\
up.sort(B).forEach(x=>{x.classList.add('rdg-on','rdg-up');on.push(x);if(!x.id)x.id=R.id+'-r'+k++;mk(T,'use',{href:'#'+x.id})})}\
var pick=t=>{var x=t.closest?t.closest('";
const EVENTS: &str = "'):null;return x&&R.contains(x)?x:null},pin=(x,f)=>{P=K(x);x?show(x,f):clear()},node=x=>x&&x.classList.contains('rdg-node'),drop=()=>{clearTimeout(q);q=0};\
R.addEventListener('mouseover',v=>{var x=pick(v.target),h=K(x);if(h!=H){H=h;if(!P)x?show(x):clear()}});\
R.addEventListener('mouseleave',()=>{drop();H=null;if(!P)clear()});\
R.addEventListener('pointerdown',v=>{var x=pick(v.target);drop();held=0;pt=v.pointerType;px=v.clientX;py=v.clientY;if(node(x)&&v.isPrimary&&!v.button)q=setTimeout(()=>{q=0;held=1;pin(x,1)},450)});\
R.addEventListener('pointermove',v=>{if(q&&Math.hypot(v.clientX-px,v.clientY-py)>8)drop()});\
['pointerup','pointercancel'].forEach(e=>R.addEventListener(e,drop));\
R.addEventListener('contextmenu',v=>{if(pt!='mouse'&&(q||held))v.preventDefault();else drop()});\
R.addEventListener('click',v=>{if(held){held=0;return}var x=pick(v.target);pin(K(x)!=P?x:null)});\
R.addEventListener('focusin',v=>{var x=pick(v.target);if(x&&!P)show(x)});\
R.addEventListener('focusout',()=>{if(!P)clear()});\
R.addEventListener('keydown',v=>{var x=pick(v.target);if(v.key=='Escape')pin(null);else if(x&&(v.key=='Enter'||v.key==' ')){v.preventDefault();if(v.shiftKey&&v.key=='Enter'&&node(x))pin(x,1);else{pin(K(x)!=P?x:null);if(!P)show(x)}}});\
['focusin','pointerdown','keydown'].forEach((e,i)=>R.addEventListener(e,v=>{if(v.key!='Escape')R.classList.toggle('rdg-ptr',i?i<2:!v.target.matches(':focus-visible'))},true))";
// A keyboard's focus on a node is a ring in the shape of its box, its first shape, 4 px out, in
// a layer of its own. A bare logo has no box and a person's first shape is only the head: they
// get a rounded ring round the whole node.
const RING: &str = ";\
var F=mk(R,'g',{class:'rdg-ring','pointer-events':'none'});\
['focusin','focusout','pointerdown','keydown'].forEach(e=>R.addEventListener(e,()=>{var x=document.activeElement,s,b;F.textContent='';if(e=='focusout'||!node(x)||!R.contains(x)||R.classList.contains('rdg-ptr'))return;\
s=Array.from(x.children).filter(t=>/^(rect|path|circle|ellipse|polygon)$/.test(t.localName));b=s.map(t=>t.getBBox());s=b.some(t=>t.y+t.height>b[0].y+b[0].height+9)?0:s[0];b=s?b[0]:x.getBBox();s=s?F.appendChild(s.cloneNode()):mk(F,'rect',{x:b.x,y:b.y,width:b.width,height:b.height,rx:6});var w=b.width,h=b.height,X=b.x+w/2,Y=b.y+h/2;\
s.setAttribute('transform','translate('+X+' '+Y+') scale('+(1+8/w)+' '+(1+8/h)+') translate('+-X+' '+-Y+')')},true))";

// A chart: marks, labels and legend rows fade; titles, axes, ticks and grid stay, since the
// lit data is read against them. Without the script, hovering a mark fades the others.
const CHART_STYLE: &str = "\
#@@ :is(.rdg-mark,.rdg-legend-item):focus:not(:focus-visible){outline:none}\
#@@ :is(.rdg-mark,.rdg-legend-item):focus-visible{outline:2px solid %%;outline-offset:2px}\
#@@:focus,#@@.rdg.rdg-ptr :focus{outline:none}\
#@@.rdg-js :is(.rdg-mark,.rdg-label,.rdg-legend-item,.rdg-hit){cursor:pointer}\
#@@.rdg-focus :is(.rdg-mark,.rdg-label,.rdg-tie,.rdg-legend-item):not(.rdg-on){opacity:.18}\
#@@:not(.rdg-js):has(.rdg-mark:is(:hover,:focus)) :is(.rdg-mark,.rdg-label,.rdg-tie):not(:hover,:focus){opacity:.18}\
@media (prefers-reduced-motion:no-preference){#@@ :is(.rdg-mark,.rdg-label,.rdg-tie,.rdg-legend-item){transition:opacity .15s}}";

// `M` is every group of marks and labels. An item's key is its series (`s2`) where the
// chart lights series (`L`), and always for a legend row, else its data (`d7`); what
// shares any of them is lit, and the legend rows of the series lit (`se`). Frame items drawn
// over the marks (`.rdg-over`: a baseline, the today line) are raised with them, so a raised
// bar does not cover its axis.
// Thin marks get invisible hit shapes in a layer of their own, under the marks, so what is
// drawn always wins over a neighbour's margin, but over the translucent fills of an area
// or radar chart, which would swallow them. A Sankey band's edge needs none: it is filled.
const CHART_SETUP: &[&str] = &["var L=R.dataset.lights=='series',", STATE, "\
M=A('.rdg-mark,.rdg-label'),any=(a,b)=>ids(a).some(i=>b.indexOf(i)>=0),K=x=>{if(!x)return null;var d=x.dataset;return d.series&&(L||!d.datum)?'s'+d.series:'d'+d.datum},\
F=A('.rdg-mark path[fill-opacity]').pop(),Z=mk(R,'g',{class:'rdg-hits'});\
R.classList.add('rdg-js');\
R.insertBefore(Z,F?F.closest('.rdg-mark').nextSibling:M[0]);\
M.forEach(g=>g.querySelectorAll('line,polyline,polygon,circle,path[fill=none],.rdg-mark:not([data-to]) path[fill-opacity][stroke]').forEach(s=>{if(s.getAttribute('r')>=8)return;var h=s.cloneNode(),o={class:'rdg-hit',fill:'none',stroke:'transparent','stroke-width':12};\
h.removeAttribute('stroke-dasharray');for(var a in o)h.setAttribute(a,o[a]);Object.assign(h.dataset,g.dataset);Z.appendChild(h)}));"];

// The body of a chart's `show`: what the item names, then `up`, each kind's own pick of what
// to raise, then the rows and frame items that go with it. The name of a git graph's branch
// is a label of no datum: it lights as a legend row does.
const CHART_ITEM: &str = "var d=el.dataset,s=key[0]=='s',ds=ids(d.datum),se=ids(d.series),up;";
const CHART_PICK: &str = "up=M.filter(x=>s?any(x.dataset.series,se):any(x.dataset.datum,ds));";
const CHART_LIGHT: &[&str] = &["\
if(!s)up.forEach(x=>se.push(...ids(x.dataset.series)));\
up=up.concat(A('.rdg-over'));\
R.classList.add('rdg-focus');\
A('.rdg-legend-item,.rdg-label:not([data-datum])').forEach(x=>{if(any(x.dataset.series,se)){x.classList.add('rdg-on');on.push(x)}});\
", LIFT, ".rdg-mark,.rdg-label,.rdg-legend-item,.rdg-hit", EVENTS];

// A chart that lights its flow (docs section 306). `J` is its links as [datum, from, to,
// aside]; `reach` gives the data lit from the data pointed at: a mark's `walk`, or, for a
// link (or the links of one parent, at a stretch they share), the walk from a point put in
// the middle of it. An aside link (a cherry-pick) is walked only when pointed at, and else
// lights with the mark at either end. A tree parent's connectors are one path, so where
// only some of them are lit it fades whole, and the ways to the lit children (`data-ways`,
// each a list of points) are drawn over it as one path. Their last stretch, no other
// child's, gets a hit shape of its own; the drawn path takes no pointer, so it cannot
// answer for a child whose stretch it covers.
const FLOW_CHART_STYLE: &str = "#@@.rdg-js .rdg-mark[data-ways]{pointer-events:none;transition:none}";
const FLOW_SETUP: &[&str] = &["var ", WALK, ",\
J=[].concat(...M.filter(g=>g.dataset.to).map(g=>{var d=g.dataset,t=ids(d.to);return ids(d.datum).map((k,i)=>[k,d.from,t[i],d.aside])})),\
reach=ds=>{var l=J.filter(e=>ds.indexOf(e[0])>=0),s=l[0]?'*':ds[0],\
r=walk(s,J.filter(e=>!e[3]||l.indexOf(e)>=0).map(e=>l.indexOf(e)<0?e:[e[0],s,e[2]]).concat(l[0]?[['*',l[0][1],s]]:[])),o=r[0].concat(r[1]);\
J.forEach(e=>{if(e[3]&&(e[1]==s||e[2]==s))o.push(e[0],e[1],e[2])});return o};\
M.forEach(g=>{var w=g.dataset.ways;if(w)w.split('|').forEach((p,i)=>{mk(Z,'polyline',{points:p.split(' ').slice(-2).join(' '),class:'rdg-hit',fill:'none',stroke:'transparent','stroke-width':12}).dataset.datum=ids(g.dataset.datum)[i]})});"];
const FLOW_PICK: &[&str] = &["if(!s)ds=reach(ds);", CHART_PICK, "\
up=up.filter(x=>{var w=x.dataset.ways,k=ids(x.dataset.datum),l=i=>ds.indexOf(k[i])>=0;if(!w||k.every((_,i)=>l(i)))return true;\
var p=x.querySelector('path').cloneNode();p.setAttribute('d',w.split('|').filter((_,i)=>l(i)).map(v=>'M'+v.replace(/ /g,'L')).join(''));T.appendChild(p)});"];

// A heatmap (docs section 307). A cell lights its row and column with their labels and is
// outlined (`O`) where they meet, with a hairline of the canvas's colour on both sides of
// the outline, which a dark cell would hide; a row's label lights the row and leaves every column's
// label full, since a row is read by them, and a column's likewise. Each cell gets a hit
// rect that reaches halfway into the gaps, so crossing one does not put the light out, and
// a cell without a value, drawn unfilled, answers too.
const CROSS_STYLE: &str = "#@@ .rdg-cross{fill:none;stroke:%%;stroke-width:2;display:none}#@@ .rdg-cross.rdg-on{display:inline}";
const CROSS_SETUP: &str = "\
var O=mk(R,'g',{class:'rdg-cross','pointer-events':'none'}),box=(e,g)=>{var b=g.getBBox(),o={x:b.x-1,y:b.y-1,width:b.width+2,height:b.height+2};for(var a in o)e.setAttribute(a,o[a])};\
A('.rdg-mark').forEach(g=>{var h=mk(Z,'rect',{class:'rdg-hit',fill:'transparent'});box(h,g);Object.assign(h.dataset,g.dataset)});\
mk(O,'rect',{stroke:A('rect')[0].getAttribute('fill'),'stroke-width':4});mk(O,'rect');";
const CROSS_PICK: &str = "\
var r=d.row,c=d.col;up=M.filter(x=>{var e=x.dataset;return r&&e.row==r||c&&e.col==c||!c&&!e.row||!r&&!e.col});\
if(r&&c){O.childNodes.forEach(x=>box(x,A('.rdg-mark[data-datum=\"'+d.datum+'\"]')[0]));O.classList.add('rdg-on');on.push(O)}";

// Steps: `.rdg-step` on the root fades everything but the step's own items (`.rdg-now`)
// and, at half strength, earlier steps' (`.rdg-past`). The control's colours come from
// the custom properties on the root.
const STEPS_STYLE: &str = "\
#@@.rdg-step :is(.rdg-frames,.rdg-legend-item,.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-edge path){opacity:.18}\
#@@.rdg-step :is(.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-edge path).rdg-past{opacity:.5}\
#@@.rdg-step :is(.rdg-legend-item,.rdg-node,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-edge path).rdg-now{opacity:1}\
#@@.rdg-step .rdg-group:not(.rdg-now){opacity:.5}\
#@@:focus,#@@ .rdg-btn:focus:not(:focus-visible){outline:none}\
#@@ .rdg-btn:focus-visible{outline:2px solid var(--rdg-ctxt)}\
#@@ .rdg-ctl>rect{fill:var(--rdg-cbg);fill-opacity:.92;stroke:var(--rdg-cline)}\
#@@.rdg.rdg-off :not(.rdg-ctl *){cursor:auto;-webkit-user-select:auto;user-select:auto;-webkit-touch-callout:default}\
#@@.rdg-off .rdg-ctl>:is(text,.rdg-btn:not([role=switch])){display:none}\
#@@ .rdg-ctl{cursor:grab;-webkit-user-select:none;user-select:none;touch-action:none}\
#@@ .rdg-btn{cursor:pointer}\
#@@ .rdg-ctl.rdg-drag,#@@ .rdg-drag .rdg-btn{cursor:grabbing}\
#@@ .rdg-btn rect{fill:transparent}\
#@@ .rdg-btn path{fill:var(--rdg-cbtn)}\
#@@ .rdg-btn .rdg-ico{fill:none;stroke:var(--rdg-cbtn);stroke-width:2;stroke-linecap:round;stroke-linejoin:round}\
#@@ .rdg-btn:is([aria-pressed=false],[aria-checked=false]) .rdg-ico{stroke:var(--rdg-cline);opacity:.6}\
#@@ .rdg-btn[aria-disabled=true]{opacity:.35;cursor:default}\
#@@ .rdg-ctl text{fill:var(--rdg-ctxt);font-size:10px;letter-spacing:-.8px;text-anchor:middle;font-variant-numeric:tabular-nums}";

const STEPS_EASE: &str = "\
@media (prefers-reduced-motion:no-preference){#@@ :is(.rdg-node,.rdg-edge path,.rdg-label,.rdg-badge,.rdg-dot,.rdg-note,.rdg-frames,.rdg-group,.rdg-legend>*){transition:opacity .15s}}";

// The steps in `data-steps` order; step k lights its arrows (strokes, labels, badges,
// dots, and the shared strokes of a bus they ride), their ends (every part of each), the
// notes that follow them and the legend rows that describe them, earlier steps (without
// rows) at half strength, and raises the step's own items
// with `<use>` copies, in paint order. A control (drawn here, no bytes in the file) sits
// at the first free spot that covers no node, label, badge, title or legend: the top
// corners, then along the top edge, inside the margin the drawing keeps (and there also clear
// of the boxes round its arrows and groups), then 8 and 4 px from the edge and at 0.8 and 0.65
// of its size, then the bottom edge (a tall diagram opens at its top): prev, play/pause, next,
// "k/n", the arrows' animation and a power icon. The ink of any two neighbours, and the slot of
// the widest count, are 11.4 px apart, the least that gives the narrowest icons (5.6 px) each
// a 17 px press area, and end 7.5 px from the pill's ends. It is 20 px high on the screen however the diagram is scaled,
// 28 for a finger, and is dragged by any part of it (`g` the press, `gone` once it moved 4 px,
// which takes the click back; `put` keeps it in the picture). The arrows (ARROWS) stand, march
// their dashes or carry streaks: the line goes pale (mixed with the canvas, not see-through, or
// members that share a line would show darker there) and a full-strength stretch with a fading
// tail runs along it, a group (`w`) of three see-through strokes over the drawn path, each
// shorter than the last (length and strength in the table in `chain`), so it follows hops and
// bends exactly. Their dashes all end at one offset, so they share one animation and delay;
// the path is cut 8 px before a head.
// `chain`, on first use, makes them, and gives every stroke its distance
// along its fan (`s`), by which streaks meet at a junction and go on as one; each fan starts
// at a phase of its own, or the whole picture would blink. `streaks` puts them in and
// flushes the style before it lights them, so they fade in. Switched off, the picture is as
// drawn without effects: the root is `rdg-off`, by which the highlight picks nothing; tab
// stops and tooltips are taken out until it is on again; and the control is only its power
// icon, which stays where it was. Arrow keys, Home and End
// step; Esc or a click on the background goes back to the resting picture; a badge jumps
// to its step. While a step shows, capture listeners keep hover, focus, presses,
// clicks and pins from the highlight; entering or leaving clears the highlight's state through the
// events it already answers (Esc, pointer leaving), sent untrusted so these listeners let
// them pass.
const STEPS_SCRIPT: &[&str] = &["\
var O=R.getAttribute('data-steps').split(' '),n=O.length,k=0,t=null,M=[],q=0,N=Object.create(null),I={},\
PLAY='M8 7v10l8-5z',PAUSE='M8 7h3v10h-3zM13 7h3v10h-3z',T=mk(R,'g',{class:'rdg-raise','pointer-events':'none'}),tips=A('title').filter(x=>x.parentNode!=R).map(x=>[x,x.parentNode]),tabs=A('[tabindex]'),off=false,\
C=mk(R,'g',{class:'rdg-ctl',role:'group','aria-label':'Steps'}),\
pill=mk(C,'rect',{height:20,rx:10}),btn=(x,l,d)=>{var b=mk(C,'g',{class:'rdg-btn',role:'button',tabindex:0,'aria-label':l,transform:'translate('+x+' 1)'});mk(b,'rect',{width:17,height:18,rx:8});b.P=mk(b,'path',{d:d,transform:'translate(0 .6) scale(.7)'});return b},\
bp=btn(1.9,'Previous step','M16 7v10l-8-5z'),bq=btn(18.9,'Play',PLAY),bn=btn(36.6,'Next step','M7 7v10l7-5zM15 7h2v10h-2z'),tx=mk(C,'text',{y:13.5,'aria-live':'polite'}),\
ba=btn(0,'',''),bs=btn(0,'Interactivity','M12 4v8M7.6 6.6a7 7 0 1 0 8.8 0'),tip=mk(bs,'title',{}),tap=mk(ba,'title',{}),w;\
bs.setAttribute('role','switch');[ba,bs].forEach(b=>b.P.setAttribute('class','rdg-ico'));\
A('.rdg-node').forEach(x=>{(N[x.dataset.id]=N[x.dataset.id]||[]).push(x)});A('.rdg-edge').forEach(g=>{I[g.dataset.edge]=O.indexOf(g.dataset.step)});\
if(!R.hasAttribute('tabindex'))R.setAttribute('tabindex','-1');\
tx.textContent=n+'/'+n;try{w=tx.getComputedTextLength()}catch(e){w=0}w=Math.ceil(w||(String(n).length*2+1)*5.2);tx.setAttribute('x',59.9+w/2);w+=114;ba.setAttribute('transform','translate('+(w-44.8)+' 1)');bs.setAttribute('transform','translate('+(w-21.5)+' 1)');\
var vb=R.viewBox.baseVal,VW=vb.width,VH=vb.height,r=R.getBoundingClientRect(),z=Math.min(4,Math.max(.25,r.width?VW/r.width:1))*(matchMedia('(pointer:coarse)').matches?1.4:1),cw,ch,bx=[],at;\
var fill=q=>A(q).forEach(x=>{try{var b=x.getBBox();if(b.width||b.height)bx.push(b)}catch(e){}}),own='.rdg-node,.rdg-label,.rdg-badge,.rdg-legend,.rdg-groups text,:scope>text';\
fill(own+',.rdg-edge path,.rdg-group>rect,:scope>line');\
var free=s=>!bx.some(b=>b.x<s[0]+cw+4&&s[0]-4<b.x+b.width&&b.y<s[1]+ch+4&&s[1]-4<b.y+b.height);\
function fit(f,e,low,m=e*z,y=m){var s=z*f;cw=w*s;ch=20*s;if(low)y=VH-ch-m;var l=[[VW-cw-m,y],[m,y]];for(var x=VW-cw-m-8;x>m;x-=8)l.push([x,y]);var p=l.find(free);return p&&p.concat(s)}\
at=fit(1,0,0,%margin%);if(!at){bx=[];fill(own);at=fit(1,8)||fit(1,4)||fit(.8,4)||fit(.65,4)||fit(1,8,1)||[VW-cw-8*z,8*z,z]}\
function put(x,y){var s=at[2],c=(v,a,b)=>Math.max(a,Math.min(b,v));at[0]=c(x,2-(off?w-23:0)*s,VW-w*s-2);at[1]=c(y,2,VH-20*s-2);C.setAttribute('transform','translate('+at[0]+' '+at[1]+') scale('+s+')')}\
put(at[0],at[1]);\
", ARROWS, "\
var modes=['off'].concat(U.some(u=>u.q)?'dashes':[],'streaks'),mode=%flow%&&modes[2]?'dashes':'off';\
var Z=Math.sqrt(Math.max(1,z)),BG;\
function chain(){var at={},c=0,rgb=v=>v.match(/[\\d.]+/g).slice(0,3).map(Number),P=(u,l)=>{var q=u.p.getPointAtLength(l);return q.x.toFixed(1)+' '+q.y.toFixed(1)},\
join=u=>{u.s=u.b in at?at[u.b]:u.e in at?at[u.e]-u.L:c++*124*Z;if(!(u.b in at))at[u.b]=u.s;if(!(u.e in at))at[u.e]=u.s+u.L;U.forEach(w=>{if(w.s==null&&[w.b,w.e].some(x=>x==u.b||x==u.e))join(w)})};\
BG=rgb(getComputedStyle(pill).fill);U.forEach(u=>{u.k=getComputedStyle(u.p).stroke;u.c='rgb('+rgb(u.k).map((v,i)=>Math.round(v+(BG[i]-v)*.55))+')';u.L=u.p.getTotalLength();u.b=P(u,u.v>0?0:u.L);u.e=P(u,u.v>0?u.L:0);u.E=u.L-(u.p.hasAttribute(u.v>0?'marker-end':'marker-start')?8:0)});U.forEach(u=>{if(u.s==null)join(u)});\
U.forEach((u,i)=>{var T=200*Z,b=u.v<0,x=u.p.cloneNode(),j=1,c=x.getAttribute('d').match(/[A-Z][^A-Z]*/g),len=a=>{x.setAttribute('d',a.join(''));return x.getTotalLength()};['id','class','style','marker-start','marker-end','stroke-dashoffset','stroke-opacity','data-edges'].forEach(a=>x.removeAttribute(a));\
if(u.E<u.L){if(b){while(j<c.length-1&&len(c.slice(0,j+1))<=8)j++;c.splice(0,j,'M'+P(u,8))}else{do c.pop();while(c.length>1&&len(c)>u.E);c.push('L'+P(u,u.E))}}x.setAttribute('d',c.join(''));x.setAttribute('stroke-width',+x.getAttribute('stroke-width')+.8*Z);\
u.w=mk(u.g,'g',{id:R.id+'-w'+i,style:'--t:'+-T+'px;--s:'+(((u.s+(b?u.E:0))%T+T)%T-T)/.11/Z+'ms'});\
[[64,.3],[43,.6],[21,.75]].forEach(l=>{var n=l[0]*Z,y=x.cloneNode();y.setAttribute('stroke-dasharray',b?n+' '+(T-n):'0 '+(T-n)+' '+n+' 0');y.setAttribute('stroke-opacity',0);y.setAttribute('style','--a:'+l[1]+(b?';animation-direction:reverse':''));u.w.append(y)})})}\
function streaks(){if(!BG)chain();U.forEach(u=>{u.w.setAttribute('class','rdg-streak');u.w.style.removeProperty('--d');u.p.after(u.w)});R.getBoundingClientRect();U.forEach(u=>{u.w.classList.add('@@-s');u.p.classList.add('@@-p');u.p.style.setProperty('--c',u.c);u.p.style.setProperty('--k',u.k)})}\
RM.addEventListener('change',()=>paint());\
function light(L,c){var has=s=>ids(s).some(e=>e in L),G=[],ns=[],P,D,B,X,Q,on=x=>{if(x){x.classList.add(c);M.push(x)}};\
for(var e in L){G.push(L[e]);ns.push(L[e].dataset.from,L[e].dataset.to)}\
X=[].concat(...ns.map(i=>N[i]||[]));Q=A('.rdg-note').filter(x=>x.dataset.after in L);\
P=A('.rdg-edge path[data-edges]:not(.rdg-hit)').filter(p=>has(p.dataset.edges));D=A('.rdg-dot').filter(d=>has(d.dataset.edges));B=A('.rdg-label,.rdg-badge').filter(l=>has(l.dataset.edge));\
G.forEach(g=>g.querySelectorAll('path').forEach(on));[P,D,X,Q,B].forEach(l=>l.forEach(on));\
if(c=='rdg-now'){var got=[];[G,P.filter(p=>!(p.parentNode.dataset.edge in L)),D,X,Q,B].forEach(l=>l.forEach(x=>{if(x&&got.indexOf(x)<0)got.push(x)}));rows(got).forEach(on);\
got.sort((a,b)=>a.compareDocumentPosition(b)&2?1:-1).forEach(x=>{x.classList.add('rdg-up');M.push(x);if(!x.id)x.id=R.id+'-s'+q++;mk(T,'use',{href:'#'+x.id})})}}\
function calm(){R.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}));R.dispatchEvent(new MouseEvent('mouseleave'))}\
function turn(){off=!off;stop();set(0);calm();R.classList.toggle('rdg-off',off);tips.forEach(x=>off?x[0].remove():x[1].prepend(x[0]));tabs.forEach(x=>off?x.removeAttribute('tabindex'):x.setAttribute('tabindex',0));put(at[0],at[1]);paint()}\
function set(j){j=Math.max(0,Math.min(n,j));if(!j!=!k)calm();\
k=j;M.forEach(x=>x.classList.remove('rdg-now','rdg-past','rdg-up'));M=[];T.textContent='';R.classList.toggle('rdg-step',k>0);\
if(k){var now={},past={};for(var e in I)if(I[e]>=0&&I[e]<k)(I[e]==k-1?now:past)[e]=R.querySelector('.rdg-edge[data-edge=\"'+e+'\"]');light(past,'rdg-past');light(now,'rdg-now')}paint()}\
function paint(){tx.textContent=k+'/'+n;bs.setAttribute('aria-checked',!off);tip.textContent='Turn interactivity '+(off?'on':'off');pill.setAttribute('x',off?w-23:0);pill.setAttribute('width',off?20:w);var an=RM.matches?'off':mode;move(off?'off':an);\
tap.textContent='Arrow animation: '+an+(RM.matches?' (reduced motion)':'');ba.setAttribute('aria-label',tap.textContent);ba.setAttribute('aria-pressed',an!='off');ba.setAttribute('aria-disabled',RM.matches);\
ba.P.setAttribute('d',{off:'M4 12h15.5',dashes:'M4 12h2.5M9.5 12h2.5M15 12h4.5',streaks:'M10 12h9.5M4 8.5h6M4 15.5h6'}[an]+'M16 8l4 4-4 4');bp.setAttribute('aria-disabled',!k);bn.setAttribute('aria-disabled',k>=n);bq.setAttribute('aria-label',t?'Pause':'Play');bq.P.setAttribute('d',t?PAUSE:PLAY)}\
function stop(){clearInterval(t);t=null}\
function act(b){if(b==bs)return turn();if(b.getAttribute('aria-disabled')=='true')return;if(b==ba){mode=modes[(modes.indexOf(mode)+1)%modes.length];return paint()}if(b!=bq){stop();set(k+(b==bp?-1:1))}else if(t){stop();paint()}else{set(k<n?k+1:1);if(k<n)t=setInterval(()=>{set(k+1);if(k>=n){stop();paint()}},1600);paint()}}\
var up=(v,s)=>v.target.closest?v.target.closest(s):null,quiet=v=>{if(k&&v.isTrusted)v.stopImmediatePropagation()},g=null,gone=false;\
R.addEventListener('pointerdown',v=>{gone=false;g=C.contains(v.target)&&!v.button?[v.clientX,v.clientY,at[0],at[1]]:null},true);\
document.addEventListener('pointermove',v=>{if(!g)return;var x=v.clientX-g[0],y=v.clientY-g[1],c=R.getScreenCTM();if(!gone){if(Math.hypot(x,y)<4)return;gone=true;C.classList.add('rdg-drag');try{C.setPointerCapture(v.pointerId)}catch(e){}}put(g[2]+x/c.a,g[3]+y/c.d)});\
['pointerup','pointercancel'].forEach(e=>document.addEventListener(e,()=>{g=null;C.classList.remove('rdg-drag')}));\
['mouseover','mouseleave','focusin','focusout','pointerdown'].forEach(e=>R.addEventListener(e,quiet,true));\
R.addEventListener('click',v=>{var b=up(v,'.rdg-btn'),g=up(v,'.rdg-badge'),i;\
if(gone){gone=false;v.stopImmediatePropagation()}\
else if(C.contains(v.target)){v.stopImmediatePropagation();if(b)act(b)}\
else if(off)return;\
else if(g&&R.contains(g)&&(i=I[ids(g.dataset.edge)[0]])>=0){v.stopImmediatePropagation();stop();set(i+1)}\
else if(k){v.stopImmediatePropagation();if(!up(v,'[data-edges],.rdg-node,.rdg-edge,.rdg-label,.rdg-legend-item,.rdg-group-title')){stop();set(0)}}},true);\
R.addEventListener('keydown',v=>{if(!v.isTrusted)return;var K=v.key,b=up(v,'.rdg-btn'),f={ArrowLeft:k-1,ArrowRight:k+1,Home:1,End:n}[K];\
if(b&&(K=='Enter'||K==' ')){v.preventDefault();v.stopImmediatePropagation();act(b)}\
else if(off)return;\
else if(f!=null){v.preventDefault();v.stopImmediatePropagation();stop();set(f)}\
else if(k&&K=='Escape'){v.stopImmediatePropagation();stop();set(0)}\
else if(k&&(K=='Enter'||K==' ')){v.preventDefault();v.stopImmediatePropagation()}},true);paint()"];
