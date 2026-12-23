//! The Network tab: a model's species as balls and its connections as sticks,
//! with a legend, a box that describes what the reader points at, and the
//! same network as two tables.

use std::sync::Arc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::network::{self, GROUPS, Network, RADIUS, Sign};

/// What the reader points at or has clicked.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Node(usize),
    Edge(usize),
}

fn sign_class(sign: Sign) -> &'static str {
    match sign {
        Sign::Up => "e-up",
        Sign::Down => "e-down",
        Sign::Flow => "e-flow",
        Sign::Mixed => "e-mixed",
    }
}

fn marker(sign: Sign) -> &'static str {
    match sign {
        Sign::Up => "url(#net-up)",
        Sign::Down => "url(#net-down)",
        Sign::Flow => "url(#net-flow)",
        Sign::Mixed => "url(#net-mixed)",
    }
}

fn sign_word(sign: Sign) -> &'static str {
    match sign {
        Sign::Up => "increases",
        Sign::Down => "decreases",
        Sign::Flow => "becomes",
        Sign::Mixed => "either way",
    }
}

/// Larger networks are listed in the tables, not drawn.
const MAX_DRAWN: usize = 150;

#[component]
pub fn NetworkView(net: Arc<Network>) -> impl IntoView {
    // A network too large to draw is only listed: no layout is made for it.
    let drawn = net.nodes.len() <= MAX_DRAWN;
    let layout = if drawn {
        network::layout(&net)
    } else {
        network::Layout { positions: vec![(0.0, 0.0); net.nodes.len()], width: 1.0, height: 1.0 }
    };
    let (width, height) = (layout.width, layout.height);
    let links = Arc::new(net.links());
    let labels: Arc<Vec<String>> = Arc::new((0..net.nodes.len()).map(|i| net.label(i)).collect());
    let positions = RwSignal::new(layout.positions);
    let paths = {
        let links = links.clone();
        Memo::new(move |_| positions.with(|p| network::edge_paths(&links, p)))
    };

    let picked = RwSignal::new(None::<Pick>);
    let hovered = RwSignal::new(None::<Pick>);
    let focus = move || hovered.get().or(picked.get());
    let toggle = move |p: Pick| picked.update(|c| *c = if *c == Some(p) { None } else { Some(p) });

    // The species typed in the search box.
    let query = RwSignal::new(String::new());
    let found = {
        let net = net.clone();
        Memo::new(move |_| query.with(|q| net.find(q)))
    };
    let searching = move || query.with(|q| !q.trim().is_empty());

    // Whether a node or a connection is part of what is in focus; the rest
    // is faded.
    let node_lit = {
        let links = links.clone();
        move |i: usize| match focus() {
            // While searching, the species found and their neighbours.
            None if searching() => found.with(|f| {
                f.contains(&i) || links.iter().any(|&(a, b)| (f.contains(&a) && b == i) || (f.contains(&b) && a == i))
            }),
            None => true,
            Some(Pick::Node(n)) => n == i || links.iter().any(|&(a, b)| (a == n && b == i) || (b == n && a == i)),
            Some(Pick::Edge(e)) => links.get(e).is_some_and(|&(a, b)| a == i || b == i),
        }
    };
    let edge_lit = {
        let links = links.clone();
        move |j: usize| match focus() {
            None if searching() => found.with(|f| links.get(j).is_some_and(|&(a, b)| f.contains(&a) || f.contains(&b))),
            None => true,
            Some(Pick::Node(n)) => links.get(j).is_some_and(|&(a, b)| a == n || b == n),
            Some(Pick::Edge(e)) => e == j,
        }
    };

    // Dragging a node: the node, where the pointer went down, and whether it
    // has moved far enough to be a drag rather than a click.
    let drag = StoredValue::new(None::<(usize, f64, f64, bool)>);
    let svg_ref = NodeRef::<leptos::svg::Svg>::new();
    let to_drawing = move |x: f64, y: f64| -> Option<(f64, f64)> {
        let svg = svg_ref.get_untracked()?;
        let r = svg.get_bounding_client_rect();
        if r.width() <= 0.0 || r.height() <= 0.0 {
            return None;
        }
        // The drawing is scaled to fit and centred (preserveAspectRatio meet).
        let s = (width / r.width()).max(height / r.height());
        let (ox, oy) = ((r.width() - width / s) / 2.0, (r.height() - height / s) / 2.0);
        Some((
            ((x - r.left() - ox) * s).clamp(RADIUS, width - RADIUS),
            ((y - r.top() - oy) * s).clamp(RADIUS, height - RADIUS),
        ))
    };
    let on_move = move |ev: leptos::ev::PointerEvent| {
        let Some((i, sx, sy, moved)) = drag.get_value() else { return };
        let (x, y) = (ev.client_x() as f64, ev.client_y() as f64);
        if !moved && (x - sx).powi(2) + (y - sy).powi(2) < 16.0 {
            return;
        }
        drag.set_value(Some((i, sx, sy, true)));
        if let Some(p) = to_drawing(x, y) {
            positions.update(|all| all[i] = p);
        }
    };
    let on_up = move |_: leptos::ev::PointerEvent| {
        if let Some((i, _, _, moved)) = drag.get_value() {
            drag.set_value(None);
            if !moved {
                toggle(Pick::Node(i));
            }
        }
    };

    let edges_view = (0..if drawn { net.edges.len() } else { 0 })
        .map(|j| {
            let sign = net.edges[j].sign();
            let lit = edge_lit.clone();
            let lit2 = edge_lit.clone();
            let d = move || paths.with(|p| p[j].clone());
            view! {
                <g class="net-edge" class:dim=move || !lit(j) class:strong=move || focus().is_some() && lit2(j)>
                    <path class=sign_class(sign) d=d marker-end=marker(sign) />
                    <path
                        class="hit"
                        d=d
                        on:pointerenter=move |_| hovered.set(Some(Pick::Edge(j)))
                        on:pointerleave=move |_| hovered.set(None)
                        on:click=move |_| toggle(Pick::Edge(j))
                    />
                </g>
            }
        })
        .collect_view();

    let nodes_view = (0..if drawn { net.nodes.len() } else { 0 })
        .map(|i| {
            let lit = node_lit.clone();
            let lines = network::label_lines(&labels[i]);
            let group = network::group(&net.nodes[i].kind);
            let at = move || positions.with(|p| p[i]);
            view! {
                <g
                    class="net-node"
                    class:dim=move || !lit(i)
                    class:picked=move || picked.get() == Some(Pick::Node(i))
                    class:found=move || found.with(|f| f.contains(&i))
                    tabindex="0"
                    transform=move || { let (x, y) = at(); format!("translate({x:.1} {y:.1})") }
                    on:pointerdown=move |ev: leptos::ev::PointerEvent| {
                        ev.prevent_default();
                        if let Some(el) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                            let _ = el.set_pointer_capture(ev.pointer_id());
                        }
                        drag.set_value(Some((i, ev.client_x() as f64, ev.client_y() as f64, false)));
                    }
                    on:pointerenter=move |_| hovered.set(Some(Pick::Node(i)))
                    on:pointerleave=move |_| hovered.set(None)
                    on:focus=move |_| hovered.set(Some(Pick::Node(i)))
                    on:blur=move |_| hovered.set(None)
                    on:keydown=move |ev: leptos::ev::KeyboardEvent| {
                        if ev.key() == "Enter" || ev.key() == " " {
                            ev.prevent_default();
                            toggle(Pick::Node(i));
                        }
                    }
                >
                    <circle class=format!("ball g{group}") r=RADIUS />
                    <text class="net-label" y=RADIUS + 14.0>
                        {lines.into_iter().enumerate().map(|(k, line)| view! {
                            <tspan x="0" dy=if k == 0 { 0.0 } else { network::LINE_HEIGHT }>{line}</tspan>
                        }).collect_view()}
                    </text>
                </g>
            }
        })
        .collect_view();

    // The legend lists only the groups this network has.
    let mut groups: Vec<usize> = net.nodes.iter().map(|n| network::group(&n.kind)).collect();
    groups.sort_unstable();
    groups.dedup();
    let signs: Vec<Sign> = [Sign::Up, Sign::Down, Sign::Flow, Sign::Mixed]
        .into_iter()
        .filter(|s| net.edges.iter().any(|e| e.sign() == *s))
        .collect();

    let info = {
        let net = net.clone();
        let labels = labels.clone();
        move || match focus() {
            None => view! {
                <p class="net-hint">
                    "Point at a species or a connection to see it here, and click to keep it. "
                    "Drag a species to move it."
                </p>
            }
            .into_any(),
            Some(Pick::Node(i)) => node_info(&net, &labels, i).into_any(),
            Some(Pick::Edge(j)) => edge_info(&net, &labels, j).into_any(),
        }
    };

    let edge_rows = net
        .edges
        .iter()
        .enumerate()
        .map(|(j, e)| {
            let (a, b) = links[j];
            let name = |i: usize| labels.get(i).cloned().unwrap_or_default();
            view! {
                <tr
                    class:picked=move || picked.get() == Some(Pick::Edge(j))
                    on:click=move |_| toggle(Pick::Edge(j))
                >
                    <td>{name(a)}</td>
                    <td><span class=format!("sign {}", sign_class(e.sign()))>{e.sign.clone()}</span> " " {e.relation.clone()}</td>
                    <td>{name(b)}</td>
                    <td><code>{e.term.clone()}</code></td>
                    <td>{e.location.clone()}</td>
                </tr>
            }
        })
        .collect_view();
    let node_rows = net
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            view! {
                <tr
                    class:picked=move || picked.get() == Some(Pick::Node(i))
                    on:click=move |_| toggle(Pick::Node(i))
                >
                    <td>{labels[i].clone()}</td>
                    <td><code>{n.symbol.clone()}</code></td>
                    <td>{n.kind.clone()}</td>
                    <td>{n.compartment.clone()}</td>
                    <td>{n.note.clone()}</td>
                </tr>
            }
        })
        .collect_view();

    let model = &net.model;
    let heading = [model.name.as_str(), model.formalism.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let coverage = match net.coverage.as_str() {
        "derived" => String::new(),
        "complete" => "Every interaction term of the model is listed.".to_string(),
        "partial" => "Only part of the model is listed.".to_string(),
        "none" => "No connections could be read from this model.".to_string(),
        other => other.to_string(),
    };

    view! {
        <div class="network">
            <p class="note">
                "Which species changes which, worked out by this page from the model's reactions "
                "and rules. It has not been checked against the paper: read how below."
            </p>
            {(!heading.is_empty()).then(|| view! { <h3>{heading}</h3> })}
            {(!model.scope.is_empty()).then(|| view! { <p>{model.scope.clone()}</p> })}
            <p class="net-counts">
                {format!("{} species, {} connections. ", net.nodes.len(), net.edges.len())}
                {coverage}
                {(!net.coverage_note.is_empty()).then(|| view! {
                    " "
                    <details class="inline">
                        <summary>"What is left out"</summary>
                        <p>{net.coverage_note.clone()}</p>
                    </details>
                })}
            </p>

            {drawn.then(|| view! {
                <div class="net-find">
                    <input
                        type="search"
                        placeholder="Find a species"
                        aria-label="Find a species in the network"
                        prop:value=move || query.get()
                        on:input=move |ev| {
                            query.set(event_target_value(&ev));
                            picked.set(None);
                        }
                        on:keydown=move |ev: leptos::ev::KeyboardEvent| match ev.key().as_str() {
                            "Enter" => {
                                if let Some(first) = found.with(|f| f.first().copied()) {
                                    picked.set(Some(Pick::Node(first)));
                                }
                            }
                            "Escape" => {
                                query.set(String::new());
                                picked.set(None);
                            }
                            _ => {}
                        }
                    />
                    <span class="net-find-count">
                        {move || {
                            if !searching() {
                                return String::new();
                            }
                            match found.with(Vec::len) {
                                0 => "No species matches.".to_string(),
                                1 => "1 species: press Enter to show it.".to_string(),
                                n => format!("{n} species: press Enter to show the first."),
                            }
                        }}
                    </span>
                </div>
            })}
            <div class="net-legend">
                {groups.into_iter().map(|g| view! {
                    <span class="key">
                        <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
                            <circle class=format!("ball g{g}") cx="7" cy="7" r="6" />
                        </svg>
                        {GROUPS[g]}
                    </span>
                }).collect_view()}
                {signs.into_iter().map(|s| view! {
                    <span class="key">
                        <svg width="34" height="14" viewBox="0 0 34 14" aria-hidden="true">
                            <g class="net-edge">
                                <path class=sign_class(s) d="M 2 7 L 28 7" marker-end=marker(s) />
                            </g>
                        </svg>
                        {sign_word(s)}
                    </span>
                }).collect_view()}
            </div>

            {(!drawn).then(|| view! {
                <p class="note">
                    {format!("Too many species to draw ({}, more than {MAX_DRAWN}): the connections are listed below.", net.nodes.len())}
                </p>
            })}
            <div class="net-main" class:hidden=!drawn>
                <div class="net-figure">
                    <svg
                        node_ref=svg_ref
                        class="net-svg"
                        viewBox=format!("0 0 {width:.0} {height:.0}")
                        style:max-width=format!("{width:.0}px")
                        role="img"
                        aria-label=format!("Network of {} species and {} connections", net.nodes.len(), net.edges.len())
                        on:pointermove=on_move
                        on:pointerup=on_up
                        on:pointercancel=on_up
                    >
                        <defs>
                            <marker id="net-up" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto">
                                <path class="m-up" d="M 0 0 L 10 5 L 0 10 z" />
                            </marker>
                            <marker id="net-down" viewBox="0 0 10 10" refX="6" refY="5" markerWidth="6" markerHeight="6" orient="auto">
                                <rect class="m-down" x="3" y="0" width="3" height="10" />
                            </marker>
                            <marker id="net-flow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto">
                                <path class="m-flow" d="M 1 1 L 9 5 L 1 9" />
                            </marker>
                            <marker id="net-mixed" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto">
                                <circle class="m-mixed" cx="5" cy="5" r="3.5" />
                            </marker>
                        </defs>
                        <rect class="net-bg" width=width height=height on:click=move |_| picked.set(None) />
                        {edges_view}
                        {nodes_view}
                    </svg>
                </div>
                <aside class="net-info" aria-live="polite">{info}</aside>
            </div>

            {(!net.flags.is_empty()).then(|| view! {
                <details class="net-table">
                    <summary>
                    {if net.derived { "How this was worked out".to_string() } else { format!("Notes for reviewers ({})", net.flags.len()) }}
                </summary>
                    <ul>{net.flags.iter().map(|f| view! { <li>{f.clone()}</li> }).collect_view()}</ul>
                </details>
            })}
            <details class="net-table">
                <summary>{format!("Connections ({})", net.edges.len())}</summary>
                <table class="counts">
                    <tr><th>"From"</th><th>"Effect"</th><th>"To"</th><th>"Model term"</th><th>"Where"</th></tr>
                    {edge_rows}
                </table>
            </details>
            <details class="net-table">
                <summary>{format!("Species ({})", net.nodes.len())}</summary>
                <table class="counts">
                    <tr><th>"Name"</th><th>"Symbol"</th><th>"Kind"</th><th>"Compartment"</th><th>"Note"</th></tr>
                    {node_rows}
                </table>
            </details>
        </div>
    }
}

