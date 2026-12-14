//! Modélise et résout le problème maître restreint sur le pool de clusters.
//! Extrait les valeurs fractionnaires et les variables duales utilisées par le
//! pricing, et calcule les coûts réduits des colonnes.

use crate::cluster::Cluster;
use crate::instance::Instance;
use good_lp::solvers::highs::highs;
use good_lp::{
    constraint, variables, DualValues, Expression, Solution, SolutionWithDual, SolverModel,
    Variable,
};

const BIG_M: f64 = 1e7;

/// Résultat de la résolution de la relaxation linéaire du RMP (équations 13-17).
#[derive(Debug, Clone)]
pub struct RmpLpSolution {
    /// Valeur de la fonction objectif (hors pénalités artificielles)
    pub objective: f64,
    /// Valeurs primales z_k pour chaque cluster k ∈ K'
    pub z_values: Vec<f64>,
    /// Variables duales α_i (contraintes de couverture client i ∈ I)
    pub alpha: Vec<f64>,
    /// Variable duale β (contrainte de cardinalité ∑ z_k = p)
    pub beta: f64,
    /// Variables duales γ_j ≤ 0 (unicité par site j ∈ J)
    pub gamma: Vec<f64>,
    /// Indique si toutes les variables artificielles sont nulles (< 1e-6)
    pub is_feasible_without_artificials: bool,
}

impl RmpLpSolution {
    /// Calcule le coût réduit d'un cluster k = (site, clients) (Section 4.2) :
    /// c_bar_k = c_k - ∑_{i ∈ S_k} α_i - β - γ_{j_k}
    pub fn reduced_cost(&self, cluster: &Cluster) -> f64 {
        let sum_alpha: f64 = cluster.clients.iter().map(|&i| self.alpha[i]).sum();
        cluster.cost - sum_alpha - self.beta - self.gamma[cluster.site]
    }
}

/// Problème Maître Restreint (RMP) maintenant le sous-ensemble K' de clusters générés.
pub struct RestrictedMasterProblem<'a> {
    instance: &'a Instance,
    clusters: Vec<Cluster>,
}

impl<'a> RestrictedMasterProblem<'a> {
    pub fn new(instance: &'a Instance, initial_clusters: Vec<Cluster>) -> Self {
        Self {
            instance,
            clusters: initial_clusters,
        }
    }

    pub fn clusters(&self) -> &[Cluster] {
        &self.clusters
    }

    pub fn contains_cluster(&self, candidate: &Cluster) -> bool {
        self.clusters.iter().any(|c| c.same_column(candidate))
    }

    /// Ajoute une nouvelle colonne générée par le sous-problème de pricing à K'.
    pub fn add_cluster(&mut self, cluster: Cluster) -> bool {
        if self.contains_cluster(&cluster) {
            return false;
        }
        self.clusters.push(cluster);
        true
    }

    /// Résout la relaxation linéaire du RMP et extrait les variables primales et duales.
    pub fn solve_lp(&self) -> Result<RmpLpSolution, String> {
        let n_clients = self.instance.num_clients;
        let n_sites = self.instance.num_sites;
        let n_cols = self.clusters.len();

        let mut vars = variables!();

        // Variables z_k ≥ 0 pour k ∈ K'
        let z_vars: Vec<Variable> = (0..n_cols)
            .map(|_| vars.add(good_lp::variable().min(0.0)))
            .collect();

        // Variables artificielles de secours pour garantir la faisabilité initiale
        let art_client_vars: Vec<Variable> = (0..n_clients)
            .map(|_| vars.add(good_lp::variable().min(0.0)))
            .collect();
        let art_p_pos = vars.add(good_lp::variable().min(0.0));
        let art_p_neg = vars.add(good_lp::variable().min(0.0));

        // Fonction objectif : min ∑ c_k z_k + pénalités artificielles
        let mut objective: Expression = self
            .clusters
            .iter()
            .zip(&z_vars)
            .map(|(c, &v)| c.cost * v)
            .sum();

        for &a in &art_client_vars {
            objective += BIG_M * a;
        }
        objective += BIG_M * (art_p_pos + art_p_neg);

        let mut model = vars.minimise(objective).using(highs);

        // 1. Contraintes de couverture client (14) : ∑_{k ∈ K'(i)} z_k = 1
        let mut client_exprs: Vec<Expression> = art_client_vars
            .iter()
            .map(|&a| Expression::from(a))
            .collect();
        for (k, cluster) in self.clusters.iter().enumerate() {
            for &i in &cluster.clients {
                client_exprs[i] += z_vars[k];
            }
        }
        let client_constrs: Vec<_> = client_exprs
            .into_iter()
            .map(|expr| model.add_constraint(constraint!(expr == 1.0)))
            .collect();

        // 2. Contrainte du nombre de sites ouverts (15) : ∑_{k ∈ K'} z_k = p
        let mut p_expr: Expression = z_vars.iter().copied().sum();
        p_expr += art_p_pos - art_p_neg;
        let p_constr = model.add_constraint(constraint!(p_expr == self.instance.p as f64));

        // 3. Contraintes d'unicité par site candidat (16) : ∑_{k ∈ K'(j)} z_k ≤ 1
        let mut site_exprs: Vec<Expression> = vec![Expression::from(0.0); n_sites];
        for (k, cluster) in self.clusters.iter().enumerate() {
            site_exprs[cluster.site] += z_vars[k];
        }
        let site_constrs: Vec<_> = site_exprs
            .into_iter()
            .map(|expr| model.add_constraint(constraint!(expr <= 1.0)))
            .collect();

        // Résolution LP
        let mut solution = model
            .solve()
            .map_err(|e| format!("Échec résolution LP du RMP: {e:?}"))?;

        let z_values: Vec<f64> = z_vars.iter().map(|&v| solution.value(v)).collect();

        // Vérification de l'annulation des variables artificielles
        let art_sum: f64 = art_client_vars
            .iter()
            .map(|&a| solution.value(a))
            .sum::<f64>()
            + solution.value(art_p_pos)
            + solution.value(art_p_neg);

        // Extraction des variables duales (α_i, β, γ_j)
        let duals = solution.compute_dual();
        let alpha: Vec<f64> = client_constrs
            .iter()
            .map(|c| duals.dual(c.clone()))
            .collect();
        let beta: f64 = duals.dual(p_constr);
        let gamma: Vec<f64> = site_constrs.iter().map(|c| duals.dual(c.clone())).collect();

        let pure_obj: f64 = self
            .clusters
            .iter()
            .zip(&z_values)
            .map(|(c, &zk)| c.cost * zk)
            .sum();

        Ok(RmpLpSolution {
            objective: pure_obj,
            z_values,
            alpha,
            beta,
            gamma,
            is_feasible_without_artificials: art_sum < 1e-6,
        })
    }
}
