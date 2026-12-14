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
    instance_name: &str,
    setup: &ColGenSetup,
    result: Option<(&ColGenResult, f64)>,
    error: Option<&str>,
) -> Result<(), String> {
    let mut fields = vec![
        run_id(),
        instance_name.to_string(),
        setup.name.to_string(),
        setup.multi_column.to_string(),
        setup
            .batch_size
            .map(|size| size.to_string())
            .unwrap_or_default(),
        setup.dual_smoothing.to_string(),
    ];
    if let Some((result, elapsed_ms)) = result {
        fields.extend([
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
            "ok".to_string(),
            String::new(),
        ]);
    } else {
        fields.extend([
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            "failed".to_string(),
            error.unwrap_or_default().to_string(),
        ]);
    }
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
            "status",
            "error",
        ],
    )?;

    let mut failures = 0;
    for index in 1..=10 {
        let instance = match Instance::from_orlib_pmedian(instance_path(index)) {
            Ok(instance) => instance,
            Err(error) => {
                let setups = series_one_setups();
                failures += setups.len();
                for setup in setups {
                    write_colgen_row(
                        &mut writer,
                        &format!("pmed{index}"),
                        &setup,
                        None,
                        Some(&error),
                    )?;
                }
                flush(&mut writer)?;
                eprintln!("pmed{index} ignorée (lecture impossible) : {error}");
                continue;
            }
        };
        for setup in series_one_setups() {
            let run = run_colgen(&instance, &setup, false);
            match run {
                Ok((result, elapsed_ms)) => {
                    write_colgen_row(
                        &mut writer,
                        &instance.name,
                        &setup,
                        Some((&result, elapsed_ms)),
                        None,
                    )?;
                    println!(
                        "{} / {} terminé : {} ({} itérations, {:.1} ms)",
                        index, 10, setup.name, result.iterations, elapsed_ms
                    );
                }
                Err(error) => {
                    failures += 1;
                    write_colgen_row(&mut writer, &instance.name, &setup, None, Some(&error))?;
                    eprintln!(
                        "{} / {} échoué : {} sur {} : {}",
                        index, 10, setup.name, instance.name, error
                    );
                }
            }
            flush(&mut writer)?;
        }
    }
    flush(&mut writer)?;
    println!(
        "Résultats série 1 : {} ({} échecs)",
        output_path.display(),
        failures
    );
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
            "compact_status",
            "compact_objective",
            "compact_elapsed_ms",
            "colgen_status",
            "colgen_objective",
            "colgen_elapsed_ms",
            "converged",
            "objective_certified",
            "iterations",
            "total_columns",
            "final_min_reduced_cost",
            "trace_status",
            "iteration_trace_csv",
            "error",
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
    let mut failures = 0;
    for index in 1..=40 {
        let instance = match Instance::from_orlib_pmedian(instance_path(index)) {
            Ok(instance) => instance,
            Err(error) => {
                failures += 1;
                write_row(
                    &mut writer,
                    &[
                        run_id(),
                        format!("pmed{index}"),
                        String::new(),
                        String::new(),
                        String::new(),
                        "failed".to_string(),
                        String::new(),
                        String::new(),
                        "failed".to_string(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        "skipped_instance_failed".to_string(),
                        String::new(),
                        error.clone(),
                    ],
                )?;
                flush(&mut writer)?;
                eprintln!("{}/40 ignorée (lecture impossible) : {error}", index);
                continue;
            }
        };

        let mut errors = Vec::new();
        let compact_started = Instant::now();
        let compact_result = match solve_compact_lp(&instance) {
            Ok(objective) => Some((objective, compact_started.elapsed().as_secs_f64() * 1_000.0)),
            Err(error) => {
                errors.push(format!("compact: {error}"));
                None
            }
        };

        let colgen_result = match run_colgen(&instance, &setup, false) {
            Ok((result, elapsed_ms)) => Some((result, elapsed_ms)),
            Err(error) => {
                errors.push(format!("génération de colonnes: {error}"));
                None
            }
        };

        let trace_status = if index > 10 {
            "not_requested"
        } else if colgen_result.is_some() {
            match run_colgen(&instance, &setup, true) {
                Ok((trace_result, _)) => {
                    match write_iteration_traces(&mut trace_writer, &instance, &trace_result) {
                        Ok(()) => "ok",
                        Err(error) => {
                            errors.push(format!("trace: {error}"));
                            "failed"
                        }
                    }
                }
                Err(error) => {
                    errors.push(format!("génération de la trace: {error}"));
                    "failed"
                }
            }
        } else {
            "skipped_colgen_failed"
        };
        if !errors.is_empty() {
            failures += errors.len();
        }

        let (compact_status, compact_objective, compact_elapsed_ms) = match compact_result {
            Some((objective, elapsed_ms)) => {
                ("ok", objective.to_string(), format!("{elapsed_ms:.3}"))
            }
            None => ("failed", String::new(), String::new()),
        };
        let (
            colgen_status,
            colgen_objective,
            colgen_elapsed_ms,
            converged,
            objective_certified,
            iterations,
            total_columns,
            final_min_reduced_cost,
        ) = match &colgen_result {
            Some((result, elapsed_ms)) => (
                "ok",
                result.lp_objective.to_string(),
                format!("{elapsed_ms:.3}"),
                result.converged.to_string(),
                result.objective_certified.to_string(),
                result.iterations.to_string(),
                result.total_columns.to_string(),
                result.final_min_reduced_cost.to_string(),
            ),
            None => (
                "failed",
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
        };
        let trace_path_field = if trace_status == "ok" {
            trace_path.display().to_string()
        } else {
            String::new()
        };
        write_row(
            &mut writer,
            &[
                run_id(),
                instance.name.clone(),
                instance.num_clients.to_string(),
                instance.num_sites.to_string(),
                instance.p.to_string(),
                compact_status.to_string(),
                compact_objective,
                compact_elapsed_ms,
                colgen_status.to_string(),
                colgen_objective,
                colgen_elapsed_ms,
                converged,
                objective_certified,
                iterations,
                total_columns,
                final_min_reduced_cost,
                trace_status.to_string(),
                trace_path_field,
                errors.join(" | "),
            ],
        )?;
        flush(&mut writer)?;
        println!(
            "{}/40 : {} (compact {}, génération {}, trace {})",
            index, instance.name, compact_status, colgen_status, trace_status
        );
    }

    flush(&mut writer)?;
    flush(&mut trace_writer)?;
    println!(
        "Résultats série 2 : {} ({} échecs)",
        output_path.display(),
        failures
    );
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

    #[test]
    fn failed_colgen_runs_are_recorded_in_csv() {
        let setup = ColGenSetup {
            name: "single-column",
            multi_column: false,
            batch_size: None,
            dual_smoothing: 1.0,
        };
        let mut output = Vec::new();
        write_colgen_row(
            &mut output,
            "pmed6",
            &setup,
            None,
            Some("HiGHS status Unknown"),
        )
        .unwrap();
        let row = String::from_utf8(output).unwrap();
        assert!(row.contains("\"failed\""));
        assert!(row.contains("\"HiGHS status Unknown\""));
    }
}