fn node_info(net: &Network, labels: &[String], i: usize) -> impl IntoView + use<> {
    let n = &net.nodes[i];
    let links = net.links();
    let line = |j: usize, other: usize, out: bool| {
        let e = &net.edges[j];
        let text = if out {
            format!("{} {}", e.relation, labels.get(other).map_or("", |l| l.as_str()))
        } else {
            format!("{} {}", labels.get(other).map_or("", |l| l.as_str()), e.relation)
        };
        view! { <li><span class=format!("sign {}", sign_class(e.sign()))>{e.sign.clone()}</span> " " {text}</li> }
    };
    let outgoing: Vec<_> = links.iter().enumerate().filter(|(_, l)| l.0 == i).map(|(j, l)| line(j, l.1, true)).collect();
    let incoming: Vec<_> = links.iter().enumerate().filter(|(_, l)| l.1 == i && l.0 != i).map(|(j, l)| line(j, l.0, false)).collect();
    view! {
        <h4>{labels[i].clone()}</h4>
        <dl class="meta">
            {[("Symbol", n.symbol.clone()), ("Kind", n.kind.clone()), ("Compartment", n.compartment.clone())]
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| view! { <dt>{k}</dt><dd>{v}</dd> })
                .collect_view()}
        </dl>
        {(!n.note.is_empty()).then(|| view! { <p>{n.note.clone()}</p> })}
        {(!outgoing.is_empty()).then(|| view! { <p class="net-sub">"Acts on"</p><ul>{outgoing}</ul> })}
        {(!incoming.is_empty()).then(|| view! { <p class="net-sub">"Acted on by"</p><ul>{incoming}</ul> })}
    }
}

fn edge_info(net: &Network, labels: &[String], j: usize) -> impl IntoView + use<> {
    let e = &net.edges[j];
    let (a, b) = net.links()[j];
    let name = |i: usize| labels.get(i).cloned().unwrap_or_default();
    view! {
        <h4>
            {name(a)} " "
            <span class=format!("sign {}", sign_class(e.sign()))>{e.relation.clone()}</span>
            " " {name(b)}
        </h4>
        <p>{e.detail.clone()}</p>
        <dl class="meta">
            {[("Term", e.term.clone()), ("Where", e.location.clone()), ("From", e.basis.clone())]
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| {
                    let code = k == "Term";
                    view! {
                        <dt>{k}</dt>
                        <dd>{if code { view! { <code>{v}</code> }.into_any() } else { v.into_any() }}</dd>
                    }
                })
                .collect_view()}
        </dl>
    }
}
