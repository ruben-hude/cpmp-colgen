//! Génère les rapports SVG de la génération de colonnes : convergence,
//! niveaux d’ouverture des sites et affectations fractionnaires des clients.
//! Vérifie les valeurs de la solution avant de rendre et d’écrire le graphique.

use crate::colgen::{ColGenFrame, ColGenIteration, ColGenResult};
use crate::instance::Instance;
use std::fs;
use std::path::Path;

const COLORS: [&str; 12] = [
    "#4e79a7", "#f28e2b", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
    "#9c755f", "#bab0ab", "#2f4b7c", "#a05195",
];

/// Écrit le rapport SVG de la solution de génération de colonnes.
pub fn write_svg_report(
    instance: &Instance,
    result: &ColGenResult,
    path: impl AsRef<Path>,
) -> Result<(), String> {
    let path = path.as_ref();
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Impossible de créer {}: {e}", parent.display()))?;
    }
    fs::write(path, render_svg(instance, result)?)
        .map_err(|e| format!("Impossible d'écrire {}: {e}", path.display()))
}

/// Écrit le visualiseur HTML des solutions enregistrées à chaque itération.
pub fn write_iteration_viewer(
    instance: &Instance,
    result: &ColGenResult,
    path: impl AsRef<Path>,
) -> Result<(), String> {
    let path = path.as_ref();
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Impossible de créer {}: {e}", parent.display()))?;
    }
    fs::write(path, render_iteration_viewer(instance, &result.frames)?)
        .map_err(|e| format!("Impossible d'écrire {}: {e}", path.display()))
}

