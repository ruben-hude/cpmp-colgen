//! Construit le pool initial de clusters et orchestre la génération de
//! colonnes : résolution du maître restreint, pricing, ajout de colonnes et
//! arrêt selon les coûts réduits ou la limite d’itérations.

use crate::cluster::Cluster;
use crate::instance::Instance;
use crate::pricing::{price_all_sites, PricingSolver};
use crate::rmp::{RestrictedMasterProblem, RmpLpSolution};
use std::time::Instant;

/// Paramètres de l'algorithme de génération de colonnes.
#[derive(Debug, Clone)]
pub struct ColGenConfig {
    /// Méthode utilisée pour résoudre les sous-problèmes de sac à dos
    pub pricing_solver: PricingSolver,
    /// `false` : ajoute uniquement le meilleur cluster global k*.
    /// `true`  : ajoute tous les clusters de coût réduit négatif (jusqu'à 1 par site j ∈ J).
    pub multi_column: bool,
    /// Si défini, limite à cette taille le lot des meilleures colonnes exactes négatives.
    pub column_batch_size: Option<usize>,
    /// Poids des duales courantes dans le lissage utilisé pour guider le pricing.
    /// `1.0` désactive le lissage; le certificat d'arrêt utilise toujours les duales exactes.
    pub dual_smoothing: f64,
    /// Borne inférieure valide optionnelle, par exemple la relaxation compacte.
    pub compact_lower_bound: Option<f64>,
    /// Seuil d'arrêt : on arrête dès que min c_bar_j >= -tolerance
    pub tolerance: f64,
    /// Nombre maximal d'itérations du problème maître
    pub max_iterations: usize,
    /// Afficher la trace d'exécution itération par itération
    pub verbose: bool,
    /// Conserver l'historique et les solutions d'itération pour la visualisation.
    pub record_iteration_data: bool,
}

impl Default for ColGenConfig {
    fn default() -> Self {
        Self {
            pricing_solver: PricingSolver::Auto,
            multi_column: false,
            column_batch_size: None,
            dual_smoothing: 1.0,
            compact_lower_bound: None,
            tolerance: 1e-3,
            max_iterations: 1_000,
            verbose: false,
            record_iteration_data: false,
        }
    }
}

/// Résultat complet de la résolution par génération de colonnes.
#[derive(Debug, Clone)]
pub struct ColGenResult {
    /// Objectif du RMP courant, borne supérieure du maître complet jusqu'à certification.
    pub lp_objective: f64,
    /// Réservoir complet K' des clusters générés
    pub pool: Vec<Cluster>,
    /// Dernière solution LP du RMP (variables primales z_k et duales α, β, γ)
    pub lp_solution: RmpLpSolution,
    /// Nombre d'itérations exécutées
    pub iterations: usize,
    /// Nombre de nouvelles colonnes ajoutées pendant le pricing
    pub columns_generated: usize,
    /// Nombre total de colonnes dans K' à la fin
    pub total_columns: usize,
    /// Vrai si le critère exact de coûts réduits a été atteint.
    pub converged: bool,
    /// Vrai si l'objectif LP est certifié par les coûts réduits ou par une borne inférieure égale.
    pub objective_certified: bool,
    /// Vrai si la borne compacte fournie égale l'objectif final du RMP à la tolérance près.
    pub lower_bound_certified: bool,
    /// Coût réduit minimal recalculé avec les duales du RMP final.
    pub final_min_reduced_cost: f64,
    /// Temps cumulé passé à construire et résoudre les RMP, incluant la résolution finale.
    pub rmp_ms: f64,
    /// Temps cumulé passé au pricing exact et lissé, incluant le certificat final.
    pub pricing_ms: f64,
    /// Évolution du maître et des coûts réduits; vide si non demandé.
    pub history: Vec<ColGenIteration>,
    /// Solutions du maître à afficher; vide si non demandé.
    pub frames: Vec<ColGenFrame>,
    /// Temps de calcul total en millisecondes
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone)]
pub struct ColGenIteration {
    /// Numéro de l’itération.
    pub iteration: usize,
    /// Valeur objectif du maître restreint.
    pub lp_objective: f64,
    /// Coût réduit minimal trouvé au pricing.
    pub min_reduced_cost: f64,
    /// Nombre de colonnes présentes dans le maître restreint.
    pub columns: usize,
    /// Indique si la solution n’utilise aucune variable artificielle.
    pub feasible_without_artificials: bool,
}

