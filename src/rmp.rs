//! Modélise et résout le problème maître restreint sur le pool de clusters.
//! Extrait les valeurs fractionnaires et les variables duales utilisées par le
//! pricing, et calcule les coûts réduits des colonnes.

use crate::cluster::Cluster;
use crate::instance::Instance;
use highs::{ColProblem, HighsModelStatus, HighsSolutionStatus, Sense, SolvedModel};
use highs_sys::{kHighsStatusError, HighsInt, Highs_addCol, Highs_run};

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
    incremental: Option<IncrementalRmp>,
}

struct IncrementalRmp {
    solved: SolvedModel,
    cluster_columns: Vec<usize>,
    art_client_columns: Vec<usize>,
    art_p_pos_column: usize,
    art_p_neg_column: usize,
    loaded_clusters: usize,
    next_column: usize,
}

impl IncrementalRmp {
    fn new(instance: &Instance, clusters: &[Cluster]) -> Result<Self, String> {
        let n_clients = instance.num_clients;
        let mut problem = ColProblem::new();

        let client_rows: Vec<_> = (0..n_clients).map(|_| problem.add_row(1.0..=1.0)).collect();
        let p_row = problem.add_row(instance.p as f64..=instance.p as f64);
        let site_rows: Vec<_> = (0..instance.num_sites)
            .map(|_| problem.add_row(..=1.0))
            .collect();

        for cluster in clusters {
            let row_factors = cluster
                .clients
                .iter()
                .map(|&client| (client_rows[client], 1.0))
                .chain([(p_row, 1.0), (site_rows[cluster.site], 1.0)]);
            problem.add_column(cluster.cost, 0.0.., row_factors);
        }

        let art_start = clusters.len();
        let art_client_columns: Vec<_> = (0..n_clients).map(|i| art_start + i).collect();
        for &row in &client_rows {
            problem.add_column(BIG_M, 0.0.., [(row, 1.0)]);
        }
        let art_p_pos_column = art_start + n_clients;
        let art_p_neg_column = art_p_pos_column + 1;
        problem.add_column(BIG_M, 0.0.., [(p_row, 1.0)]);
        problem.add_column(BIG_M, 0.0.., [(p_row, -1.0)]);

        let mut model = problem.optimise(Sense::Minimise);
        model.set_option("solver", "simplex");
        model.set_option("presolve", "off");
        let solved = model
            .try_solve()
            .map_err(|error| format!("Échec résolution initiale HiGHS du RMP: {error:?}"))?;

        let incremental = Self {
            solved,
            cluster_columns: (0..clusters.len()).collect(),
            art_client_columns,
            art_p_pos_column,
            art_p_neg_column,
            loaded_clusters: clusters.len(),
            next_column: clusters.len() + n_clients + 2,
        };
        incremental.check_optimal("résolution initiale")?;
        Ok(incremental)
    }

    fn add_clusters(&mut self, instance: &Instance, clusters: &[Cluster]) -> Result<(), String> {
        if self.loaded_clusters == clusters.len() {
            return Ok(());
        }

        for cluster in &clusters[self.loaded_clusters..] {
            let mut rows: Vec<HighsInt> = cluster
                .clients
                .iter()
                .map(|&client| {
                    HighsInt::try_from(client)
                        .map_err(|_| format!("Indice client {client} hors limite HiGHS."))
                })
                .collect::<Result<_, _>>()?;
            rows.push(
                HighsInt::try_from(instance.num_clients)
                    .map_err(|_| "Trop de lignes pour HiGHS.".to_string())?,
            );
            rows.push(
                HighsInt::try_from(instance.num_clients + 1 + cluster.site)
                    .map_err(|_| "Indice de site hors limite HiGHS.".to_string())?,
            );
            let values = vec![1.0; rows.len()];
            let num_nonzeros = HighsInt::try_from(rows.len())
                .map_err(|_| "Trop de coefficients non nuls pour HiGHS.".to_string())?;
            let status = unsafe {
                Highs_addCol(
                    self.solved.as_mut_ptr(),
                    cluster.cost,
                    0.0,
                    f64::INFINITY,
                    num_nonzeros,
                    rows.as_ptr(),
                    values.as_ptr(),
                )
            };
            if status == kHighsStatusError {
                return Err("HiGHS a refusé une nouvelle colonne du RMP.".to_string());
            }
            self.cluster_columns.push(self.next_column);
            self.next_column += 1;
        }
        self.loaded_clusters = clusters.len();

        let status = unsafe { Highs_run(self.solved.as_mut_ptr()) };
        if status == kHighsStatusError {
            return Err("Échec du re-optimisation incrémentale HiGHS du RMP.".to_string());
        }
        self.check_optimal("re-optimisation incrémentale")
    }

    fn check_optimal(&self, context: &str) -> Result<(), String> {
        let status = self.solved.status();
        if status != HighsModelStatus::Optimal
            || self.solved.primal_solution_status() != HighsSolutionStatus::Feasible
        {
            return Err(format!(
                "HiGHS n'a pas résolu le RMP à l'optimum lors de {context}: {status:?}."
            ));
        }
        Ok(())
    }

    fn extract_solution(&self, instance: &Instance, clusters: &[Cluster]) -> RmpLpSolution {
        let solution = self.solved.get_solution();
        let columns = solution.columns();
        let z_values: Vec<f64> = self
            .cluster_columns
            .iter()
            .map(|&column| columns[column])
            .collect();
        let art_sum: f64 = self
            .art_client_columns
            .iter()
            .map(|&column| columns[column])
            .sum::<f64>()
            + columns[self.art_p_pos_column]
            + columns[self.art_p_neg_column];
        let dual_rows = solution.dual_rows();
        let alpha = dual_rows[..instance.num_clients].to_vec();
        let beta = dual_rows[instance.num_clients];
        let gamma = dual_rows[instance.num_clients + 1..].to_vec();
        let objective = clusters
            .iter()
            .zip(&z_values)
            .map(|(cluster, &weight)| cluster.cost * weight)
            .sum();

        RmpLpSolution {
            objective,
            z_values,
            alpha,
            beta,
            gamma,
            is_feasible_without_artificials: art_sum < 1e-6,
        }
    }
}

impl<'a> RestrictedMasterProblem<'a> {
    pub fn new(instance: &'a Instance, initial_clusters: Vec<Cluster>) -> Self {
        Self {
            instance,
            clusters: initial_clusters,
            incremental: None,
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
    pub fn solve_lp(&mut self) -> Result<RmpLpSolution, String> {
        if self.incremental.is_none() {
            self.incremental = Some(IncrementalRmp::new(self.instance, &self.clusters)?);
        } else {
            self.incremental
                .as_mut()
                .expect("incremental RMP initialized")
                .add_clusters(self.instance, &self.clusters)?;
        }

        Ok(self
            .incremental
            .as_ref()
            .expect("incremental RMP initialized")
            .extract_solution(self.instance, &self.clusters))
    }
}
