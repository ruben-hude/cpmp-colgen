//! Exécute les deux séries de benchmarks OR-Library et écrit leurs résultats
//! en CSV, sans générer de visualisations.

use crate::colgen::{solve_column_generation, ColGenConfig, ColGenResult};
use crate::compact::solve_compact_lp;
use crate::instance::Instance;
use crate::pricing::PricingSolver;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct ColGenSetup {
    name: &'static str,
    multi_column: bool,
    batch_size: Option<usize>,
    dual_smoothing: f64,
}

fn series_one_setups() -> Vec<ColGenSetup> {
    let mut setups = vec![ColGenSetup {
        name: "single-column",
        multi_column: false,
        batch_size: None,
        dual_smoothing: 1.0,
    }];

    for (name, smoothing) in [
        ("multi-smoothing-0.50", 0.5),
        ("multi-smoothing-0.75", 0.75),
        ("multi-smoothing-1.00", 1.0),
    ] {
        setups.push(ColGenSetup {
            name,
            multi_column: true,
            batch_size: None,
            dual_smoothing: smoothing,
        });
    }

    for batch_size in [5, 10, 20] {
        setups.push(ColGenSetup {
            name: match batch_size {
                5 => "batch-5",
                10 => "batch-10",
                _ => "batch-20",
            },
            multi_column: false,
            batch_size: Some(batch_size),
            dual_smoothing: 1.0,
        });
    }

    setups
}

fn run_colgen(
    instance: &Instance,
    setup: &ColGenSetup,
    record_iteration_data: bool,
) -> Result<(ColGenResult, f64), String> {
    let config = ColGenConfig {
        pricing_solver: PricingSolver::Auto,
        multi_column: setup.multi_column,
        column_batch_size: setup.batch_size,
        dual_smoothing: setup.dual_smoothing,
        max_iterations: 1_000_000,
        verbose: false,
        record_iteration_data,
        ..Default::default()
    };
    let started = Instant::now();
    let result = solve_column_generation(instance, None, &config)?;
    Ok((result, started.elapsed().as_secs_f64() * 1_000.0))
}

fn benchmark_path(directory: &Path, series: &str, extension: &str) -> PathBuf {
    directory.join(format!("{series}_{}.{}", run_id(), extension))
}

fn run_id() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

fn open_csv(path: &Path, header: &[&str]) -> Result<BufWriter<File>, String> {
    let file = File::create(path)
        .map_err(|error| format!("Impossible de créer {}: {error}", path.display()))?;
    let mut writer = BufWriter::new(file);
    write_row(
        &mut writer,
        &header
            .iter()
            .map(|field| field.to_string())
            .collect::<Vec<_>>(),
    )?;
    Ok(writer)
}

fn write_row(writer: &mut impl Write, fields: &[String]) -> Result<(), String> {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            writer
                .write_all(b",")
                .map_err(|error| format!("Erreur d'écriture CSV: {error}"))?;
        }
        writer
            .write_all(b"\"")
            .and_then(|_| writer.write_all(field.replace('"', "\"\"").as_bytes()))
            .and_then(|_| writer.write_all(b"\""))
            .map_err(|error| format!("Erreur d'écriture CSV: {error}"))?;
    }
    writer
        .write_all(b"\n")
        .map_err(|error| format!("Erreur d'écriture CSV: {error}"))
}

fn flush(writer: &mut impl Write) -> Result<(), String> {
    writer
        .flush()
        .map_err(|error| format!("Erreur lors de l'écriture du CSV: {error}"))
}

fn instance_path(index: usize) -> PathBuf {
    PathBuf::from(format!("data/orlib/pmed{index}.txt"))
}