#[derive(Debug, Clone)]
pub struct ColGenFrame {
    /// Numéro de l’itération représentée.
    pub iteration: usize,
    /// Valeur objectif du maître restreint.
    pub lp_objective: f64,
    /// Nombre de colonnes présentes dans le maître restreint.
    pub columns: usize,
    /// Niveau d’ouverture fractionnaire de chaque site.
    pub site_levels: Vec<f64>,
    /// Pour chaque client, paires (site, fraction affectée).
    pub allocations: Vec<Vec<(usize, f64)>>,
}

fn smooth_duals(
    current: &RmpLpSolution,
    previous: &RmpLpSolution,
    current_weight: f64,
) -> RmpLpSolution {
    let previous_weight = 1.0 - current_weight;
    let blend = |current: f64, previous: f64| current_weight * current + previous_weight * previous;

    RmpLpSolution {
        objective: current.objective,
        z_values: current.z_values.clone(),
        alpha: current
            .alpha
            .iter()
            .zip(&previous.alpha)
            .map(|(&current, &previous)| blend(current, previous))
            .collect(),
        beta: blend(current.beta, previous.beta),
        gamma: current
            .gamma
            .iter()
            .zip(&previous.gamma)
            .map(|(&current, &previous)| blend(current, previous))
            .collect(),
        is_feasible_without_artificials: current.is_feasible_without_artificials,
    }
}

fn build_frame(
    instance: &Instance,
    clusters: &[Cluster],
    lp_solution: &RmpLpSolution,
    iteration: usize,
) -> ColGenFrame {
    let mut site_levels = vec![0.0; instance.num_sites];
    let mut allocations = vec![vec![0.0; instance.num_sites]; instance.num_clients];
    for (cluster, &weight) in clusters.iter().zip(&lp_solution.z_values) {
        if weight <= 1e-10 {
            continue;
        }
        site_levels[cluster.site] += weight;
        for &client in &cluster.clients {
            allocations[client][cluster.site] += weight;
        }
    }

    ColGenFrame {
        iteration,
        lp_objective: lp_solution.objective,
        columns: clusters.len(),
        site_levels,
        allocations: allocations
            .into_iter()
            .map(|values| {
                values
                    .into_iter()
                    .enumerate()
                    .filter(|&(_, value)| value > 1e-10)
                    .collect()
            })
            .collect(),
    }
}

/// Génère un ensemble initial K'_0 de clusters admissibles par une heuristique gloutonne.
/// Même si K'_0 est incomplet, les variables artificielles du RMP garantissent la faisabilité.
pub fn generate_initial_clusters(instance: &Instance) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();

    // 1. Pour chaque site candidat j, remplir gloutonnement par distance croissante
    for site in 0..instance.num_sites {
        let mut order: Vec<usize> = (0..instance.num_clients).collect();
        order.sort_by(|&a, &b| instance.distances[a][site].total_cmp(&instance.distances[b][site]));

        let mut remaining_cap = instance.capacities[site];
        let mut chosen = Vec::new();
        for i in order {
            if instance.demands[i] <= remaining_cap + 1e-9 {
                chosen.push(i);
                remaining_cap -= instance.demands[i];
            }
        }
        if !chosen.is_empty() {
            if let Ok(c) = Cluster::try_new(instance, site, chosen) {
                if !clusters.iter().any(|existing| existing.same_column(&c)) {
                    clusters.push(c);
                }
            }
        }
    }

    // 2. Ajouter des clusters singletons (j, {i}) vers les 2 sites les plus proches de chaque client
    for i in 0..instance.num_clients {
        let mut sites: Vec<usize> = (0..instance.num_sites).collect();
        sites.sort_by(|&a, &b| instance.distances[i][a].total_cmp(&instance.distances[i][b]));
        for &site in sites.iter().take(2) {
            if instance.demands[i] <= instance.capacities[site] + 1e-9 {
                if let Ok(c) = Cluster::try_new(instance, site, vec![i]) {
                    if !clusters.iter().any(|existing| existing.same_column(&c)) {
                        clusters.push(c);
                    }
                }
            }
        }
    }

    clusters
}

