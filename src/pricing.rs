//! Résout le sous-problème de pricing pour chaque site en cherchant un
//! sous-ensemble admissible de clients de coût réduit minimal. Utilise la
//! programmation dynamique, Minknap ou HiGHS selon la stratégie choisie.

use crate::cluster::Cluster;
use crate::instance::Instance;
use crate::minknap;
use crate::rmp::RmpLpSolution;
use good_lp::solvers::highs::highs;
use good_lp::{constraint, variables, Expression, Solution, SolverModel, Variable};
use std::ffi::c_int;

/// Stratégie de résolution du sous-problème de pricing (sac à dos 0-1, Section 4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PricingSolver {
    /// Programmation dynamique si w_i et C_j sont entiers et C_j <= 100_000, sinon MILP.
    Auto,
    /// Programmation dynamique exacte en O(|I| * C_j) (capacités et demandes entières).
    DynamicProgramming,
    /// MINKNAP exact; requires integer capacities, demands, and pricing profits.
    Minknap,
    /// Résolution par solveur MILP HiGHS (équations 18-20).
    Milp,
}

/// Résultat du sous-problème de pricing pour un site candidat j ∈ J.
#[derive(Debug, Clone)]
pub struct SitePricingResult {
    pub site: usize,
    pub reduced_cost: f64,
    pub cluster: Cluster,
}

#[inline]
fn is_near_integer(val: f64) -> bool {
    val >= -1e-9 && (val - val.round()).abs() <= 1e-9
}

/// Résout le sous-problème de pricing pour tous les sites candidats j ∈ J.
pub fn price_all_sites(
    instance: &Instance,
    duals: &RmpLpSolution,
    solver: PricingSolver,
) -> Result<Vec<SitePricingResult>, String> {
    let mut results = Vec::with_capacity(instance.num_sites);
    for site in 0..instance.num_sites {
        results.push(price_single_site(instance, duals, site, solver)?);
    }
    Ok(results)
}

/// Résout le problème de sac à dos 0-1 (équations 18-20) pour un site candidat `site` :
///   min  f_j - β - γ_j + ∑_{i ∈ I} (w_i * d_{ij} - α_i) u_i
///   s.c. ∑_{i ∈ I} w_i u_i ≤ C_j,  u_i ∈ {0, 1}
pub fn price_single_site(
    instance: &Instance,
    duals: &RmpLpSolution,
    site: usize,
    solver: PricingSolver,
) -> Result<SitePricingResult, String> {
    match solver {
        PricingSolver::DynamicProgramming => solve_site_dp(instance, duals, site),
        PricingSolver::Minknap => solve_site_minknap(instance, duals, site),
        PricingSolver::Milp => solve_site_milp(instance, duals, site),
        PricingSolver::Auto => {
            if is_near_integer(instance.capacities[site])
                && instance.capacities[site] <= 100_000.0
                && instance.demands.iter().all(|&w| is_near_integer(w))
            {
                solve_site_dp(instance, duals, site)
            } else {
                solve_site_milp(instance, duals, site)
            }
        }
    }
}

fn minknap_integer(value: f64, description: &str) -> Result<c_int, String> {
    let rounded = value.round();
    if !value.is_finite()
        || (value - rounded).abs() > 1e-9
        || rounded < 0.0
        || rounded > c_int::MAX as f64
    {
        return Err(format!(
            "Minknap requiert {description} entier positif ou nul, représentable par C int; reçu {value}."
        ));
    }
    Ok(rounded as c_int)
}

/// Résolution exacte avec MINKNAP pour des coefficients entiers.
fn solve_site_minknap(
    instance: &Instance,
    duals: &RmpLpSolution,
    site: usize,
) -> Result<SitePricingResult, String> {
    let capacity = minknap_integer(instance.capacities[site], "une capacité")?;
    let mut clients = Vec::new();
    let mut profits = Vec::new();
    let mut weights = Vec::new();
    let mut zero_demand_clients = Vec::new();

    for i in 0..instance.num_clients {
        let weight = minknap_integer(instance.demands[i], "une demande")?;
        let profit = duals.alpha[i] - instance.assignment_cost(i, site);
        if profit <= 1e-12 {
            continue;
        }
        let integer_profit = minknap_integer(profit, "un profit de pricing")?;
        if integer_profit == 0 {
            return Err(format!(
                "Minknap ne peut pas représenter exactement le profit positif {profit} du client {}.",
                i + 1
            ));
        }
        if weight == 0 {
            zero_demand_clients.push(i);
        } else if weight <= capacity {
            clients.push(i);
            profits.push(integer_profit);
            weights.push(weight);
        }
    }

    let selected = if clients.is_empty() || capacity == 0 {
        vec![false; clients.len()]
    } else {
        minknap::solve(&profits, &weights, capacity)
            .map_err(|error| format!("Échec pricing Minknap pour le site {site}: {error}"))?
            .1
    };
    let mut chosen_clients = zero_demand_clients;
    chosen_clients.extend(
        clients
            .into_iter()
            .zip(selected)
            .filter_map(|(client, selected)| selected.then_some(client)),
    );

    let cluster = Cluster::try_new(instance, site, chosen_clients)?;
    let reduced_cost = duals.reduced_cost(&cluster);
    Ok(SitePricingResult {
        site,
        reduced_cost,
        cluster,
    })
}

