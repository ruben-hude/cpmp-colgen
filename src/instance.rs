//! Définit les données d’une instance du problème et leur validation.
//! Fournit les chargeurs des formats général, Lorena–Senne et OR-Library,
//! ainsi que le calcul des coûts d’affectation.

use std::fs;
use std::path::Path;

/// Données d'une instance du problème du p-médian capacitaire avec coûts fixes (Section 1.1).
#[derive(Debug, Clone)]
pub struct Instance {
    pub name: String,
    /// Nombre de clients |I|
    pub num_clients: usize,
    /// Nombre de sites candidats |J|
    pub num_sites: usize,
    /// Nombre exact de sites à ouvrir (p)
    pub p: usize,
    /// Demande w_i pour chaque client i ∈ I
    pub demands: Vec<f64>,
    /// Coût fixe d'ouverture f_j pour chaque site j ∈ J
    pub fixed_costs: Vec<f64>,
    /// Capacité maximale C_j pour chaque site j ∈ J
    pub capacities: Vec<f64>,
    /// Distance / coût unitaire d_{ij} (indexé [i][j], i ∈ I, j ∈ J)
    pub distances: Vec<Vec<f64>>,
}

impl Instance {
    /// Vérifie la cohérence dimensionnelle et la faisabilité globale de l'instance.
    pub fn validate(&self) -> Result<(), String> {
        if self.num_clients == 0 || self.num_sites == 0 {
            return Err("L'instance doit contenir au moins un client et un site.".to_string());
        }
        if self.p == 0 || self.p > self.num_sites {
            return Err(format!(
                "Paramètre p={} invalide (doit être dans 1..={}).",
                self.p, self.num_sites
            ));
        }
        if self.demands.len() != self.num_clients
            || self.fixed_costs.len() != self.num_sites
            || self.capacities.len() != self.num_sites
            || self.distances.len() != self.num_clients
            || self.distances.iter().any(|row| row.len() != self.num_sites)
        {
            return Err("Dimensions des vecteurs/matrices incohérentes.".to_string());
        }
        let total_demand: f64 = self.demands.iter().sum();
        let mut sorted_caps = self.capacities.clone();
        sorted_caps.sort_by(|a, b| b.total_cmp(a));
        let max_p_cap: f64 = sorted_caps.iter().take(self.p).sum();
        if total_demand > max_p_cap + 1e-9 {
            return Err(format!(
                "Instance infaisable : demande totale ({total_demand}) > somme des {p} plus grandes capacités ({max_p_cap}).",
                p = self.p
            ));
        }
        Ok(())
    }

    /// Coût d'affectation du client `i` au site `j` : w_i * d_{ij}
    #[inline]
    pub fn assignment_cost(&self, i: usize, j: usize) -> f64 {
        self.demands[i] * self.distances[i][j]
    }

    /// Charge une instance CPMP classique de la littérature (format Lorena & Senne) :
    /// - Ligne 1 : `N p` (nombre de nœuds et nombre de médianes p)
    /// - N lignes suivantes : `x y C_i w_i`
    /// Ici I = J, f_j = 0, et d_{ij} est la distance euclidienne tronquée à l'entier.
    pub fn from_lorena_senne<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let content =
            fs::read_to_string(&path).map_err(|e| format!("Erreur lecture fichier: {e}"))?;
        let mut tokens = content.split_whitespace();

        let n: usize = tokens
            .next()
            .ok_or("Fichier vide")?
            .parse()
            .map_err(|_| "N invalide")?;
        let p: usize = tokens
            .next()
            .ok_or("Paramètre p manquant")?
            .parse()
            .map_err(|_| "p invalide")?;

        let mut coords = Vec::with_capacity(n);
        let mut capacities = Vec::with_capacity(n);
        let mut demands = Vec::with_capacity(n);

        for idx in 0..n {
            let x: f64 = tokens
                .next()
                .ok_or_else(|| format!("x manquant ligne {}", idx + 2))?
                .parse()
                .map_err(|_| "x invalide")?;
            let y: f64 = tokens
                .next()
                .ok_or_else(|| format!("y manquant ligne {}", idx + 2))?
                .parse()
                .map_err(|_| "y invalide")?;
            let cap: f64 = tokens
                .next()
                .ok_or_else(|| format!("Capacité manquante ligne {}", idx + 2))?
                .parse()
                .map_err(|_| "Capacité invalide")?;
            let dem: f64 = tokens
                .next()
                .ok_or_else(|| format!("Demande manquante ligne {}", idx + 2))?
                .parse()
                .map_err(|_| "Demande invalide")?;

            coords.push((x, y));
            capacities.push(cap);
            demands.push(dem);
        }

        let mut distances = vec![vec![0.0; n]; n];
        for i in 0..n {
            for j in 0..n {
                let dx = coords[i].0 - coords[j].0;
                let dy = coords[i].1 - coords[j].1;
                distances[i][j] = (dx * dx + dy * dy).sqrt().floor();
            }
        }

        let name = path
            .as_ref()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("instance")
            .to_string();