/// Exécute l'algorithme complet de génération de colonnes.
pub fn solve_column_generation(
    instance: &Instance,
    initial_clusters: Option<Vec<Cluster>>,
    config: &ColGenConfig,
) -> Result<ColGenResult, String> {
    instance.validate()?;
    if !config.dual_smoothing.is_finite()
        || config.dual_smoothing <= 0.0
        || config.dual_smoothing > 1.0
    {
        return Err("Le poids de lissage dual doit appartenir à ]0, 1].".to_string());
    }
    if config.column_batch_size == Some(0) {
        return Err("La taille du lot de colonnes doit être strictement positive.".to_string());
    }
    if config
        .compact_lower_bound
        .is_some_and(|bound| !bound.is_finite())
    {
        return Err("La borne inférieure compacte doit être finie.".to_string());
    }
    let start = Instant::now();

    let init_pool = match initial_clusters {
        Some(pool) => pool,
        None => generate_initial_clusters(instance),
    };
    let initial_size = init_pool.len();
    let mut rmp = RestrictedMasterProblem::new(instance, init_pool);

    let mut iterations = 0;
    let mut columns_generated = 0;
    let mut history = Vec::new();
    let mut frames = Vec::new();
    let mut previous_duals: Option<RmpLpSolution> = None;
    let mut rmp_ms_total = 0.0;
    let mut pricing_ms_total = 0.0;

    for iter in 0..config.max_iterations {
        iterations = iter + 1;

        // Étape 1 : Résoudre la relaxation linéaire du Problème Maître Restreint
        let rmp_start = Instant::now();
        let lp_sol = rmp.solve_lp()?;
        let rmp_ms = rmp_start.elapsed().as_secs_f64() * 1000.0;
        rmp_ms_total += rmp_ms;
        if config.record_iteration_data {
            frames.push(build_frame(instance, rmp.clusters(), &lp_sol, iterations));
        }

        // Étape 2 : Résoudre le sous-problème de pricing pour chaque site j ∈ J
        let pricing_start = Instant::now();
        let exact_site_results = price_all_sites(instance, &lp_sol, config.pricing_solver)?;
        let mut pricing_ms = pricing_start.elapsed().as_secs_f64() * 1000.0;

        let min_rc = exact_site_results
            .iter()
            .map(|r| r.reduced_cost)
            .fold(f64::INFINITY, f64::min);

        let lower_bound_matches = config
            .compact_lower_bound
            .is_some_and(|bound| (lp_sol.objective - bound).abs() <= config.tolerance);
        let certificate_found = min_rc >= -config.tolerance || lower_bound_matches;
        let pricing_site_results = if certificate_found {
            exact_site_results.clone()
        } else {
            match &previous_duals {
                Some(previous)
                    if config.dual_smoothing < 1.0
                        && lp_sol.is_feasible_without_artificials
                        && previous.is_feasible_without_artificials =>
                {
                    let smoothed = smooth_duals(&lp_sol, previous, config.dual_smoothing);
                    let smoothing_start = Instant::now();
                    let results = price_all_sites(instance, &smoothed, config.pricing_solver)?;
                    pricing_ms += smoothing_start.elapsed().as_secs_f64() * 1000.0;
                    results
                }
                _ => exact_site_results.clone(),
            }
        };
        pricing_ms_total += pricing_ms;

        if config.record_iteration_data {
            history.push(ColGenIteration {
                iteration: iterations,
                lp_objective: lp_sol.objective,
                min_reduced_cost: min_rc,
                columns: rmp.clusters().len(),
                feasible_without_artificials: lp_sol.is_feasible_without_artificials,
            });
        }

        if config.verbose {
            println!(
                "[CG iter {:3}] |K'| = {:4} | Obj LP = {:10.4} | Faisable = {:5} | min c_bar = {:10.5} | RMP = {:8.2} ms | pricing = {:7.2} ms",
                iterations,
                rmp.clusters().len(),
                lp_sol.objective,
                lp_sol.is_feasible_without_artificials,
                min_rc,
                rmp_ms,
                pricing_ms
            );
        }

        // Étape 3 : Critère d'arrêt (c_bar* >= 0)
        if certificate_found {
            break;
        }

        // Étape 4 : Ajout d'une ou plusieurs colonnes de coût réduit strictement négatif
        let mut added_this_iter = 0;
        if let Some(batch_size) = config.column_batch_size {
            let mut candidates: Vec<_> = exact_site_results
                .iter()
                .filter(|result| {
                    result.reduced_cost < -config.tolerance
                        && !rmp.contains_cluster(&result.cluster)
                })
                .collect();
            candidates.sort_by(|a, b| a.reduced_cost.total_cmp(&b.reduced_cost));
            for result in candidates.into_iter().take(batch_size) {
                if rmp.add_cluster(result.cluster.clone()) {
                    added_this_iter += 1;
                }
            }
        } else if config.multi_column {
            for res in &pricing_site_results {
                if res.reduced_cost < -config.tolerance && rmp.add_cluster(res.cluster.clone()) {
                    added_this_iter += 1;
                }
            }
        } else if let Some(best) = pricing_site_results
            .iter()
            .min_by(|a, b| a.reduced_cost.total_cmp(&b.reduced_cost))
        {
            if best.reduced_cost < -config.tolerance && rmp.add_cluster(best.cluster.clone()) {
                added_this_iter += 1;
            }
        }

        if added_this_iter == 0 && config.column_batch_size.is_none() {
            // Réutilise les colonnes exactes avant de signaler un blocage.
            if config.multi_column {
                for res in &exact_site_results {
                    if res.reduced_cost < -config.tolerance && rmp.add_cluster(res.cluster.clone())
                    {
                        added_this_iter += 1;
                    }
                }
            } else if let Some(best) = exact_site_results
                .iter()
                .min_by(|a, b| a.reduced_cost.total_cmp(&b.reduced_cost))
            {
                if best.reduced_cost < -config.tolerance && rmp.add_cluster(best.cluster.clone()) {
                    added_this_iter += 1;
                }
            }
        }

        if added_this_iter == 0 {
            if config.verbose {
                eprintln!(
                    "[CG] arrêt sans convergence: coût réduit négatif ({min_rc:.6}) mais aucune nouvelle colonne distincte"
                );
            }
            break;
        }
        columns_generated += added_this_iter;
        previous_duals = Some(lp_sol);
    }

    // Résolution finale du RMP continu pour récupérer l'état optimal exact
    let final_rmp_start = Instant::now();
    let final_lp = rmp.solve_lp()?;
    rmp_ms_total += final_rmp_start.elapsed().as_secs_f64() * 1000.0;
    if !final_lp.is_feasible_without_artificials {
        return Err(
            "Le problème maître restreint n'a pas atteint de base réalisable sans variables artificielles."
                .to_string(),
        );
    }
    let final_pricing_start = Instant::now();
    let final_min_reduced_cost = price_all_sites(instance, &final_lp, config.pricing_solver)?
        .iter()
        .map(|result| result.reduced_cost)
        .fold(f64::INFINITY, f64::min);
    pricing_ms_total += final_pricing_start.elapsed().as_secs_f64() * 1000.0;
    let lower_bound_certified = config
        .compact_lower_bound
        .is_some_and(|bound| (final_lp.objective - bound).abs() <= config.tolerance);
    let converged = final_min_reduced_cost >= -config.tolerance;
    let objective_certified = converged || lower_bound_certified;

    if config.record_iteration_data {
        let final_iteration = match frames.last() {
            Some(frame) if frame.columns == rmp.clusters().len() => frame.iteration,
            Some(frame) => frame.iteration + 1,
            None => 1,
        };
        let final_frame = build_frame(instance, rmp.clusters(), &final_lp, final_iteration);
        if frames
            .last()
            .is_some_and(|frame| frame.columns == rmp.clusters().len())
        {
            *frames.last_mut().expect("frame checked above") = final_frame;
        } else {
            frames.push(final_frame);
        }
    }

    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    Ok(ColGenResult {
        lp_objective: final_lp.objective,
        pool: rmp.clusters().to_vec(),
        lp_solution: final_lp,
        iterations,
        columns_generated,
        total_columns: initial_size + columns_generated,
        converged,
        objective_certified,
        lower_bound_certified,
        final_min_reduced_cost,
        rmp_ms: rmp_ms_total,
        pricing_ms: pricing_ms_total,
        history,
        frames,
        elapsed_ms,
    })
}