fn write_colgen_row(
    writer: &mut impl Write,
    instance: &Instance,
    setup: &ColGenSetup,
    result: &ColGenResult,
    elapsed_ms: f64,
) -> Result<(), String> {
    let fields = vec![
        run_id(),
        instance.name.clone(),
        setup.name.to_string(),
        setup.multi_column.to_string(),
        setup
            .batch_size
            .map(|size| size.to_string())
            .unwrap_or_default(),
        setup.dual_smoothing.to_string(),
        result.lp_objective.to_string(),
        result.converged.to_string(),
        result.objective_certified.to_string(),
        result.iterations.to_string(),
        result.columns_generated.to_string(),
        result.total_columns.to_string(),
        format!("{elapsed_ms:.3}"),
        format!("{:.3}", result.rmp_ms),
        format!("{:.3}", result.pricing_ms),
        result.final_min_reduced_cost.to_string(),
    ];
    write_row(writer, &fields)
}

/// Compare les stratégies de génération de colonnes sur pmed1 à pmed10.
pub fn run_series_one(output_directory: &Path) -> Result<(), String> {
    fs::create_dir_all(output_directory).map_err(|error| {
        format!(
            "Impossible de créer le dossier {}: {error}",
            output_directory.display()
        )
    })?;
    let output_path = benchmark_path(output_directory, "series1", "csv");
    let mut writer = open_csv(
        &output_path,
        &[
            "timestamp_ms",
            "instance",
            "configuration",
            "multi_column",
            "batch_size",
            "dual_smoothing",
            "lp_objective",
            "converged",
            "objective_certified",
            "iterations",
            "columns_generated",
            "total_columns",
            "elapsed_ms",
            "rmp_ms",
            "pricing_ms",
            "final_min_reduced_cost",
        ],
    )?;

    for index in 1..=10 {
        let instance = Instance::from_orlib_pmedian(instance_path(index))?;
        for setup in series_one_setups() {
            let (result, elapsed_ms) = run_colgen(&instance, &setup, false).map_err(|error| {
                format!(
                    "Échec de {} sur {} ({}) : {error}",
                    setup.name,
                    instance.name,
                    output_path.display()
                )
            })?;
            write_colgen_row(&mut writer, &instance, &setup, &result, elapsed_ms)?;
            flush(&mut writer)?;
            println!(
                "{} / {} terminé : {} ({} itérations, {:.1} ms)",
                index, 10, setup.name, result.iterations, elapsed_ms
            );
        }
    }
    flush(&mut writer)?;
    println!("Résultats série 1 : {}", output_path.display());
    Ok(())
}

fn write_iteration_traces(
    writer: &mut impl Write,
    instance: &Instance,
    result: &ColGenResult,
) -> Result<(), String> {
    for frame in &result.frames {
        for (site, &value) in frame.site_levels.iter().enumerate() {
            write_row(
                writer,
                &[
                    instance.name.clone(),
                    frame.iteration.to_string(),
                    frame.lp_objective.to_string(),
                    frame.columns.to_string(),
                    "y".to_string(),
                    String::new(),
                    (site + 1).to_string(),
                    value.to_string(),
                ],
            )?;
        }

        for (client, allocations) in frame.allocations.iter().enumerate() {
            let mut values = vec![0.0; instance.num_sites];
            for &(site, value) in allocations {
                values[site] = value;
            }
            for (site, value) in values.into_iter().enumerate() {
                write_row(
                    writer,
                    &[
                        instance.name.clone(),
                        frame.iteration.to_string(),
                        frame.lp_objective.to_string(),
                        frame.columns.to_string(),
                        "x".to_string(),
                        (client + 1).to_string(),
                        (site + 1).to_string(),
                        value.to_string(),
                    ],
                )?;
            }
        }
    }
    flush(writer)
}

