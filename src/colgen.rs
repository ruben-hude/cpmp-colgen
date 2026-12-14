//! Construit le pool initial de clusters et orchestre la génération de
//! colonnes : résolution du maître restreint, pricing, ajout de colonnes et
//! arrêt selon les coûts réduits ou la limite d’itérations.

use crate::cluster::Cluster;
use crate::instance::Instance;
use crate::pricing::{price_all_sites, PricingSolver};
use crate::rmp::{RestrictedMasterProblem, RmpLpSolution};
use std::time::Instant;

/// Paramètres de l'algorithme de génération de colonnes (Section 4).
#[derive(Debug, Clone)]
pub struct ColGenConfig {
    /// Méthode utilisée pour résoudre les sous-problèmes de sac à dos
    pub pricing_solver: PricingSolver,
    /// `false` : ajoute uniquement le meilleur cluster global k* (Section 4.6).
    /// `true`  : ajoute tous les clusters de coût réduit négatif (jusqu'à 1 par site j ∈ J).
    pub multi_column: bool,
    /// Seuil d'arrêt : on arrête dès que min c_bar_j >= -tolerance
    pub tolerance: f64,
    /// Nombre maximal d'itérations du problème maître
    pub max_iterations: usize,
    /// Afficher la trace d'exécution itération par itération
    pub verbose: bool,
}

impl Default for ColGenConfig {
    fn default() -> Self {
        Self {
            pricing_solver: PricingSolver::Auto,
            multi_column: false,
            tolerance: 1e-3,
            max_iterations: 1_000,
            verbose: false,
        }
    }
}

/// Résultat complet de la résolution par génération de colonnes.
#[derive(Debug, Clone)]
pub struct ColGenResult {
    /// Borne inférieure optimale de la relaxation linéaire du problème maître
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
    /// Vrai si le critère d'optimalité c_bar* >= -tolerance a été atteint
    pub converged: bool,
    /// Évolution du problème maître et du coût réduit au fil des itérations
    pub history: Vec<ColGenIteration>,
    /// Solutions du maître à afficher au fil des itérations
    pub frames: Vec<ColGenFrame>,
    /// Temps de calcul total en millisecondes
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone)]
pub struct ColGenIteration {
    pub iteration: usize,
    pub lp_objective: f64,
    pub min_reduced_cost: f64,
    pub columns: usize,
    pub feasible_without_artificials: bool,
}

#[derive(Debug, Clone)]
pub struct ColGenFrame {
    pub iteration: usize,
    pub lp_objective: f64,
    pub columns: usize,
    pub site_levels: Vec<f64>,
    /// Pour chaque client, paires (site, fraction affectée).
    pub allocations: Vec<Vec<(usize, f64)>>,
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

/// Exécute l'algorithme complet de génération de colonnes (Section 4.1 - 4.6).
pub fn solve_column_generation(
    instance: &Instance,
    initial_clusters: Option<Vec<Cluster>>,
    config: &ColGenConfig,
) -> Result<ColGenResult, String> {
    instance.validate()?;
    let start = Instant::now();

    let init_pool = match initial_clusters {
        Some(pool) => pool,
        None => generate_initial_clusters(instance),
    };
    let initial_size = init_pool.len();
    let mut rmp = RestrictedMasterProblem::new(instance, init_pool);

    let mut iterations = 0;
    let mut columns_generated = 0;
    let mut converged = false;
    let mut history = Vec::new();
    let mut frames = Vec::new();

    for iter in 0..config.max_iterations {
        iterations = iter + 1;

        // Étape 1 : Résoudre la relaxation linéaire du Problème Maître Restreint
        let lp_sol = rmp.solve_lp()?;
        frames.push(build_frame(instance, rmp.clusters(), &lp_sol, iterations));

        // Étape 2 : Résoudre le sous-problème de pricing pour chaque site j ∈ J
        let site_results = price_all_sites(instance, &lp_sol, config.pricing_solver)?;

        let min_rc = site_results
            .iter()
            .map(|r| r.reduced_cost)
            .fold(f64::INFINITY, f64::min);

        history.push(ColGenIteration {
            iteration: iterations,
            lp_objective: lp_sol.objective,
            min_reduced_cost: min_rc,
            columns: rmp.clusters().len(),
            feasible_without_artificials: lp_sol.is_feasible_without_artificials,
        });

        if config.verbose {
            println!(
                "[CG iter {:3}] |K'| = {:4} | Obj LP = {:10.4} | Faisable = {:5} | min c_bar = {:10.5}",
                iterations,
                rmp.clusters().len(),
                lp_sol.objective,
                lp_sol.is_feasible_without_artificials,
                min_rc
            );
        }

        // Étape 3 : Critère d'arrêt (c_bar* >= 0)
        if min_rc >= -config.tolerance {
            converged = true;
            break;
        }

        // Étape 4 : Ajout d'une ou plusieurs colonnes de coût réduit strictement négatif
        let mut added_this_iter = 0;
        if config.multi_column {
            for res in site_results {
                if res.reduced_cost < -config.tolerance && rmp.add_cluster(res.cluster) {
                    added_this_iter += 1;
                }
            }
        } else if let Some(best) = site_results
            .into_iter()
            .min_by(|a, b| a.reduced_cost.total_cmp(&b.reduced_cost))
        {
            if best.reduced_cost < -config.tolerance && rmp.add_cluster(best.cluster) {
                added_this_iter += 1;
            }
        }

        if added_this_iter == 0 {
            // Aucune nouvelle colonne distincte n'a pu être ajoutée (convergence numérique)
            converged = true;
            break;
        }
        columns_generated += added_this_iter;
    }

    // Résolution finale du RMP continu pour récupérer l'état optimal exact
    let final_lp = rmp.solve_lp()?;
    if !final_lp.is_feasible_without_artificials {
        return Err(
            "Le problème maître restreint n'a pas atteint de base réalisable sans variables artificielles."
                .to_string(),
        );
    }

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

    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    Ok(ColGenResult {
        lp_objective: final_lp.objective,
        pool: rmp.clusters().to_vec(),
        lp_solution: final_lp,
        iterations,
        columns_generated,
        total_columns: initial_size + columns_generated,
        converged,
        history,
        frames,
        elapsed_ms,
    })
}