        let inst = Self {
            name,
            num_clients: n,
            num_sites: n,
            p,
            demands,
            fixed_costs: vec![0.0; n],
            capacities,
            distances,
        };
        inst.validate()?;
        Ok(inst)
    }

    /// Charge un benchmark p-médian non capacitaire d'OR-Library (format Beasley).
    /// Les distances d'affectation sont les plus courts chemins calculés par Floyd-Warshall.
    /// Source: https://people.brunel.ac.uk/~mastjjb/jeb/orlib/pmedinfo.html
    pub fn from_orlib_pmedian<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let content =
            fs::read_to_string(&path).map_err(|e| format!("Erreur lecture fichier: {e}"))?;
        let mut tokens = content.split_whitespace();

        let n: usize = tokens
            .next()
            .ok_or("Nombre de sommets manquant")?
            .parse()
            .map_err(|_| "Nombre de sommets invalide")?;
        let m: usize = tokens
            .next()
            .ok_or("Nombre d'arêtes manquant")?
            .parse()
            .map_err(|_| "Nombre d'arêtes invalide")?;
        let p: usize = tokens
            .next()
            .ok_or("Paramètre p manquant")?
            .parse()
            .map_err(|_| "Paramètre p invalide")?;

        if n == 0 || p == 0 || p > n {
            return Err(format!("Dimensions OR-Library invalides : n={n}, p={p}."));
        }

        let mut distances = vec![vec![f64::INFINITY; n]; n];
        for (i, row) in distances.iter_mut().enumerate() {
            row[i] = 0.0;
        }
        for edge in 0..m {
            let i: usize = tokens
                .next()
                .ok_or_else(|| format!("Sommet i manquant pour l'arête {}", edge + 1))?
                .parse()
                .map_err(|_| format!("Sommet i invalide pour l'arête {}", edge + 1))?;
            let j: usize = tokens
                .next()
                .ok_or_else(|| format!("Sommet j manquant pour l'arête {}", edge + 1))?
                .parse()
                .map_err(|_| format!("Sommet j invalide pour l'arête {}", edge + 1))?;
            let cost: f64 = tokens
                .next()
                .ok_or_else(|| format!("Coût manquant pour l'arête {}", edge + 1))?
                .parse()
                .map_err(|_| format!("Coût invalide pour l'arête {}", edge + 1))?;

            if !(1..=n).contains(&i) || !(1..=n).contains(&j) || !cost.is_finite() || cost < 0.0 {
                return Err(format!("Arête OR-Library invalide : {i} {j} {cost}."));
            }
            distances[i - 1][j - 1] = cost;
            distances[j - 1][i - 1] = cost;
        }
        if tokens.next().is_some() {
            return Err("Données supplémentaires après les arêtes OR-Library.".to_string());
        }

        for k in 0..n {
            for i in 0..n {
                for j in 0..n {
                    let through_k = distances[i][k] + distances[k][j];
                    if through_k < distances[i][j] {
                        distances[i][j] = through_k;
                    }
                }
            }
        }
        if distances.iter().flatten().any(|d| !d.is_finite()) {
            return Err("Le graphe OR-Library n'est pas connexe.".to_string());
        }

        let name = path
            .as_ref()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("orlib_pmedian")
            .to_string();
        let inst = Self {
            name,
            num_clients: n,
            num_sites: n,
            p,
            demands: vec![1.0; n],
            fixed_costs: vec![0.0; n],
            capacities: vec![n as f64; n],
            distances,
        };
        inst.validate()?;
        Ok(inst)
    }

    /// Charge une instance au format général (I ≠ J, coûts fixes f_j et p) :
    /// - Ligne 1 : `num_clients num_sites p`
    /// - `num_sites` lignes : `C_j f_j`
    /// - `num_clients` lignes : `w_i d_{i,0} d_{i,1} ... d_{i,num_sites-1}`
    pub fn from_general_format<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let content =
            fs::read_to_string(&path).map_err(|e| format!("Erreur lecture fichier: {e}"))?;
        let mut tokens = content.split_whitespace();

        let num_clients: usize = tokens
            .next()
            .ok_or("num_clients manquant")?
            .parse()
            .map_err(|_| "num_clients invalide")?;
        let num_sites: usize = tokens
            .next()
            .ok_or("num_sites manquant")?
            .parse()
            .map_err(|_| "num_sites invalide")?;
        let p: usize = tokens
            .next()
            .ok_or("p manquant")?
            .parse()
            .map_err(|_| "p invalide")?;

        let mut capacities = Vec::with_capacity(num_sites);
        let mut fixed_costs = Vec::with_capacity(num_sites);
        for _ in 0..num_sites {
            let cap: f64 = tokens
                .next()
                .ok_or("C_j manquant")?
                .parse()
                .map_err(|_| "C_j invalide")?;
            let fc: f64 = tokens
                .next()
                .ok_or("f_j manquant")?
                .parse()
                .map_err(|_| "f_j invalide")?;
            capacities.push(cap);
            fixed_costs.push(fc);
        }

        let mut demands = Vec::with_capacity(num_clients);
        let mut distances = vec![vec![0.0; num_sites]; num_clients];
        for i in 0..num_clients {
            let w: f64 = tokens
                .next()
                .ok_or("w_i manquant")?
                .parse()
                .map_err(|_| "w_i invalide")?;
            demands.push(w);
            for j in 0..num_sites {
                distances[i][j] = tokens
                    .next()
                    .ok_or("d_ij manquant")?
                    .parse()
                    .map_err(|_| "d_ij invalide")?;
            }
        }

        let name = path
            .as_ref()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("general_instance")
            .to_string();

        let inst = Self {
            name,
            num_clients,
            num_sites,
            p,
            demands,
            fixed_costs,
            capacities,
            distances,
        };
        inst.validate()?;
        Ok(inst)
    }
}
