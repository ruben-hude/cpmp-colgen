//! Point d’entrée du programme : résout les instances par génération de
//! colonnes, avec comparaison compacte et visualisation facultatives.
//! Contient également les tests d’intégration des instances et des solveurs.

mod benchmarks;
mod cluster;
mod colgen;
mod compact;
mod instance;
mod minknap;
mod pricing;
mod rmp;
mod visualization;

use colgen::{solve_column_generation, ColGenConfig};
use compact::solve_compact_lp;
use instance::Instance;
use pricing::PricingSolver;
use std::path::PathBuf;
use visualization::{write_iteration_viewer, write_svg_report};

fn run_benchmark(
    instance: &Instance,
    compare_compact: bool,
    pricing_solver: PricingSolver,
    column_batch_size: Option<usize>,
    multi_column: bool,
    dual_smoothing: f64,
    visualize: bool,
    verbose: bool,
    quiet: bool,
) -> Result<(), String> {
    if !quiet {
        println!("==================================================================");
        println!(
            "Instance '{}' : |I| = {}, |J| = {}, p = {}",
            instance.name, instance.num_clients, instance.num_sites, instance.p
        );
    }

    let compact_lower_bound = if compare_compact {
        let compact_lp = solve_compact_lp(instance)?;
        if !quiet {
            println!("  [Compacte LP] objectif = {:8.2}", compact_lp);
        }
        Some(compact_lp)
    } else {
        None
    };

    // Résolution par Génération de Colonnes (Section 4)
    let config = ColGenConfig {
        pricing_solver,
        multi_column,
        column_batch_size,
        dual_smoothing,
        max_iterations: 1_000_000,
        compact_lower_bound,
        verbose,
        record_iteration_data: visualize,
        ..Default::default()
    };
    let cg = solve_column_generation(instance, None, &config)?;
    if !quiet {
        println!(
            "  [ColGen LP] objectif = {:8.2} | Objectif certifié = {} | Pricing convergé = {} | borne compacte = {} | min c_bar final = {:9.5} | Itérations = {} | Colonnes = {} ({:.2} ms; RMP {:.2} ms; pricing {:.2} ms)",
            cg.lp_objective,
            cg.objective_certified,
            cg.converged,
            cg.lower_bound_certified,
            cg.final_min_reduced_cost,
            cg.iterations,
            cg.total_columns,
            cg.elapsed_ms,
            cg.rmp_ms,
            cg.pricing_ms
        );
    }
    if visualize {
        let file_name: String = instance
            .name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let svg_path = format!("visualizations/{file_name}.svg");
        write_svg_report(instance, &cg, &svg_path)?;
        let viewer_path = format!("visualizations/{file_name}.html");
        write_iteration_viewer(instance, &cg, &viewer_path)?;
        if !quiet {
            println!("  [SVG]       Rapport visuel : {svg_path}");
            println!("  [HTML]      Itérations interactives : {viewer_path}");
        }
    }

    if !quiet {
        let mut site_levels = vec![0.0; instance.num_sites];
        for (cluster, &weight) in cg.pool.iter().zip(&cg.lp_solution.z_values) {
            site_levels[cluster.site] += weight;
        }
        for (site, &level) in site_levels.iter().enumerate() {
            if level > 1e-6 {
                println!("              -> Site {} : y = {:.3}", site + 1, level);
            }
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut compare_compact = false;
    let mut pricing_solver = PricingSolver::Auto;
    let mut column_batch_size = None;
    let mut multi_column = false;
    let mut dual_smoothing = 1.0;
    let mut visualize = false;
    let mut verbose = false;
    let mut quiet = false;
    let mut benchmark_series = None;
    let mut benchmark_output_directory = None;
    let mut path = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--compact" {
            compare_compact = true;
        } else if arg == "--visualize" {
            visualize = true;
        } else if arg == "--verbose" {
            verbose = true;
        } else if arg == "--quiet" {
            quiet = true;
        } else if arg == "--benchmark-series1" || arg == "--benchmark-series2" {
            if benchmark_series.is_some() {
                return Err("Une seule série de benchmarks peut être lancée à la fois.".to_string());
            }
            benchmark_series = Some(if arg == "--benchmark-series1" { 1 } else { 2 });
        } else if arg == "--benchmark-output" {
            let value = args.next().ok_or_else(|| {
                "L'option --benchmark-output requiert un chemin de dossier.".to_string()
            })?;
            benchmark_output_directory = Some(PathBuf::from(value));
        } else if arg == "--pricing" {
            let value = args
                .next()
                .ok_or_else(|| "Usage : cargo run -- [--compact] [--visualize] [--verbose|--quiet] [--pricing auto|dp|minknap|milp] [--multi-column] [--batch-size N] [--dual-smoothing W] [--benchmark-series1|--benchmark-series2] [--benchmark-output DIR] [fichier OR-Library p-median]".to_string())?;
            pricing_solver = match value.to_str() {
                Some("auto") => PricingSolver::Auto,
                Some("dp") => PricingSolver::DynamicProgramming,
                Some("minknap") => PricingSolver::Minknap,
                Some("milp") => PricingSolver::Milp,
                _ => {
                    return Err(
                        "Valeur --pricing invalide; choisir auto, dp, minknap ou milp.".to_string(),
                    )
                }
            };
        } else if arg == "--batch-size" {
            let value = args.next().ok_or_else(|| {
                "L'option --batch-size requiert un entier strictement positif.".to_string()
            })?;
            let size = value
                .to_str()
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|&size| size > 0)
                .ok_or_else(|| {
                    "L'option --batch-size requiert un entier strictement positif.".to_string()
                })?;
            column_batch_size = Some(size);
        } else if arg == "--multi-column" {
            multi_column = true;
        } else if arg == "--dual-smoothing" {
            let value = args.next().ok_or_else(|| {
                "L'option --dual-smoothing requiert un poids dans ]0, 1].".to_string()
            })?;
            dual_smoothing = value
                .to_str()
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|&weight| weight.is_finite() && weight > 0.0 && weight <= 1.0)
                .ok_or_else(|| {
                    "L'option --dual-smoothing requiert un poids dans ]0, 1].".to_string()
                })?;
        } else if path.is_none() {
            path = Some(arg);
        } else {
            return Err("Usage : cargo run -- [--compact] [--visualize] [--verbose|--quiet] [--pricing auto|dp|minknap|milp] [--multi-column] [--batch-size N] [--dual-smoothing W] [--benchmark-series1|--benchmark-series2] [--benchmark-output DIR] [fichier OR-Library p-median]".to_string());
        }
    }
    if verbose && quiet {
        return Err(
            "Les options --verbose et --quiet ne peuvent pas être utilisées ensemble.".to_string(),
        );
    }

    if let Some(series) = benchmark_series {
        if path.is_some()
            || compare_compact
            || pricing_solver != PricingSolver::Auto
            || column_batch_size.is_some()
            || multi_column
            || dual_smoothing != 1.0
            || visualize
            || verbose
            || quiet
        {
            return Err(
                "Les séries de benchmarks définissent leurs propres instances et paramètres."
                    .to_string(),
            );
        }
        let output_directory =
            benchmark_output_directory.unwrap_or_else(|| PathBuf::from("benchmark-results"));
        return match series {
            1 => benchmarks::run_series_one(&output_directory),
            2 => benchmarks::run_series_two(&output_directory),
            _ => unreachable!(),
        };
    } else if benchmark_output_directory.is_some() {
        return Err(
            "--benchmark-output s'utilise avec --benchmark-series1 ou --benchmark-series2."
                .to_string(),
        );
    }

    if let Some(path) = path {
        let instance = Instance::from_orlib_pmedian(path)?;
        return run_benchmark(
            &instance,
            compare_compact,
            pricing_solver,
            column_batch_size,
            multi_column,
            dual_smoothing,
            visualize,
            verbose,
            quiet,
        );
    }

    // Exemple 1 : instance avec saut d'intégralité dans la formulation compacte (102 vs 106)
    let inst_6x4 = Instance::from_general_format("data/mini_general.txt")?;
    run_benchmark(
        &inst_6x4,
        compare_compact,
        pricing_solver,
        column_batch_size,
        multi_column,
        dual_smoothing,
        visualize,
        verbose,
        quiet,
    )?;

    // Exemple 2 : instance euclidienne au format Lorena & Senne
    let inst_ls = Instance::from_lorena_senne("data/mini_pmedcap.txt")?;
    run_benchmark(
        &inst_ls,
        compare_compact,
        pricing_solver,
        column_batch_size,
        multi_column,
        dual_smoothing,
        visualize,
        verbose,
        quiet,
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cluster::Cluster;
    use crate::pricing::price_all_sites;
    use crate::rmp::RestrictedMasterProblem;

    fn instance_3x2() -> Instance {
        Instance {
            name: "test_3x2".to_string(),
            num_clients: 3,
            num_sites: 2,
            p: 2,
            demands: vec![4.0, 5.0, 3.0],
            fixed_costs: vec![10.0, 12.0],
            capacities: vec![10.0, 10.0],
            distances: vec![vec![2.0, 6.0], vec![3.0, 2.0], vec![5.0, 1.0]],
        }
    }

    fn instance_6x4_with_gap() -> Instance {
        Instance {
            name: "gap_6x4".to_string(),
            num_clients: 6,
            num_sites: 4,
            p: 2,
            demands: vec![5.0, 4.0, 6.0, 3.0, 5.0, 4.0],
            fixed_costs: vec![15.0, 18.0, 12.0, 20.0],
            capacities: vec![14.0, 15.0, 13.0, 16.0],
            distances: vec![
                vec![2.0, 5.0, 8.0, 4.0],
                vec![3.0, 2.0, 6.0, 7.0],
                vec![7.0, 3.0, 2.0, 5.0],
                vec![6.0, 4.0, 3.0, 2.0],
                vec![4.0, 6.0, 2.0, 3.0],
                vec![5.0, 3.0, 4.0, 2.0],
            ],
        }
    }

    #[test]
    fn test_cluster_capacity_validation() {
        let inst = instance_3x2();
        // Demande 4 + 5 = 9 <= 10 : valide
        let ok_cluster = Cluster::try_new(&inst, 0, vec![0, 1]);
        assert!(ok_cluster.is_ok());

        // Demande 4 + 5 + 3 = 12 > 10 : rejeté
        let bad_cluster = Cluster::try_new(&inst, 0, vec![0, 1, 2]);
        assert!(bad_cluster.is_err());
    }

    #[test]
    fn test_pricing_dp_matches_milp() {
        let inst = instance_6x4_with_gap();
        let initial = colgen::generate_initial_clusters(&inst);
        let mut rmp = RestrictedMasterProblem::new(&inst, initial);
        let lp_sol = rmp.solve_lp().unwrap();

        let dp_res = price_all_sites(&inst, &lp_sol, PricingSolver::DynamicProgramming).unwrap();
        let milp_res = price_all_sites(&inst, &lp_sol, PricingSolver::Milp).unwrap();
        let minknap_res = price_all_sites(&inst, &lp_sol, PricingSolver::Minknap).unwrap();

        for ((dp, milp), minknap) in dp_res.iter().zip(milp_res.iter()).zip(minknap_res.iter()) {
            assert!(
                (dp.reduced_cost - milp.reduced_cost).abs() < 1e-6,
                "Site {}: DP c_bar = {} != MILP c_bar = {}",
                dp.site,
                dp.reduced_cost,
                milp.reduced_cost
            );
            assert!(
                (dp.reduced_cost - minknap.reduced_cost).abs() < 1e-6,
                "Site {}: DP c_bar = {} != Minknap c_bar = {}",
                dp.site,
                dp.reduced_cost,
                minknap.reduced_cost
            );
        }
    }

    #[test]
    fn test_colgen_exact_3x2_and_complementary_slackness() {
        let inst = instance_3x2();
        let config = ColGenConfig {
            record_iteration_data: true,
            ..Default::default()
        };
        let res = solve_column_generation(&inst, None, &config).unwrap();

        assert!(res.converged);
        assert!((res.lp_objective - 43.0).abs() < 1e-6);
        assert_eq!(res.frames.len(), res.history.len());
        let final_frame = res.frames.last().unwrap();
        assert_eq!(final_frame.iteration, res.iterations);
        assert!((final_frame.lp_objective - res.lp_objective).abs() < 1e-6);
        for allocations in &final_frame.allocations {
            assert!((allocations.iter().map(|(_, value)| value).sum::<f64>() - 1.0).abs() < 1e-6);
        }

        // Vérification de complémentarité duale : z_k > 0 => c_bar_k == 0
        for (k, &zk) in res.lp_solution.z_values.iter().enumerate() {
            if zk > 1e-6 {
                let rc = res.lp_solution.reduced_cost(&res.pool[k]);
                assert!(rc.abs() < 1e-6, "Coût réduit non nul en base : {rc}");
            }
        }

        // Vérifie le certificat de pricing sur toutes les colonnes admissibles
        // de cette petite instance, y compris celles absentes du pool final.
        for site in 0..inst.num_sites {
            for mask in 0..(1 << inst.num_clients) {
                let clients: Vec<usize> = (0..inst.num_clients)
                    .filter(|&i| mask & (1 << i) != 0)
                    .collect();
                if let Ok(cluster) = Cluster::try_new(&inst, site, clients) {
                    let rc = res.lp_solution.reduced_cost(&cluster);
                    assert!(
                        rc >= -config.tolerance - 1e-6,
                        "Colonne (site={site}, masque={mask}) de coût réduit négatif : {rc}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_final_pricing_certificate_on_bundled_instances() {
        let config = ColGenConfig::default();
        let mut instances = vec![
            instance_3x2(),
            instance_6x4_with_gap(),
            Instance::from_general_format("data/mini_general.txt").unwrap(),
            Instance::from_lorena_senne("data/mini_pmedcap.txt").unwrap(),
        ];
        let full = Instance::from_orlib_pmedian("data/orlib/pmed1.txt").unwrap();
        let n = 12;
        instances.push(Instance {
            name: "pmed1_12".to_string(),
            num_clients: n,
            num_sites: n,
            p: 2,
            demands: vec![1.0; n],
            fixed_costs: vec![0.0; n],
            capacities: vec![n as f64; n],
            distances: full
                .distances
                .iter()
                .take(n)
                .map(|row| row.iter().take(n).copied().collect())
                .collect(),
        });

        for instance in instances {
            let result = solve_column_generation(&instance, None, &config).unwrap();
            assert!(result.converged, "{}: non convergée", instance.name);
            assert!(
                result.final_min_reduced_cost >= -config.tolerance - 1e-6,
                "{}: coût réduit final négatif ({})",
                instance.name,
                result.final_min_reduced_cost
            );
            assert!(
                result.lp_solution.is_feasible_without_artificials,
                "{}: variables artificielles non nulles",
                instance.name
            );

            for solver in [PricingSolver::DynamicProgramming, PricingSolver::Milp] {
                let prices = price_all_sites(&instance, &result.lp_solution, solver).unwrap();
                let min_rc = prices
                    .iter()
                    .map(|price| price.reduced_cost)
                    .fold(f64::INFINITY, f64::min);
                assert!(
                    min_rc >= -config.tolerance - 1e-6,
                    "{}: certificat final invalide avec {solver:?}, min c_bar={min_rc}",
                    instance.name
                );
            }

            for (cluster, &weight) in result.pool.iter().zip(&result.lp_solution.z_values) {
                let rc = result.lp_solution.reduced_cost(cluster);
                assert!(
                    rc >= -config.tolerance - 1e-6,
                    "{}: colonne du RMP à coût réduit négatif ({rc}, z={weight})",
                    instance.name
                );
            }
        }
    }

    #[test]
    fn test_pmed1_pricing_agrees_after_column_generation_iterations() {
        let instance = Instance::from_orlib_pmedian("data/orlib/pmed1.txt").unwrap();
        let config = ColGenConfig {
            max_iterations: 20,
            ..Default::default()
        };
        let result = solve_column_generation(&instance, None, &config).unwrap();
        assert!(!result.converged);

        let dp = price_all_sites(
            &instance,
            &result.lp_solution,
            PricingSolver::DynamicProgramming,
        )
        .unwrap();
        let milp = price_all_sites(&instance, &result.lp_solution, PricingSolver::Milp).unwrap();

        for (dp_site, milp_site) in dp.iter().zip(&milp) {
            assert!(
                (dp_site.reduced_cost - milp_site.reduced_cost).abs() < 1e-6,
                "site {}: DP={} != MILP={}",
                dp_site.site,
                dp_site.reduced_cost,
                milp_site.reduced_cost
            );
        }
        let min_rc = dp
            .iter()
            .map(|price| price.reduced_cost)
            .fold(f64::INFINITY, f64::min);
        assert!(min_rc < -1e-6);
        assert!((result.final_min_reduced_cost - min_rc).abs() < 1e-9);
    }

    #[test]
    fn test_pmed1_exact_pricing_converges_with_incremental_rmp() {
        let instance = Instance::from_orlib_pmedian("data/orlib/pmed1.txt").unwrap();
        let result = solve_column_generation(
            &instance,
            None,
            &ColGenConfig {
                multi_column: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert!(
            result.converged,
            "iterations={}, objective={}, final reduced cost={}, columns={}, RMP ms={}, pricing ms={}",
            result.iterations,
            result.lp_objective,
            result.final_min_reduced_cost,
            result.total_columns,
            result.rmp_ms,
            result.pricing_ms
        );
        assert!(result.lp_solution.is_feasible_without_artificials);
        assert!((result.lp_objective - 5819.0).abs() < 1e-6);
        assert!(result.final_min_reduced_cost >= -1e-3);
    }

    #[test]
    fn test_bounded_column_batches_respect_limit_and_exact_pricing() {
        let instance = Instance::from_orlib_pmedian("data/orlib/pmed1.txt").unwrap();

        for batch_size in [5, 10] {
            let result = solve_column_generation(
                &instance,
                None,
                &ColGenConfig {
                    max_iterations: 20,
                    multi_column: true,
                    column_batch_size: Some(batch_size),
                    record_iteration_data: true,
                    ..Default::default()
                },
            )
            .unwrap();

            assert!(!result.converged);
            assert!(result.final_min_reduced_cost < -1e-3);
            for window in result.history.windows(2) {
                assert!(
                    window[1].columns - window[0].columns <= batch_size,
                    "batch {batch_size} added too many columns in one iteration"
                );
            }
            assert!(
                result.total_columns - result.history.last().unwrap().columns <= batch_size,
                "batch {batch_size} exceeded its final iteration limit"
            );
        }

        let invalid = solve_column_generation(
            &instance,
            None,
            &ColGenConfig {
                column_batch_size: Some(0),
                ..Default::default()
            },
        );
        assert!(invalid.is_err());
    }

    #[test]
    fn test_pmed1_batch_10_converges_with_exact_pricing() {
        let instance = Instance::from_orlib_pmedian("data/orlib/pmed1.txt").unwrap();
        let result = solve_column_generation(
            &instance,
            None,
            &ColGenConfig {
                multi_column: true,
                column_batch_size: Some(10),
                ..Default::default()
            },
        )
        .unwrap();

        assert!(result.converged);
        assert!(result.lp_solution.is_feasible_without_artificials);
        assert!((result.lp_objective - 5819.0).abs() < 1e-6);
        assert!(result.final_min_reduced_cost >= -1e-3);
    }

    #[test]
    fn test_pmed1_dual_smoothing_keeps_exact_pricing_certificate() {
        let instance = Instance::from_orlib_pmedian("data/orlib/pmed1.txt").unwrap();
        let result = solve_column_generation(
            &instance,
            None,
            &ColGenConfig {
                multi_column: true,
                dual_smoothing: 0.5,
                ..Default::default()
            },
        )
        .unwrap();

        assert!(result.converged);
        assert!(result.lp_solution.is_feasible_without_artificials);
        assert!((result.lp_objective - 5819.0).abs() < 1e-6);
        assert!(result.final_min_reduced_cost >= -1e-3);
    }

    #[test]
    fn test_pmed1_compact_bound_certifies_lp_objective() {
        let instance = Instance::from_orlib_pmedian("data/orlib/pmed1.txt").unwrap();
        let compact_lower_bound = solve_compact_lp(&instance).unwrap();
        let result = solve_column_generation(
            &instance,
            None,
            &ColGenConfig {
                max_iterations: 1_000_000,
                multi_column: true,
                dual_smoothing: 0.5,
                compact_lower_bound: Some(compact_lower_bound),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(result.objective_certified);
        assert!(!result.converged);
        assert!(result.lower_bound_certified);
        assert!((result.lp_objective - compact_lower_bound).abs() < 1e-3);
        assert!(result.final_min_reduced_cost < -1e-3);
    }

    #[test]
    fn test_colgen_tightens_lp_bound_over_compact() {
        let inst = instance_6x4_with_gap();
        let compact_lp = solve_compact_lp(&inst).unwrap();
        let cg = solve_column_generation(&inst, None, &ColGenConfig::default()).unwrap();

        assert!(cg.converged);
        assert!(cg.history.is_empty());
        assert!(cg.frames.is_empty());
        // La formulation compacte a une relaxation LP lâche (102.0)
        assert!((compact_lp - 102.0).abs() < 1e-6);
        // La décomposition de Dantzig-Wolfe resserre la borne jusqu'à 106.0.
        assert!((cg.lp_objective - 106.0).abs() < 1e-6);
        assert!(compact_lp <= cg.lp_objective + 1e-6);
        assert!(cg.lp_objective <= 106.0 + 1e-6);
    }

    #[test]
    fn test_single_vs_multi_column_and_cold_start() {
        let inst = instance_6x4_with_gap();

        // 1. Stratégie stricte du polycopié (1 seule colonne ajoutée par itération)
        let single_cfg = ColGenConfig {
            multi_column: false,
            ..Default::default()
        };
        let res_single = solve_column_generation(&inst, None, &single_cfg).unwrap();

        // 2. Démarrage à froid (réservoir initial vide, guidé uniquement par variables artificielles)
        let res_cold =
            solve_column_generation(&inst, Some(vec![]), &ColGenConfig::default()).unwrap();

        assert!(res_single.converged);
        assert!(res_cold.converged);
        assert!((res_single.lp_objective - 106.0).abs() < 1e-6);
        assert!((res_cold.lp_objective - 106.0).abs() < 1e-6);
    }

    #[test]
    fn test_file_parsers_and_solvers() {
        let inst_ls = Instance::from_lorena_senne("data/mini_pmedcap.txt").unwrap();
        let cg_ls = solve_column_generation(&inst_ls, None, &ColGenConfig::default()).unwrap();
        let compact_lp_ls = solve_compact_lp(&inst_ls).unwrap();
        assert!(cg_ls.converged);
        assert!(compact_lp_ls <= cg_ls.lp_objective + 1e-6);

        let inst_gen = Instance::from_general_format("data/mini_general.txt").unwrap();
        let cg_gen = solve_column_generation(&inst_gen, None, &ColGenConfig::default()).unwrap();
        assert!(cg_gen.converged);
        assert!((cg_gen.lp_objective - 106.0).abs() < 1e-6);
    }

    #[test]
    fn test_orlib_pmedian_benchmarks() {
        // Optima de référence de pmed1-3 dans le fichier pmedopt d'OR-Library.
        for (name, p, optimum) in [
            ("pmed1", 5, 5819.0),
            ("pmed2", 10, 4093.0),
            ("pmed3", 10, 4250.0),
        ] {
            let full = Instance::from_orlib_pmedian(format!("data/orlib/{name}.txt")).unwrap();
            assert_eq!(full.num_clients, 100);
            assert_eq!(full.num_sites, 100);
            assert_eq!(full.p, p);

            let full_compact = solve_compact_lp(&full).unwrap();
            assert!(
                full_compact <= optimum + 1e-6,
                "{name}: borne LP compacte {full_compact} > référence {optimum}",
            );

            let n = 12;
            let reduced = Instance {
                name: format!("{name}_12"),
                num_clients: n,
                num_sites: n,
                p: 2,
                demands: vec![1.0; n],
                fixed_costs: vec![0.0; n],
                capacities: vec![n as f64; n],
                distances: full
                    .distances
                    .iter()
                    .take(n)
                    .map(|row| row.iter().take(n).copied().collect())
                    .collect(),
            };
            let compact_lp = solve_compact_lp(&reduced).unwrap();
            let cg = solve_column_generation(&reduced, None, &ColGenConfig::default()).unwrap();
            assert!(
                cg.converged,
                "{name}: la génération de colonnes n'a pas convergé"
            );
            assert!(
                cg.lp_objective >= compact_lp - 1e-6,
                "{name}: borne LP CG {} < borne compacte {}",
                cg.lp_objective,
                compact_lp
            );
        }
    }
}