fn render_iteration_viewer(instance: &Instance, frames: &[ColGenFrame]) -> Result<String, String> {
    if frames.is_empty() {
        return Err("Aucune solution d'itération à afficher.".to_string());
    }
    for frame in frames {
        if frame.site_levels.len() != instance.num_sites
            || frame.allocations.len() != instance.num_clients
            || !frame.lp_objective.is_finite()
            || frame.site_levels.iter().any(|value| !value.is_finite())
            || frame.allocations.iter().flatten().any(|&(site, value)| {
                site >= instance.num_sites || !value.is_finite() || value < 0.0
            })
        {
            return Err("Données de solution invalides pour la vue par itération.".to_string());
        }
    }

    let width = 1050.0;
    let height = (instance
        .num_clients
        .max(instance.num_sites)
        .saturating_sub(1) as f64
        * 46.0
        + 170.0)
        .max(500.0);
    let client_x = 235.0;
    let site_x = 815.0;
    let client_ys = node_positions(instance.num_clients, height);
    let site_ys = node_positions(instance.num_sites, height);
    let title = escape_xml(&instance.name);

    let mut html = format!(
        r##"<!doctype html>
<html lang="fr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Itérations de génération de colonnes — {title}</title>
<style>
body {{ margin: 0; padding: 24px; color: #202124; background: #f8f9fa; font-family: sans-serif; }}
main {{ max-width: 1200px; margin: auto; }}
h1 {{ margin: 0 0 8px; font-size: 1.5rem; }}
.subtitle {{ color: #5f6368; }}
.controls {{ display: flex; align-items: center; gap: 12px; margin: 20px 0 10px; }}
input[type=range] {{ flex: 1; min-width: 100px; }}
output {{ min-width: 240px; font-variant-numeric: tabular-nums; }}
button {{ padding: 7px 12px; cursor: pointer; }}
svg {{ display: block; width: 100%; height: auto; background: white; border: 1px solid #dadce0; }}
.legend {{ margin: 8px 0 16px; color: #5f6368; font-size: 0.9rem; }}
@media (max-width: 650px) {{ body {{ padding: 12px; }} .controls {{ flex-wrap: wrap; }} output {{ min-width: 100%; }} }}
</style>
</head>
<body>
<main>
<h1>Solutions par itération — {title}</h1>
<div class="subtitle">Clients : {} · Entrepôts candidats : {} · p = {}</div>
<div class="controls">
  <button id="previous" type="button" aria-label="Itération précédente">←</button>
  <input id="iteration" type="range" min="0" max="{}" value="0" aria-label="Choisir l'itération">
  <button id="next" type="button" aria-label="Itération suivante">→</button>
  <output id="summary" for="iteration"></output>
</div>
<div class="legend">Les positions des clients et entrepôts restent fixes. La couleur d'une liaison identifie l'entrepôt; son épaisseur représente la fraction d'affectation. Un contour rouge indique une couverture incomplète à cette itération.</div>
<svg id="map" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="img" aria-label="Affectations fractionnaires par itération">
<rect width="{width}" height="{height}" fill="#ffffff"/>
<text x="50" y="38" font-size="16" font-weight="700">Clients</text>
<text x="780" y="38" font-size="16" font-weight="700">Entrepôts</text>
<g id="edges"></g>
"##,
        instance.num_clients,
        instance.num_sites,
        instance.p,
        frames.len() - 1,
    );

    for (client, &y) in client_ys.iter().enumerate() {
        html.push_str(&format!(
            r##"<circle id="client-node-{client}" cx="{client_x}" cy="{y:.2}" r="11" fill="#dbeafe" stroke="#1f2937" stroke-width="2"/>
<text id="client-label-{client}" x="50" y="{:.2}" dominant-baseline="middle" font-size="13">Client {}</text>
"##,
            y,
            client + 1,
        ));
    }
    for (site, &y) in site_ys.iter().enumerate() {
        html.push_str(&format!(
            r##"<circle id="site-node-{site}" cx="{site_x}" cy="{y:.2}" r="12" fill="{}" fill-opacity="0.35" stroke="{}" stroke-width="2"/>
<text id="site-label-{site}" x="840" y="{:.2}" dominant-baseline="middle" font-size="13">Entrepôt {} · y = 0.000</text>
"##,
            color_for(site),
            color_for(site),
            y,
            site + 1,
        ));
    }
    html.push_str("</svg>\n</main>\n<script>\n");

    html.push_str("const iterationFrames = [");
    for (index, frame) in frames.iter().enumerate() {
        if index > 0 {
            html.push(',');
        }
        html.push_str(&format!(
            r#"{{iteration:{},objective:{:.12},columns:{},sites:["#,
            frame.iteration, frame.lp_objective, frame.columns
        ));
        for (site, level) in frame.site_levels.iter().enumerate() {
            if site > 0 {
                html.push(',');
            }
            html.push_str(&format!("{level:.12}"));
        }
        html.push_str("],assignments:[");
        let mut first = true;
        for (client, sites) in frame.allocations.iter().enumerate() {
            for &(site, value) in sites {
                if !first {
                    html.push(',');
                }
                first = false;
                html.push_str(&format!("[{client},{site},{value:.12}]"));
            }
        }
        html.push_str("]}");
    }
    html.push_str("];\n");
    html.push_str(&format!(
        "const clientYs = [{}];\nconst siteYs = [{}];\nconst siteColors = [{}];\n",
        client_ys
            .iter()
            .map(|y| format!("{y:.2}"))
            .collect::<Vec<_>>()
            .join(","),
        site_ys
            .iter()
            .map(|y| format!("{y:.2}"))
            .collect::<Vec<_>>()
            .join(","),
        (0..instance.num_sites)
            .map(|site| format!("'{}'", color_for(site)))
            .collect::<Vec<_>>()
            .join(","),
    ));
    html.push_str(
        r##"const slider = document.getElementById('iteration');
const summary = document.getElementById('summary');
const edgeLayer = document.getElementById('edges');
const svgNs = 'http://www.w3.org/2000/svg';
function showFrame(index) {
  const frame = iterationFrames[index];
  edgeLayer.replaceChildren();
  const coverage = Array(clientYs.length).fill(0);
  for (const [client, site, amount] of frame.assignments) {
    coverage[client] += amount;
    const edge = document.createElementNS(svgNs, 'line');
    edge.setAttribute('x1', '250');
    edge.setAttribute('y1', clientYs[client]);
    edge.setAttribute('x2', '800');
    edge.setAttribute('y2', siteYs[site]);
    edge.setAttribute('stroke', siteColors[site]);
    edge.setAttribute('stroke-width', String(1 + 4 * Math.min(amount, 1)));
    edge.setAttribute('stroke-opacity', String(0.25 + 0.75 * Math.min(amount, 1)));
    const tip = document.createElementNS(svgNs, 'title');
    tip.textContent = `Client ${client + 1} → entrepôt ${site + 1} : ${(100 * amount).toFixed(1)} %`;
    edge.appendChild(tip);
    edgeLayer.appendChild(edge);
  }
  for (let client = 0; client < coverage.length; client++) {
    const node = document.getElementById(`client-node-${client}`);
    node.setAttribute('stroke', coverage[client] < 0.99999 ? '#d93025' : '#1f2937');
    node.setAttribute('fill-opacity', String(0.35 + 0.65 * Math.min(coverage[client], 1)));
    document.getElementById(`client-label-${client}`).textContent =
      `Client ${client + 1} · ${(100 * coverage[client]).toFixed(0)} %`;
  }
  for (let site = 0; site < frame.sites.length; site++) {
    const level = frame.sites[site];
    document.getElementById(`site-node-${site}`).setAttribute('fill-opacity', String(0.2 + 0.8 * Math.min(level, 1)));
    document.getElementById(`site-label-${site}`).textContent =
      `Entrepôt ${site + 1} · y = ${level.toFixed(3)}`;
  }
  summary.textContent = `Itération ${frame.iteration} · objectif ${frame.objective.toFixed(4)} · ${frame.columns} colonnes`;
  slider.value = String(index);
}
slider.addEventListener('input', () => showFrame(Number(slider.value)));
document.getElementById('previous').addEventListener('click', () => {
  slider.value = String(Math.max(0, Number(slider.value) - 1));
  showFrame(Number(slider.value));
});
document.getElementById('next').addEventListener('click', () => {
  slider.value = String(Math.min(iterationFrames.length - 1, Number(slider.value) + 1));
  showFrame(Number(slider.value));
});
showFrame(0);
"##,
    );
    html.push_str("</script>\n</body>\n</html>\n");
    Ok(html)
}

fn node_positions(count: usize, height: f64) -> Vec<f64> {
    if count <= 1 {
        return vec![height / 2.0; count];
    }
    let top = 70.0;
    let bottom = height - 45.0;
    (0..count)
        .map(|index| top + index as f64 * (bottom - top) / (count - 1) as f64)
        .collect()
}

fn render_svg(instance: &Instance, result: &ColGenResult) -> Result<String, String> {
    if result.pool.len() != result.lp_solution.z_values.len() {
        return Err(
            "Le nombre de colonnes ne correspond pas aux valeurs fractionnaires.".to_string(),
        );
    }

    let mut site_levels = vec![0.0; instance.num_sites];
    let mut allocations = vec![vec![0.0; instance.num_sites]; instance.num_clients];
    for (cluster, &weight) in result.pool.iter().zip(&result.lp_solution.z_values) {
        if cluster.site >= instance.num_sites || !weight.is_finite() || weight < -1e-8 {
            return Err("Valeur fractionnaire invalide dans la solution du RMP.".to_string());
        }
        if weight <= 1e-10 {
            continue;
        }
        site_levels[cluster.site] += weight;
        for &client in &cluster.clients {
            if client >= instance.num_clients {
                return Err(format!(
                    "Client {} hors limites dans la solution LP.",
                    client + 1
                ));
            }
            allocations[client][cluster.site] += weight;
        }
    }
    for (client, values) in allocations.iter().enumerate() {
        let total: f64 = values.iter().sum();
        if (total - 1.0).abs() > 1e-5 {
            return Err(format!(
                "Les affectations fractionnaires du client {} totalisent {total:.8}, pas 1.",
                client + 1
            ));
        }
    }

    let open_sites: Vec<usize> = site_levels
        .iter()
        .enumerate()
        .filter_map(|(site, &level)| (level > 1e-6).then_some(site))
        .collect();
    let legend_rows = open_sites.len().div_ceil(5);
    let grid_y = 455.0 + legend_rows as f64 * 46.0;
    let grid_rows = instance.num_clients.div_ceil(10);
    let height = (grid_y + grid_rows as f64 * 44.0 + 55.0).max(760.0);

    let mut svg = String::new();
    svg.push_str(&format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1100 {height}">
<style>
text {{ font-family: sans-serif; fill: #202124; }}
.title {{ font-size: 26px; font-weight: 700; }}
.subtitle {{ font-size: 14px; fill: #5f6368; }}
.panel-title {{ font-size: 17px; font-weight: 700; }}
.axis {{ font-size: 12px; fill: #5f6368; }}
.client {{ font-size: 12px; font-weight: 600; }}
</style>
<rect width="1100" height="{height}" fill="#ffffff"/>
<text x="50" y="46" class="title">Génération de colonnes — {}</text>
<text x="50" y="72" class="subtitle">{} clients · {} sites candidats · p = {}</text>
"##,
        escape_xml(&instance.name),
        instance.num_clients,
        instance.num_sites,
        instance.p,
    ));

    draw_chart(
        &mut svg,
        "Objectif LP",
        &result
            .history
            .iter()
            .map(|step| step.lp_objective)
            .collect::<Vec<_>>(),
        &result.history,
        50.0,
        105.0,
        475.0,
        230.0,
        COLORS[0],
    );
    draw_chart(
        &mut svg,
        "Coût réduit minimum",
        &result
            .history
            .iter()
            .map(|step| step.min_reduced_cost)
            .collect::<Vec<_>>(),
        &result.history,
        575.0,
        105.0,
        475.0,
        230.0,
        COLORS[2],
    );

    svg.push_str(&format!(
        r#"<text x="50" y="366" class="subtitle">Convergence : {} · Itérations : {} · Colonnes générées : {} · Colonnes finales : {}</text>
<text x="50" y="389" class="subtitle">Objectif LP final : {:.4} · Sites fractionnaires actifs : {}</text>
<text x="50" y="421" class="panel-title">Niveaux d'ouverture fractionnaires yⱼ</text>
"#,
        if result.converged { "oui" } else { "non" },
        result.iterations,
        result.columns_generated,
        result.total_columns,
        result.lp_objective,
        open_sites.len(),
    ));

    if open_sites.is_empty() {
        svg.push_str(
            r#"<text x="50" y="451" class="subtitle">Aucun site actif dans la solution LP.</text>"#,
        );
    } else {
        for (index, &site) in open_sites.iter().enumerate() {
            let x = 50.0 + (index % 5) as f64 * 205.0;
            let y = 455.0 + (index / 5) as f64 * 46.0;
            let level = site_levels[site].clamp(0.0, 1.0);
            svg.push_str(&format!(
                r##"<text x="{x}" y="{}" class="subtitle">Site {} · y = {:.3}</text>
<rect x="{x}" y="{}" width="150" height="9" rx="4" fill="#e8eaed"/>
<rect x="{x}" y="{}" width="{:.2}" height="9" rx="4" fill="{}"/>
"##,
                y + 15.0,
                site + 1,
                site_levels[site],
                y + 21.0,
                y + 21.0,
                150.0 * level,
                color_for(site),
            ));
        }
    }

    svg.push_str(&format!(
        r#"<text x="50" y="{}" class="panel-title">Affectations fractionnaires par client</text>
"#,
        grid_y - 15.0
    ));
    for (client, values) in allocations.iter().enumerate() {
        let col = client % 10;
        let row = client / 10;
        let x = 50.0 + col as f64 * 100.0;
        let y = grid_y + row as f64 * 44.0;
        svg.push_str(&format!(
            r#"<text x="{}" y="{}" class="client">Client {}</text>
"#,
            x + 3.0,
            y + 12.0,
            client + 1,
        ));

        let total: f64 = values.iter().sum();
        let mut segment_x = x + 3.0;
        for (site, &value) in values.iter().enumerate() {
            if value <= 1e-6 {
                continue;
            }
            let segment_width = 88.0 * value / total;
            svg.push_str(&format!(
                r#"<rect x="{segment_x:.2}" y="{}" width="{segment_width:.2}" height="15" fill="{}">
<title>Client {} — site {} : {:.1}%</title>
</rect>
"#,
                y + 17.0,
                color_for(site),
                client + 1,
                site + 1,
                value * 100.0,
            ));
            segment_x += segment_width;
        }
    }

    svg.push_str("</svg>\n");
    Ok(svg)
}

fn draw_chart(
    svg: &mut String,
    title: &str,
    values: &[f64],
    history: &[ColGenIteration],
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    color: &str,
) {
    svg.push_str(&format!(
        r#"<text x="{x}" y="{}" class="panel-title">{}</text>
"#,
        y + 20.0,
        title
    ));
    let left = x + 48.0;
    let top = y + 34.0;
    let chart_width = width - 65.0;
    let chart_height = height - 75.0;
    let bottom = top + chart_height;
    svg.push_str(&format!(
        r##"<rect x="{left}" y="{top}" width="{chart_width}" height="{chart_height}" fill="#fafafa" stroke="#dadce0"/>
"##
    ));

    if values.is_empty() {
        svg.push_str(&format!(
            r#"<text x="{}" y="{}" class="axis">Aucune itération</text>
"#,
            left + 10.0,
            top + 24.0
        ));
        return;
    }

    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let range = (max - min).max(1e-9);
    for step in 0..=4 {
        let fraction = step as f64 / 4.0;
        let grid_y = top + fraction * chart_height;
        let value = max - fraction * range;
        svg.push_str(&format!(
            r##"<line x1="{left}" y1="{grid_y}" x2="{}" y2="{grid_y}" stroke="#e8eaed"/>
<text x="{}" y="{}" text-anchor="end" class="axis">{value:.2}</text>
"##,
            left + chart_width,
            left - 7.0,
            grid_y + 4.0,
        ));
    }

    let points = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x_pos =
                left + index as f64 / values.len().saturating_sub(1).max(1) as f64 * chart_width;
            let y_pos = bottom - (value - min) / range * chart_height;
            format!("{x_pos:.2},{y_pos:.2}")
        })
        .collect::<Vec<_>>()
        .join(" ");
    let first_iteration = history.first().map_or(1, |step| step.iteration);
    let last_iteration = history.last().map_or(0, |step| step.iteration);
    svg.push_str(&format!(
        r#"<polyline points="{points}" fill="none" stroke="{color}" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"/>
"#
    ));
    for (index, value) in values.iter().enumerate() {
        let x_pos =
            left + index as f64 / values.len().saturating_sub(1).max(1) as f64 * chart_width;
        let y_pos = bottom - (value - min) / range * chart_height;
        let step = &history[index];
        svg.push_str(&format!(
            r#"<circle cx="{x_pos:.2}" cy="{y_pos:.2}" r="4" fill="{color}"><title>Itération {} : {:.4} · {} colonnes · RMP faisable : {}</title></circle>
"#,
            step.iteration,
            value,
            step.columns,
            if step.feasible_without_artificials { "oui" } else { "non" },
        ));
    }
    svg.push_str(&format!(
        r#"<text x="{left}" y="{}" class="axis">Itération {first_iteration}</text>
<text x="{}" y="{}" text-anchor="end" class="axis">Itération {}</text>
"#,
        bottom + 22.0,
        left + chart_width,
        bottom + 22.0,
        last_iteration,
    ));
}

fn color_for(site: usize) -> &'static str {
    COLORS[site % COLORS.len()]
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
