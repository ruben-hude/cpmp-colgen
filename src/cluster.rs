//! Définit un cluster, c’est-à-dire une colonne associant un site à un
//! sous-ensemble de clients, ainsi que sa validation de capacité, son coût et
//! les opérations de comparaison et de couverture.

use crate::instance::Instance;

/// Représente une colonne k = (site, S) du problème maître (Section 3.1 - 3.3).
#[derive(Debug, Clone)]
pub struct Cluster {
    /// Indice du site candidat j ∈ J associé au cluster
    pub site: usize,
    /// Liste triée des indices des clients i ∈ S desservis par ce cluster
    pub clients: Vec<usize>,
    /// Coût c_k = f_j + sum_{i ∈ S} w_i * d_{ij}
    pub cost: f64,
}

impl Cluster {
    /// Construit un cluster en vérifiant la contrainte de capacité locale : ∑_{i ∈ S} w_i ≤ C_j.
    pub fn try_new(
        instance: &Instance,
        site: usize,
        mut clients: Vec<usize>,
    ) -> Result<Self, String> {
        if site >= instance.num_sites {
            return Err(format!("Indice de site {site} hors bornes"));
        }
        clients.sort_unstable();
        clients.dedup();

        let total_demand: f64 = clients.iter().map(|&i| instance.demands[i]).sum();
        if total_demand > instance.capacities[site] + 1e-9 {
            return Err(format!(
                "Cluster invalide pour le site {site} : demande {total_demand} > capacité {}",
                instance.capacities[site]
            ));
        }

        let assignment_sum: f64 = clients
            .iter()
            .map(|&i| instance.assignment_cost(i, site))
            .sum();
        let cost = instance.fixed_costs[site] + assignment_sum;

        Ok(Self {
            site,
            clients,
            cost,
        })
    }

    /// Indique si le client `i` appartient à S_k.
    #[inline]
    pub fn covers_client(&self, i: usize) -> bool {
        self.clients.binary_search(&i).is_ok()
    }

    /// Vérifie si deux clusters représentent exactement la même colonne (même site et mêmes clients).
    #[inline]
    pub fn same_column(&self, other: &Cluster) -> bool {
        self.site == other.site && self.clients == other.clients
    }
}