/// Compare la relaxation compacte et la génération de colonnes sur pmed1 à pmed40.
pub fn run_series_two(output_directory: &Path) -> Result<(), String> {
    fs::create_dir_all(output_directory).map_err(|error| {
        format!(
            "Impossible de créer le dossier {}: {error}",
            output_directory.display()
        )
    })?;
    let output_path = benchmark_path(output_directory, "series2", "csv");
    let trace_path = benchmark_path(output_directory, "series2_iterations", "csv");
    let mut writer = open_csv(
        &output_path,
        &[
            "timestamp_ms",
            "instance",
            "clients",
            "sites",
            "p",
            "compact_objective",
            "compact_elapsed_ms",
            "colgen_objective",
            "colgen_elapsed_ms",
            "converged",
            "objective_certified",
            "iterations",
            "total_columns",
            "final_min_reduced_cost",
            "iteration_trace_csv",
        ],
    )?;
    let mut trace_writer = open_csv(
        &trace_path,
        &[
            "instance",
            "iteration",
            "lp_objective",
            "columns",
            "variable",
            "client_i",
            "site_j",
            "value",
        ],
    )?;

    let setup = ColGenSetup {
        name: "multi-smoothing-0.75",
        multi_column: true,
        batch_size: None,
        dual_smoothing: 0.75,
    };
    for index in 1..=40 {
        let instance = Instance::from_orlib_pmedian(instance_path(index))?;

        let compact_started = Instant::now();
        let compact_objective = solve_compact_lp(&instance)?;
        let compact_elapsed_ms = compact_started.elapsed().as_secs_f64() * 1_000.0;

        let (result, colgen_elapsed_ms) =
            run_colgen(&instance, &setup, false).map_err(|error| {
                format!(
                    "Échec de la génération de colonnes sur {}: {error}",
                    instance.name
                )
            })?;

        let mut trace_path_field = String::new();
        if index <= 10 {
            let (trace_result, _) = run_colgen(&instance, &setup, true).map_err(|error| {
                format!(
                    "Échec de la génération des traces pour {}: {error}",
                    instance.name
                )
            })?;
            write_iteration_traces(&mut trace_writer, &instance, &trace_result)?;
            trace_path_field = trace_path.display().to_string();
        }

        write_row(
            &mut writer,
            &[
                run_id(),
                instance.name.clone(),
                instance.num_clients.to_string(),
                instance.num_sites.to_string(),
                instance.p.to_string(),
                compact_objective.to_string(),
                format!("{compact_elapsed_ms:.3}"),
                result.lp_objective.to_string(),
                format!("{colgen_elapsed_ms:.3}"),
                result.converged.to_string(),
                result.objective_certified.to_string(),
                result.iterations.to_string(),
                result.total_columns.to_string(),
                result.final_min_reduced_cost.to_string(),
                trace_path_field,
            ],
        )?;
        flush(&mut writer)?;
        println!(
            "{}/40 terminé : {} (compact {:.1} ms, génération {:.1} ms)",
            index, instance.name, compact_elapsed_ms, colgen_elapsed_ms
        );
    }

    flush(&mut writer)?;
    flush(&mut trace_writer)?;
    println!("Résultats série 2 : {}", output_path.display());
    println!(
        "Traces d'itération (pmed1 à pmed10) : {}",
        trace_path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_one_has_seven_distinct_parameter_sets() {
        let setups = series_one_setups();
        assert_eq!(setups.len(), 7);
        assert_eq!(
            setups
                .iter()
                .filter(|setup| setup.multi_column && setup.batch_size.is_none())
                .map(|setup| setup.dual_smoothing)
                .collect::<Vec<_>>(),
            vec![0.5, 0.75, 1.0]
        );
        assert_eq!(
            setups
                .iter()
                .filter_map(|setup| setup.batch_size)
                .collect::<Vec<_>>(),
            vec![5, 10, 20]
        );
    }

    #[test]
    fn csv_fields_are_escaped() {
        let mut output = Vec::new();
        write_row(&mut output, &["instance,1".to_string(), "a\"b".to_string()]).unwrap();
        assert_eq!(output, b"\"instance,1\",\"a\"\"b\"\n");
    }
}