/// Résolution exacte du sac à dos 0-1 par programmation dynamique.
fn solve_site_dp(
    instance: &Instance,
    duals: &RmpLpSolution,
    site: usize,
) -> Result<SitePricingResult, String> {
    let cap_f64 = instance.capacities[site];
    if !is_near_integer(cap_f64) {
        return Err(format!(
            "La capacité C_{site} = {cap_f64} n'est pas entière (utiliser PricingSolver::Milp)."
        ));
    }
    let cap = cap_f64.round() as usize;
    if cap > 250_000 {
        return Err(format!(
            "Capacité C_{site} = {cap} trop grande pour la table DP (utiliser PricingSolver::Milp)."
        ));
    }

    // On transforme la minimisation en maximisation du gain : profit_i = α_i - w_i * d_{ij}
    let mut items: Vec<(usize, usize, f64)> = Vec::new();
    for i in 0..instance.num_clients {
        let w_f64 = instance.demands[i];
        if !is_near_integer(w_f64) {
            return Err(format!(
                "La demande w_{i} = {w_f64} n'est pas entière (utiliser PricingSolver::Milp)."
            ));
        }
        let w = w_f64.round() as usize;
        let profit = duals.alpha[i] - instance.assignment_cost(i, site);
        if profit > 1e-12 && w <= cap {
            items.push((i, w, profit));
        }
    }

    let m = items.len();
    let mut dp = vec![f64::NEG_INFINITY; cap + 1];
    dp[0] = 0.0;
    let mut take = vec![vec![false; cap + 1]; m];

    for (idx, &(_client, w, profit)) in items.iter().enumerate() {
        for c in (w..=cap).rev() {
            if dp[c - w].is_finite() {
                let candidate = dp[c - w] + profit;
                if candidate > dp[c] + 1e-12 {
                    dp[c] = candidate;
                    take[idx][c] = true;
                }
            }
        }
    }

    let mut best_c = 0;
    let mut best_profit = 0.0;
    for (c, &val) in dp.iter().enumerate() {
        if val > best_profit + 1e-12 {
            best_profit = val;
            best_c = c;
        }
    }

    // Reconstruction de l'ensemble optimal S*
    let mut chosen_clients = Vec::new();
    let mut rem = best_c;
    for idx in (0..m).rev() {
        if take[idx][rem] {
            let (client, w, _) = items[idx];
            chosen_clients.push(client);
            rem -= w;
        }
    }

    let cluster = Cluster::try_new(instance, site, chosen_clients)?;
    let reduced_cost = duals.reduced_cost(&cluster);

    Ok(SitePricingResult {
        site,
        reduced_cost,
        cluster,
    })
}

/// Résolution exacte du sac à dos 0-1 via MILP HiGHS (équations 18-20).
fn solve_site_milp(
    instance: &Instance,
    duals: &RmpLpSolution,
    site: usize,
) -> Result<SitePricingResult, String> {
    let n_clients = instance.num_clients;
    let mut vars = variables!();

    let u_vars: Vec<Variable> = (0..n_clients)
        .map(|_| vars.add(good_lp::variable().binary()))
        .collect();

    let mut objective =
        Expression::from(instance.fixed_costs[site] - duals.beta - duals.gamma[site]);
    for i in 0..n_clients {
        let coeff = instance.assignment_cost(i, site) - duals.alpha[i];
        objective += coeff * u_vars[i];
    }

    let mut model = vars.minimise(objective).using(highs);

    // Contrainte de capacité (19) : ∑_{i ∈ I} w_i u_i ≤ C_j
    let cap_expr: Expression = (0..n_clients)
        .map(|i| instance.demands[i] * u_vars[i])
        .sum();
    model.add_constraint(constraint!(cap_expr <= instance.capacities[site]));

    let solution = model
        .solve()
        .map_err(|e| format!("Échec pricing MILP pour le site {site}: {e:?}"))?;

    let chosen_clients: Vec<usize> = (0..n_clients)
        .filter(|&i| solution.value(u_vars[i]) > 0.5)
        .collect();

    let cluster = Cluster::try_new(instance, site, chosen_clients)?;
    let reduced_cost = duals.reduced_cost(&cluster);

    Ok(SitePricingResult {
        site,
        reduced_cost,
        cluster,
    })
}

#[cfg(test)]
mod tests {
    use super::{price_single_site, PricingSolver};
    use crate::instance::Instance;
    use crate::rmp::RmpLpSolution;

    #[test]
    fn minknap_rejects_fractional_pricing_profits() {
        let instance = Instance {
            name: "fractional_profit".to_string(),
            num_clients: 1,
            num_sites: 1,
            p: 1,
            demands: vec![1.0],
            fixed_costs: vec![0.0],
            capacities: vec![1.0],
            distances: vec![vec![0.0]],
        };
        let duals = RmpLpSolution {
            objective: 0.0,
            z_values: vec![],
            alpha: vec![1.5],
            beta: 0.0,
            gamma: vec![0.0],
            is_feasible_without_artificials: true,
        };

        let error = price_single_site(&instance, &duals, 0, PricingSolver::Minknap).unwrap_err();
        assert!(error.contains("profit de pricing entier"));
    }
}
